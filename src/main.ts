import "@fontsource/space-grotesk/500.css";
import "@fontsource/space-grotesk/600.css";
import "@fontsource/space-grotesk/700.css";
import "@fontsource/ibm-plex-mono/500.css";
import "./styles.css";
import { call, inApp, kit, onKit, onMobile, platform, setupChrome } from "./native";
import { askIfDue, noteGoodMoment } from "./review";

// ---- Types (mirror the Rust side) ------------------------------------------------------

type WifiAuth = "open" | "wep" | "wpa";
type Content =
  | { kind: "url"; url: string }
  | { kind: "text"; text: string; lang: string }
  | { kind: "wifi"; ssid: string; password: string; auth: WifiAuth }
  | { kind: "contact"; name: string; phone: string; email: string; org: string; url: string }
  | { kind: "phone"; number: string }
  | { kind: "email"; to: string; subject: string; body: string }
  | { kind: "sms"; number: string; body: string }
  | { kind: "place"; lat: number; lon: number; label: string }
  | { kind: "app"; package: string }
  | { kind: "empty" }
  | { kind: "other"; tnf: number; type: string; size: number; text: string };

interface Scan {
  id: string;
  timeMs: number;
  uid: string;
  tagType: string;
  tech: string;
  used: number;
  capacity: number;
  writable: boolean;
  contents: Content[];
  raw: string;
}
interface Saved {
  id: string;
  name: string;
  createdMs: number;
  contents: Content[];
}
interface Store {
  history: Scan[];
  saved: Saved[];
}
interface TagEvent {
  uid: string;
  tagType: string;
  tech: string;
  capacity: number;
  writable: boolean;
  formatted: boolean;
  raw?: string;
  ok?: boolean;
  error?: string;
}

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
let store: Store = { history: [], saved: [] };
let nfc = { supported: true, enabled: true };
let shown: Scan | null = null;
let tab: "read" | "write" | "saved" | "history" = "read";
let writing: { label: string; count: number; many: boolean } | null = null;

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

function toast(text: string, ms = 2600): void {
  const t = $("toast");
  t.textContent = text;
  t.hidden = false;
  window.clearTimeout((t as unknown as { _t: number })._t);
  (t as unknown as { _t: number })._t = window.setTimeout(() => (t.hidden = true), ms);
}

// ---- What a record shows -----------------------------------------------------------------

const ICONS: Record<string, string> = {
  url: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
  text: "M5 6h14M12 6v13M9 19h6",
  wifi: "M2 9a15 15 0 0 1 20 0M5.5 12.5a10 10 0 0 1 13 0M9 16a5 5 0 0 1 6 0M12 19.5h0",
  contact: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0",
  phone: "M5 4h4l2 5-3 2a11 11 0 0 0 5 5l2-3 5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2",
  email: "M3 6h18v12H3zM3 7l9 6 9-6",
  sms: "M4 5h16v11H8l-4 4z",
  place: "M12 21s-7-6-7-11a7 7 0 0 1 14 0c0 5-7 11-7 11zM12 12a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
  app: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
  other: "M8 4h8l4 4v12H4V4h4M14 4v4h4",
  empty: "M5 12h14",
};
const TINT: Record<string, [string, string]> = {
  url: ["#1b3a4a", "#6cc6ff"],
  wifi: ["#3a2f1b", "#ffc46c"],
  contact: ["#2a1f3a", "#c49cff"],
  phone: ["#14302a", "#3ee6b0"],
  email: ["#3a1f28", "#ff9cb8"],
  sms: ["#14302a", "#3ee6b0"],
  place: ["#3a2a1b", "#ffb36c"],
  app: ["#1f2a3a", "#9cc0ff"],
  text: ["#22303a", "#c7d8d3"],
  other: ["#22303a", "#c7d8d3"],
  empty: ["#22303a", "#c7d8d3"],
};
const AUTH_NAME: Record<WifiAuth, string> = { open: "Open", wep: "WEP", wpa: "WPA2/3" };

function icon(kind: string, size = 20): string {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${ICONS[kind] ?? ICONS.other}"/></svg>`;
}

function describe(c: Content): { label: string; value: string; more?: string; action?: string } {
  switch (c.kind) {
    case "url":
      return { label: "Link", value: c.url, action: "Open" };
    case "text":
      return { label: c.lang ? `Text · ${c.lang}` : "Text", value: c.text.split("\n")[0], more: c.text.includes("\n") ? c.text : undefined, action: "Copy" };
    case "wifi":
      return { label: "Wi-Fi network", value: `${c.ssid} · ${AUTH_NAME[c.auth]}`, action: "Join" };
    case "contact":
      return { label: "Contact", value: c.name, more: [c.phone, c.email, c.org].filter(Boolean).join(" · "), action: "Add" };
    case "phone":
      return { label: "Phone number", value: c.number, action: "Call" };
    case "email":
      return { label: "Email", value: c.to, more: c.subject || undefined, action: "Write" };
    case "sms":
      return { label: "Text message", value: c.number, more: c.body || undefined, action: "Send" };
    case "place":
      return { label: "Place", value: c.label || `${c.lat.toFixed(5)}, ${c.lon.toFixed(5)}`, more: c.label ? `${c.lat.toFixed(5)}, ${c.lon.toFixed(5)}` : undefined, action: "Map" };
    case "app":
      return { label: "Android app", value: c.package, action: "Open" };
    case "empty":
      return { label: "Empty record", value: "Nothing stored" };
    default:
      return { label: c.type || "Data", value: c.text || `${c.size} bytes` };
  }
}

function recordHtml(c: Content, i: number, actions = true): string {
  const d = describe(c);
  const [bg, fg] = TINT[c.kind] ?? TINT.other;
  return `<div class="rec">
    <div class="ico" style="background:${bg};color:${fg}">${icon(c.kind)}</div>
    <div class="body"><small>${esc(d.label)}</small><b>${esc(d.value)}</b>${d.more ? `<p>${esc(d.more)}</p>` : ""}</div>
    ${actions && d.action && onMobile ? `<button class="act" data-act="${i}">${d.action}</button>` : ""}
  </div>`;
}

async function act(c: Content): Promise<void> {
  try {
    switch (c.kind) {
      case "url":
        return await kit("open_uri", { uri: c.url });
      case "phone":
        return await kit("open_uri", { uri: `tel:${c.number}` });
      case "email": {
        const q = [c.subject && `subject=${encodeURIComponent(c.subject)}`, c.body && `body=${encodeURIComponent(c.body)}`].filter(Boolean).join("&");
        return await kit("open_uri", { uri: `mailto:${c.to}${q ? "?" + q : ""}` });
      }
      case "sms":
        return await kit("open_uri", { uri: `sms:${c.number}${c.body ? "?body=" + encodeURIComponent(c.body) : ""}` });
      case "place":
        return await kit("open_uri", { uri: `geo:${c.lat},${c.lon}?q=${c.lat},${c.lon}${c.label ? `(${encodeURIComponent(c.label)})` : ""}` });
      case "app":
        return await kit("open_uri", { uri: `market://details?id=${c.package}` });
      case "text":
        await kit("copy_text", { text: c.text });
        return toast("Text copied");
      case "wifi": {
        const r = await kit<{ fallback: boolean }>("join_wifi", { ssid: c.ssid, password: c.password, auth: c.auth });
        if (r.fallback) toast(c.password ? "Password copied: pick the network and paste it" : "Pick the network in Wi-Fi settings", 4000);
        return;
      }
      case "contact": {
        const path = await call<string>("contact_file", { content: c });
        return await kit("open_file", { path, mime: "text/x-vcard" });
      }
    }
  } catch (e) {
    toast(String(e));
  }
}

// ---- Read tab -----------------------------------------------------------------------------

function renderRead(): void {
  const body = $("read-body");
  const badge = $("nfc-badge");
  badge.classList.toggle("off", !nfc.supported || !nfc.enabled);
  $("nfc-badge-text").textContent = !nfc.supported ? "No NFC" : nfc.enabled ? "NFC on" : "NFC off";

  if (!nfc.supported && !shown) {
    body.innerHTML = `<div class="notice">
      <div class="rings still" aria-hidden="true"><span></span><span></span><span></span><i></i></div>
      <h2>This phone has no NFC</h2>
      <p>Tagsmith reads and writes NFC tags, which needs a phone with an NFC chip. You can still prepare records on the Write tab and save them.</p></div>`;
    return;
  }
  if (!nfc.enabled && !shown) {
    body.innerHTML = `<div class="notice">
      <div class="rings still" aria-hidden="true"><span></span><span></span><span></span><i></i></div>
      <h2>NFC is off</h2>
      <p>Turn on NFC in your phone's settings, then come back to scan tags.</p>
      <button class="mint-btn" id="nfc-on" style="padding:0 22px">Turn on NFC</button></div>`;
    $("nfc-on").addEventListener("click", () => kit("open_nfc_settings").catch(() => {}));
    return;
  }
  if (!shown) {
    body.innerHTML = `<div class="ready">
      <div class="rings" aria-hidden="true"><span></span><span></span><span></span><i></i></div>
      <h2>Ready to scan</h2>
      <p>Hold an NFC tag, card or sticker near the back of your phone.</p>
      ${platform === "ios" ? `<button class="mint-btn" id="ios-scan">Scan a tag</button>` : ""}
    </div>`;
    if (platform === "ios") $("ios-scan").addEventListener("click", () => kit("nfc_mode", { mode: "scan" }).catch((e) => toast(String(e))));
    return;
  }
  const s = shown;
  const used = s.used;
  const recs = s.contents;
  body.innerHTML = `
    <div class="card status">
      <div class="mini-rings" aria-hidden="true"><span></span><span></span><i><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#0e1417" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7"/></svg></i></div>
      <div style="min-width:0">
        <h2>${recs.length ? "Tag read" : "Empty tag"}</h2>
        <div class="sub">${esc(s.tagType)}${s.tech ? ` · ${esc(s.tech)}` : ""}</div>
        ${s.uid ? `<div class="uid mono">${esc(s.uid)}</div>` : ""}
      </div>
    </div>
    <div class="facts">
      <div class="fact"><small>Memory</small><b>${used}${s.capacity ? ` / ${s.capacity} B` : " B"}</b></div>
      <div class="fact"><small>Writable</small><b style="color:${s.writable ? "var(--mint)" : "var(--red)"}">${s.writable ? "Yes" : "Locked"}</b></div>
      <div class="fact"><small>Records</small><b>${recs.length}</b></div>
    </div>
    <div class="label">Records · ${recs.length}</div>
    ${recs.length ? recs.map((c, i) => recordHtml(c, i)).join("") : `<div class="empty-tag">Nothing is stored on this tag yet. Write something on it from the Write tab.</div>`}
    <div class="three">
      <button class="mint-btn" id="r-copy" ${recs.length ? "" : "disabled"}>Copy tag</button>
      <button class="soft-btn" id="r-save" ${recs.length ? "" : "disabled"}>Save</button>
      <button class="soft-btn danger" id="r-erase" ${s.writable ? "" : "disabled"}>Erase</button>
    </div>
    <p class="muted" style="text-align:center;margin-top:14px">Hold another tag to your phone to read it.</p>`;
  body.querySelectorAll<HTMLButtonElement>("[data-act]").forEach((b) => b.addEventListener("click", () => void act(recs[Number(b.dataset.act)])));
  $("r-copy").addEventListener("click", () => void startWrite("Copy to a blank tag", s.raw, false, "copy"));
  $("r-save").addEventListener("click", () => saveSheet(recs, describe(recs[0]).value));
  $("r-erase").addEventListener("click", () =>
    confirmSheet("Erase a tag?", "Everything stored on the next tag you hold to your phone is wiped.", "Erase", () => void startWrite("Erase a tag", "", false, "erase")),
  );
}

// ---- Write tab -----------------------------------------------------------------------------

type Kind = "url" | "text" | "wifi" | "contact" | "phone" | "email" | "place" | "app";
const TYPES: [Kind, string][] = [
  ["url", "URL"],
  ["text", "Text"],
  ["wifi", "Wi-Fi"],
  ["contact", "Contact"],
  ["phone", "Phone"],
  ["email", "Email"],
  ["place", "Place"],
  ["app", "App"],
];
let wKind: Kind = "url";
let wAuth: WifiAuth = "wpa";
const draft: Record<string, string> = {};

function field(id: string, label: string, attrs = ""): string {
  return `<label class="field">${label}<input id="f-${id}" data-k="${id}" value="${esc(draft[id] ?? "")}" ${attrs} /></label>`;
}

function renderWrite(): void {
  $("w-types").innerHTML = TYPES.map(([k, l]) => `<button class="type" role="radio" aria-checked="${k === wKind}" data-kind="${k}">${icon(k)}${l}</button>`).join("");
  let f = "";
  switch (wKind) {
    case "url":
      f = `<h3>Link</h3>${field("url", "Web address", 'inputmode="url" autocapitalize="off" placeholder="https://example.com"')}`;
      break;
    case "text":
      f = `<h3>Text</h3><label class="field">Text<textarea id="f-text" data-k="text" placeholder="Anything up to a few hundred characters">${esc(draft.text ?? "")}</textarea></label>`;
      break;
    case "wifi":
      f = `<h3>Wi-Fi network</h3>${field("ssid", "Network name", 'autocapitalize="off" placeholder="Network name"')}
        ${wAuth === "open" ? "" : field("password", "Password", 'type="password" autocapitalize="off" autocomplete="off"')}
        <div class="seg" role="radiogroup" aria-label="Security">${(["wpa", "wep", "open"] as WifiAuth[]).map((a) => `<button role="radio" data-auth="${a}" aria-checked="${a === wAuth}">${AUTH_NAME[a]}</button>`).join("")}</div>`;
      break;
    case "contact":
      f = `<h3>Contact</h3>${field("name", "Name", 'placeholder="Full name"')}<div class="row2">${field("phone", "Phone", 'inputmode="tel"')}${field("email", "Email", 'inputmode="email" autocapitalize="off"')}</div>${field("org", "Company (optional)")}`;
      break;
    case "phone":
      f = `<h3>Phone number</h3>${field("number", "Number", 'inputmode="tel" placeholder="+1 555 123 4567"')}`;
      break;
    case "email":
      f = `<h3>Email</h3>${field("to", "To", 'inputmode="email" autocapitalize="off" placeholder="name@example.com"')}${field("subject", "Subject (optional)")}`;
      break;
    case "place":
      f = `<h3>Place</h3><div class="row2">${field("lat", "Latitude", 'inputmode="decimal" placeholder="1.2834"')}${field("lon", "Longitude", 'inputmode="decimal" placeholder="103.8607"')}</div>${field("label", "Name (optional)", 'placeholder="Marina Bay"')}`;
      break;
    case "app":
      f = `<h3>Android app</h3>${field("package", "Package name", 'autocapitalize="off" placeholder="com.example.app"')}<p class="muted">Tapping the tag opens this app, or its Play Store page if it isn't installed.</p>`;
      break;
  }
  $("w-form").innerHTML = f;
  void updateSize();
}

function currentContent(): Content {
  const v = (k: string) => (draft[k] ?? "").trim();
  switch (wKind) {
    case "url":
      return { kind: "url", url: v("url") };
    case "text":
      return { kind: "text", text: draft.text ?? "", lang: (navigator.language || "en").split("-")[0] };
    case "wifi":
      return { kind: "wifi", ssid: draft.ssid ?? "", password: wAuth === "open" ? "" : draft.password ?? "", auth: wAuth };
    case "contact":
      return { kind: "contact", name: v("name"), phone: v("phone"), email: v("email"), org: v("org"), url: "" };
    case "phone":
      return { kind: "phone", number: v("number") };
    case "email":
      return { kind: "email", to: v("to"), subject: v("subject"), body: "" };
    case "place":
      return { kind: "place", lat: parseFloat(v("lat").replace(",", ".")), lon: parseFloat(v("lon").replace(",", ".")), label: v("label") };
    case "app":
      return { kind: "app", package: v("package") };
  }
}

async function encode(contents: Content[]): Promise<{ base64: string; size: number }> {
  return call<{ base64: string; size: number }>("encode", { contents });
}

let sizeTimer = 0;
function updateSize(): void {
  window.clearTimeout(sizeTimer);
  sizeTimer = window.setTimeout(async () => {
    const cap = store.history[0]?.capacity || 0;
    try {
      const e = await encode([currentContent()]);
      $("w-size").textContent = cap ? `${e.size} / ${cap} B` : `${e.size} B`;
      $("w-size").style.color = cap && e.size > cap ? "var(--red)" : "";
    } catch {
      $("w-size").textContent = cap ? `– / ${cap} B` : "";
    }
  }, 150);
}

async function writeCurrent(): Promise<void> {
  let enc: { base64: string; size: number };
  try {
    enc = await encode([currentContent()]);
  } catch (e) {
    toast(String(e));
    return;
  }
  const many = $("sw-many").getAttribute("aria-checked") === "true";
  await startWrite(`Write ${TYPES.find((t) => t[0] === wKind)![1]}`, enc.base64, many, "write");
}

async function startWrite(label: string, base64: string, many: boolean, mode: "write" | "erase" | "copy"): Promise<void> {
  if (!nfc.supported) return toast("This phone has no NFC");
  if (!nfc.enabled) return toast("Turn on NFC first");
  const lock = mode === "write" && $("sw-lock").getAttribute("aria-checked") === "true";
  writing = { label, count: 0, many };
  showHold(mode === "erase" ? "Hold the tag to erase" : mode === "copy" ? "Hold a blank tag to your phone" : "Hold a tag to your phone", lock ? "It will be locked after writing. This can't be undone." : "Keep it still against the back until it's written.");
  try {
    await kit("nfc_mode", { mode: mode === "erase" ? "erase" : "write", data: base64, lock, many });
  } catch (e) {
    hideHold();
    toast(String(e));
  }
}

function showHold(title: string, text: string): void {
  const card = document.querySelector(".hold-card")!;
  card.classList.remove("ok", "err");
  $("hold-title").textContent = title;
  $("hold-text").textContent = text;
  $("hold-count").textContent = "";
  $("hold-cancel").textContent = "Cancel";
  $("hold").hidden = false;
}

function hideHold(): void {
  $("hold").hidden = true;
  writing = null;
  if (onMobile) void kit("nfc_mode", { mode: "read" }).catch(() => {});
}

function onWritten(ev: TagEvent): void {
  if (!writing) return;
  const card = document.querySelector(".hold-card")!;
  if (ev.ok) {
    writing.count++;
    noteGoodMoment();
    card.classList.add("ok");
    card.classList.remove("err");
    if (writing.many) {
      $("hold-title").textContent = "Written";
      $("hold-text").textContent = "Hold the next tag to your phone.";
      $("hold-count").textContent = `${writing.count} tag${writing.count === 1 ? "" : "s"} written`;
      $("hold-cancel").textContent = "Done";
    } else {
      $("hold-title").textContent = "Written";
      $("hold-text").textContent = ev.tagType ? `${ev.tagType} is ready.` : "The tag is ready.";
      $("hold-cancel").textContent = "Done";
      window.setTimeout(() => {
        if (writing && !writing.many) {
          hideHold();
          askIfDue(3);
        }
      }, 1300);
    }
  } else {
    card.classList.add("err");
    $("hold-title").textContent = "Not written";
    $("hold-text").textContent = ev.error || "Hold the tag still and try again.";
  }
}

// ---- Saved and history -----------------------------------------------------------------------

function ago(ms: number): string {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Intl.DateTimeFormat(navigator.language || "en", { day: "numeric", month: "short" }).format(new Date(ms));
}

function renderSaved(): void {
  const body = $("saved-body");
  if (!store.saved.length) {
    body.innerHTML = `<div class="notice"><h2>Nothing saved yet</h2><p>Save a record from the Write tab, or a tag you scanned, to write it again in one tap.</p></div>`;
    return;
  }
  body.innerHTML = store.saved
    .map((s) => {
      const c = s.contents[0];
      const d = c ? describe(c) : { label: "Empty", value: "" };
      const [bg, fg] = TINT[c?.kind ?? "other"] ?? TINT.other;
      return `<button class="item" data-saved="${s.id}"><div class="ico" style="width:40px;height:40px;border-radius:12px;display:grid;place-items:center;background:${bg};color:${fg}">${icon(c?.kind ?? "other")}</div>
        <div class="body" style="flex:1;min-width:0"><b style="display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(s.name)}</b><small style="color:var(--muted)">${esc(d.label)}${s.contents.length > 1 ? ` + ${s.contents.length - 1} more` : ""}</small></div>
        <span class="when">${ago(s.createdMs)}</span></button>`;
    })
    .join("");
}

function renderHistory(): void {
  const body = $("history-body");
  $("h-clear").hidden = !store.history.length;
  if (!store.history.length) {
    body.innerHTML = `<div class="notice"><h2>No scans yet</h2><p>Tags you read show up here, newest first.</p></div>`;
    return;
  }
  body.innerHTML = store.history
    .map((s) => {
      const c = s.contents[0];
      const d = c ? describe(c) : { label: "Empty tag", value: "Nothing stored" };
      const [bg, fg] = TINT[c?.kind ?? "empty"] ?? TINT.other;
      return `<button class="item" data-scan="${s.id}"><div style="width:40px;height:40px;border-radius:12px;display:grid;place-items:center;background:${bg};color:${fg};flex:none">${icon(c?.kind ?? "empty")}</div>
        <div style="flex:1;min-width:0"><b style="display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(d.value || d.label)}</b><small style="color:var(--muted)">${esc(s.tagType)} · ${esc(d.label)}</small></div>
        <span class="when">${ago(s.timeMs)}</span></button>`;
    })
    .join("");
}

function renderAll(): void {
  renderRead();
  renderSaved();
  renderHistory();
}

function showTab(t: typeof tab): void {
  tab = t;
  for (const x of ["read", "write", "saved", "history"] as const) $(`tab-${x}`).hidden = x !== t;
  document.querySelectorAll<HTMLButtonElement>(".nav-btn").forEach((b) => (b.dataset.tab === t ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current")));
  if (t === "write") renderWrite();
}

// ---- Sheets ------------------------------------------------------------------------------------

function openSheet(html: string): void {
  $("sheet").innerHTML = html;
  $("sheet").hidden = false;
  $("scrim").hidden = false;
}

function closeSheet(): void {
  $("sheet").hidden = true;
  $("scrim").hidden = true;
  $("sheet").innerHTML = "";
}

function confirmSheet(title: string, body: string, action: string, go: () => void): void {
  openSheet(`<h3>${title}</h3><p class="sub">${body}</p><div class="actions"><button class="ghost-btn" id="c-no">Cancel</button><button class="mint-btn" id="c-yes" style="background:var(--red)">${action}</button></div>`);
  $("c-no").addEventListener("click", closeSheet);
  $("c-yes").addEventListener("click", () => {
    closeSheet();
    go();
  });
}

function saveSheet(contents: Content[], suggestion: string): void {
  openSheet(`<h3>Save for later</h3><p class="sub">Saved records can be written to new tags in one tap.</p>
    <label class="field">Name<input id="s-name" maxlength="60" value="${esc(suggestion.slice(0, 60))}" /></label>
    <div class="actions"><button class="ghost-btn" id="s-no">Cancel</button><button class="mint-btn" id="s-yes">Save</button></div>`);
  $("s-no").addEventListener("click", closeSheet);
  $("s-yes").addEventListener("click", async () => {
    try {
      store = await call<Store>("save_records", { name: $<HTMLInputElement>("s-name").value, contents });
      closeSheet();
      renderSaved();
      toast("Saved");
    } catch (e) {
      toast(String(e));
    }
  });
}

function savedSheet(s: Saved): void {
  openSheet(`<h3>${esc(s.name)}</h3><p class="sub">${s.contents.length} record${s.contents.length === 1 ? "" : "s"}</p>
    ${s.contents.map((c, i) => recordHtml(c, i, false)).join("")}
    <div class="actions"><button class="ghost-btn" id="sv-del" style="color:var(--red)">Delete</button><button class="mint-btn" id="sv-write">Write to a tag</button></div>`);
  $("sv-del").addEventListener("click", async () => {
    store = await call<Store>("delete_saved", { id: s.id });
    closeSheet();
    renderSaved();
  });
  $("sv-write").addEventListener("click", async () => {
    closeSheet();
    try {
      const e = await encode(s.contents);
      await startWrite(s.name, e.base64, false, "write");
    } catch (err) {
      toast(String(err));
    }
  });
}

// ---- Tags arriving ------------------------------------------------------------------------------

async function onTag(ev: TagEvent): Promise<void> {
  if (writing) return;
  try {
    const r = await call<{ scan: Scan; store: Store }>("add_scan", {
      tag: { uid: ev.uid, tagType: ev.tagType, tech: ev.tech, capacity: ev.capacity, writable: ev.writable, raw: ev.raw ?? "" },
    });
    store = r.store;
    shown = r.scan;
    closeSheet();
    showTab("read");
    renderAll();
    noteGoodMoment();
  } catch (e) {
    toast(String(e));
  }
}

async function refreshNfc(): Promise<void> {
  if (!onMobile) return;
  try {
    nfc = await kit<{ supported: boolean; enabled: boolean }>("nfc_state");
  } catch {
    /* keep the last state */
  }
  renderRead();
}

// ---- Wiring ---------------------------------------------------------------------------------------

function wire(): void {
  document.querySelectorAll<HTMLButtonElement>(".nav-btn").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab as typeof tab)));
  $("scrim").addEventListener("click", closeSheet);
  $("hold-cancel").addEventListener("click", hideHold);
  $("w-go").addEventListener("click", () => void writeCurrent());
  $("w-save").addEventListener("click", () => {
    const c = currentContent();
    void encode([c]).then(
      () => saveSheet([c], describe(c).value),
      (e) => toast(String(e)),
    );
  });
  $("w-types").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-kind]");
    if (b) {
      wKind = b.dataset.kind as Kind;
      renderWrite();
    }
  });
  $("w-form").addEventListener("input", (e) => {
    const t = e.target as HTMLInputElement;
    if (t.dataset.k) {
      draft[t.dataset.k] = t.value;
      updateSize();
    }
  });
  $("w-form").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-auth]");
    if (b) {
      wAuth = b.dataset.auth as WifiAuth;
      renderWrite();
    }
  });
  $("sw-many").addEventListener("click", () => {
    const el = $("sw-many");
    el.setAttribute("aria-checked", String(el.getAttribute("aria-checked") !== "true"));
  });
  $("sw-lock").addEventListener("click", () => {
    const el = $("sw-lock");
    if (el.getAttribute("aria-checked") === "true") el.setAttribute("aria-checked", "false");
    else confirmSheet("Lock tags after writing?", "A locked tag can never be changed or erased again, by any app.", "Lock them", () => el.setAttribute("aria-checked", "true"));
  });
  $("saved-body").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-saved]");
    const s = b && store.saved.find((x) => x.id === b.dataset.saved);
    if (s) savedSheet(s);
  });
  $("history-body").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-scan]");
    const s = b && store.history.find((x) => x.id === b.dataset.scan);
    if (s) {
      shown = s;
      showTab("read");
      renderRead();
    }
  });
  $("h-clear").addEventListener("click", () =>
    confirmSheet("Clear history?", "Every scan in the list is removed. Saved records stay.", "Clear", async () => {
      store = await call<Store>("clear_history");
      renderHistory();
    }),
  );
  onKit<TagEvent>("tag", (ev) => void onTag(ev));
  onKit<TagEvent>("written", onWritten);
  onKit("resumed", () => void refreshNfc());
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && void refreshNfc());

  // Android back: overlay, then sheet, then back to Read.
  history.replaceState({ root: true }, "");
  history.pushState({}, "");
  window.addEventListener("popstate", () => {
    if (!$("hold").hidden) hideHold();
    else if (!$("sheet").hidden) closeSheet();
    else if (tab !== "read") showTab("read");
    else return;
    history.pushState({}, "");
  });
}

async function start(): Promise<void> {
  wire();
  void setupChrome("#132026", true);
  if (inApp) {
    store = await call<Store>("store");
    await refreshNfc();
  } else {
    nfc = { supported: true, enabled: true };
    // Browser preview (npm run dev): ?demo shows a scanned tag.
    if (new URLSearchParams(location.search).has("demo")) {
      shown = {
        id: "demo", timeMs: Date.now(), uid: "04:A2:3F:1A:6C:58:80", tagType: "NTAG215", tech: "NFC Forum Type 2", used: 58, capacity: 496, writable: true, raw: "",
        contents: [{ kind: "url", url: "https://cafe-sora.example/menu" }, { kind: "wifi", ssid: "Sora Guest", password: "coffee123", auth: "wpa" }],
      };
      store.history = [shown];
    }
  }
  renderAll();
  const want = new URLSearchParams(location.search).get("tab");
  if (want === "write" || want === "saved" || want === "history") showTab(want);
  // Debug builds only: hooks for the emulator smoke test (scripts/smoke).
  if (import.meta.env.TAURI_ENV_DEBUG === "true") {
    (window as unknown as Record<string, unknown>).__tag = {
      read: async (contents: Content[], tagType = "NTAG215") => {
        const e = await encode(contents);
        await onTag({ uid: "04:A2:3F:1A:6C:58:80", tagType, tech: "NFC Forum Type 2", capacity: 496, writable: true, formatted: true, raw: e.base64 });
        return shown?.contents.length ?? 0;
      },
      written: (ok: boolean, error = "") => onWritten({ uid: "", tagType: "NTAG215", tech: "", capacity: 496, writable: true, formatted: true, ok, error }),
      write: (label: string) => startWrite(label, "", false, "write"),
      pretendNfc: () => {
        nfc = { supported: true, enabled: true };
        renderRead();
      },
      store: () => store,
    };
  }
}

void start();
