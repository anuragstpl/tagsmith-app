//! What a record means to a person: a link, a Wi-Fi network, a contact… and back again.

use crate::ndef::{Record, TNF_ABSOLUTE_URI, TNF_EMPTY, TNF_EXTERNAL, TNF_MIME, TNF_WELL_KNOWN};
use serde::{Deserialize, Serialize};

pub const WIFI_MIME: &str = "application/vnd.wfa.wsc";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiAuth {
    Open,
    Wep,
    #[default]
    Wpa,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Url { url: String },
    Text { text: String, #[serde(default)] lang: String },
    Wifi { ssid: String, #[serde(default)] password: String, #[serde(default)] auth: WifiAuth },
    Contact {
        name: String,
        #[serde(default)]
        phone: String,
        #[serde(default)]
        email: String,
        #[serde(default)]
        org: String,
        #[serde(default)]
        url: String,
    },
    Phone { number: String },
    Email { to: String, #[serde(default)] subject: String, #[serde(default)] body: String },
    Sms { number: String, #[serde(default)] body: String },
    Place { lat: f64, lon: f64, #[serde(default)] label: String },
    App { package: String },
    Empty,
    /// Anything else: shown by its type, kept as bytes.
    Other {
        tnf: u8,
        #[serde(rename = "type")]
        kind: String,
        size: usize,
        #[serde(default)]
        text: String,
    },
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query(q: &str) -> Vec<(String, String)> {
    q.split('&').filter(|p| !p.is_empty()).map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (k.to_ascii_lowercase(), dec(v))
    }).collect()
}

// ---- Wi-Fi (Wi-Fi Simple Configuration credential) ---------------------------------------------

fn tlv(t: u16, v: &[u8]) -> Vec<u8> {
    let mut out = t.to_be_bytes().to_vec();
    out.extend_from_slice(&(v.len() as u16).to_be_bytes());
    out.extend_from_slice(v);
    out
}

fn wifi_payload(ssid: &str, password: &str, auth: WifiAuth) -> Vec<u8> {
    let (a, e): (u16, u16) = match auth {
        WifiAuth::Open => (0x0001, 0x0001),
        WifiAuth::Wep => (0x0001, 0x0002),
        WifiAuth::Wpa => (0x0020, 0x0008),
    };
    let mut cred = tlv(0x1026, &[1]);
    cred.extend(tlv(0x1045, ssid.as_bytes()));
    cred.extend(tlv(0x1003, &a.to_be_bytes()));
    cred.extend(tlv(0x100F, &e.to_be_bytes()));
    cred.extend(tlv(0x1027, if auth == WifiAuth::Open { b"" } else { password.as_bytes() }));
    cred.extend(tlv(0x1020, &[0xff; 6]));
    tlv(0x100E, &cred)
}

fn tlvs(mut b: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    while b.len() >= 4 {
        let t = u16::from_be_bytes([b[0], b[1]]);
        let n = u16::from_be_bytes([b[2], b[3]]) as usize;
        if b.len() < 4 + n {
            break;
        }
        out.push((t, &b[4..4 + n]));
        b = &b[4 + n..];
    }
    out
}

fn parse_wifi(p: &[u8]) -> Option<Content> {
    let cred = tlvs(p).into_iter().find(|(t, _)| *t == 0x100E)?.1;
    let mut ssid = String::new();
    let mut password = String::new();
    let mut auth = WifiAuth::Open;
    let mut enc_wep = false;
    for (t, v) in tlvs(cred) {
        match t {
            0x1045 => ssid = String::from_utf8_lossy(v).into_owned(),
            0x1027 => password = String::from_utf8_lossy(v).into_owned(),
            0x1003 if v.len() == 2 => {
                let a = u16::from_be_bytes([v[0], v[1]]);
                if a & 0x0022 != 0 || a & 0x0002 != 0 || a & 0x0020 != 0 {
                    auth = WifiAuth::Wpa;
                }
            }
            0x100F if v.len() == 2 => enc_wep = u16::from_be_bytes([v[0], v[1]]) == 0x0002,
            _ => {}
        }
    }
    if auth == WifiAuth::Open && enc_wep {
        auth = WifiAuth::Wep;
    }
    Some(Content::Wifi { ssid, password, auth })
}

// ---- Contact (vCard 3.0) ------------------------------------------------------------------------

fn vesc(s: &str) -> String {
    s.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;").replace('\n', "\\n")
}

fn vcard(name: &str, phone: &str, email: &str, org: &str, url: &str) -> String {
    let mut v = String::from("BEGIN:VCARD\r\nVERSION:3.0\r\n");
    v.push_str(&format!("N:;{};;;\r\nFN:{}\r\n", vesc(name), vesc(name)));
    if !org.is_empty() {
        v.push_str(&format!("ORG:{}\r\n", vesc(org)));
    }
    if !phone.is_empty() {
        v.push_str(&format!("TEL;TYPE=CELL:{}\r\n", vesc(phone)));
    }
    if !email.is_empty() {
        v.push_str(&format!("EMAIL:{}\r\n", vesc(email)));
    }
    if !url.is_empty() {
        v.push_str(&format!("URL:{}\r\n", vesc(url)));
    }
    v.push_str("END:VCARD\r\n");
    v
}

/// Splits on `sep` where it is not escaped with a backslash.
fn split_unescaped(v: &str, sep: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut esc = false;
    for ch in v.chars() {
        if esc {
            parts.last_mut().unwrap().push('\\');
            parts.last_mut().unwrap().push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == sep {
            parts.push(String::new());
        } else {
            parts.last_mut().unwrap().push(ch);
        }
    }
    parts
}

fn parse_vcard(s: &str) -> Content {
    let (mut name, mut phone, mut email, mut org, mut url, mut n) = (String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
    let unesc = |v: &str| v.replace("\\n", "\n").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\");
    for line in s.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let key = key.split(';').next().unwrap_or("").to_ascii_uppercase();
        let raw = value.trim();
        let value = unesc(raw);
        match key.as_str() {
            "FN" => name = value,
            "N" if n.is_empty() => n = value.split(';').filter(|p| !p.is_empty()).rev().collect::<Vec<_>>().join(" "),
            "TEL" if phone.is_empty() => phone = value,
            "EMAIL" if email.is_empty() => email = value,
            "ORG" => org = split_unescaped(raw, ';').iter().map(|p| unesc(p)).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "),
            "URL" if url.is_empty() => url = value,
            _ => {}
        }
    }
    if name.is_empty() {
        name = n;
    }
    Content::Contact { name, phone, email, org, url }
}

// ---- Records ↔ content -----------------------------------------------------------------------

impl Content {
    /// The record that stores this content on a tag.
    pub fn to_record(&self) -> Result<Record, String> {
        let r = match self {
            Content::Url { url } => {
                let u = url.trim();
                if u.is_empty() {
                    return Err("Enter a link".into());
                }
                let u = if u.contains(':') { u.to_string() } else { format!("https://{u}") };
                Record::uri(&u)
            }
            Content::Text { text, lang } => {
                if text.is_empty() {
                    return Err("Enter some text".into());
                }
                Record::text(text, lang)
            }
            Content::Wifi { ssid, password, auth } => {
                if ssid.trim().is_empty() {
                    return Err("Enter the network name".into());
                }
                if *auth == WifiAuth::Wpa && password.len() < 8 {
                    return Err("A WPA password has at least 8 characters".into());
                }
                Record::mime(WIFI_MIME, &wifi_payload(ssid, password, *auth))
            }
            Content::Contact { name, phone, email, org, url } => {
                if name.trim().is_empty() {
                    return Err("Enter a name".into());
                }
                Record::mime("text/vcard", vcard(name.trim(), phone.trim(), email.trim(), org.trim(), url.trim()).as_bytes())
            }
            Content::Phone { number } => {
                let n: String = number.chars().filter(|c| c.is_ascii_digit() || *c == '+' || *c == '*' || *c == '#').collect();
                if n.is_empty() {
                    return Err("Enter a phone number".into());
                }
                Record::uri(&format!("tel:{n}"))
            }
            Content::Email { to, subject, body } => {
                if !to.contains('@') {
                    return Err("Enter an email address".into());
                }
                let mut u = format!("mailto:{}", to.trim());
                let mut q = Vec::new();
                if !subject.is_empty() {
                    q.push(format!("subject={}", enc(subject)));
                }
                if !body.is_empty() {
                    q.push(format!("body={}", enc(body)));
                }
                if !q.is_empty() {
                    u.push('?');
                    u.push_str(&q.join("&"));
                }
                Record::uri(&u)
            }
            Content::Sms { number, body } => {
                let n: String = number.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
                if n.is_empty() {
                    return Err("Enter a phone number".into());
                }
                Record::uri(&if body.is_empty() { format!("sms:{n}") } else { format!("sms:{n}?body={}", enc(body)) })
            }
            Content::Place { lat, lon, label } => {
                if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 {
                    return Err("Enter a latitude and longitude".into());
                }
                let mut u = format!("geo:{lat:.6},{lon:.6}");
                if !label.trim().is_empty() {
                    u.push_str(&format!("?q={lat:.6},{lon:.6}({})", enc(label.trim())));
                }
                Record::uri(&u)
            }
            Content::App { package } => {
                let p = package.trim();
                let ok = p.split('.').count() >= 2 && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                if !ok {
                    return Err("Enter an app's package name, like com.example.app".into());
                }
                Record::android_app(p)
            }
            Content::Empty => Record::empty(),
            Content::Other { .. } => return Err("This record can't be rewritten".into()),
        };
        Ok(r)
    }

    pub fn from_record(r: &Record) -> Content {
        if r.tnf == TNF_EMPTY {
            return Content::Empty;
        }
        if let Some(uri) = r.as_uri() {
            return Content::from_uri(&uri);
        }
        if let Some((text, lang)) = r.as_text() {
            return Content::Text { text, lang };
        }
        if r.tnf == TNF_MIME {
            let mime = String::from_utf8_lossy(&r.kind).to_ascii_lowercase();
            if mime == WIFI_MIME {
                if let Some(w) = parse_wifi(&r.payload) {
                    return w;
                }
            }
            if mime == "text/vcard" || mime == "text/x-vcard" {
                return parse_vcard(&String::from_utf8_lossy(&r.payload));
            }
        }
        if r.tnf == TNF_EXTERNAL && r.kind == b"android.com:pkg" {
            return Content::App { package: String::from_utf8_lossy(&r.payload).into_owned() };
        }
        let text = if r.payload.iter().all(|b| b.is_ascii_graphic() || b.is_ascii_whitespace()) {
            String::from_utf8_lossy(&r.payload).chars().take(500).collect()
        } else {
            String::new()
        };
        let kind = match r.tnf {
            TNF_WELL_KNOWN | TNF_MIME | TNF_EXTERNAL | TNF_ABSOLUTE_URI => String::from_utf8_lossy(&r.kind).into_owned(),
            _ => "Unknown".into(),
        };
        Content::Other { tnf: r.tnf, kind, size: r.payload.len(), text }
    }

    fn from_uri(uri: &str) -> Content {
        let lower = uri.to_ascii_lowercase();
        if let Some(n) = lower.strip_prefix("tel:") {
            return Content::Phone { number: dec(&uri[4..4 + n.len()]) };
        }
        if lower.starts_with("mailto:") {
            let rest = &uri[7..];
            let (to, q) = rest.split_once('?').unwrap_or((rest, ""));
            let q = query(q);
            let get = |k: &str| q.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
            return Content::Email { to: dec(to), subject: get("subject"), body: get("body") };
        }
        if lower.starts_with("sms:") || lower.starts_with("smsto:") {
            let rest = &uri[uri.find(':').unwrap() + 1..];
            let (n, q) = rest.split_once('?').unwrap_or((rest, ""));
            let body = query(q).into_iter().find(|(k, _)| k == "body").map(|(_, v)| v).unwrap_or_default();
            return Content::Sms { number: dec(n), body };
        }
        if lower.starts_with("geo:") {
            let rest = &uri[4..];
            let (coords, q) = rest.split_once('?').unwrap_or((rest, ""));
            let mut parts = coords.split(',');
            let lat = parts.next().and_then(|v| v.trim().parse::<f64>().ok());
            let lon = parts.next().and_then(|v| v.split(';').next().unwrap_or("").trim().parse::<f64>().ok());
            if let (Some(lat), Some(lon)) = (lat, lon) {
                let label = query(q)
                    .into_iter()
                    .find(|(k, _)| k == "q")
                    .and_then(|(_, v)| v.split_once('(').map(|(_, l)| l.trim_end_matches(')').to_string()))
                    .unwrap_or_default();
                return Content::Place { lat, lon, label };
            }
        }
        Content::Url { url: uri.to_string() }
    }
}

/// The NDEF message bytes for a list of contents (an empty list erases the tag).
pub fn encode_contents(items: &[Content]) -> Result<Vec<u8>, String> {
    let recs = items.iter().map(|c| c.to_record()).collect::<Result<Vec<_>, _>>()?;
    Ok(crate::ndef::encode(&recs))
}

pub fn decode_contents(bytes: &[u8]) -> Result<Vec<Content>, String> {
    if bytes.is_empty() {
        return Ok(vec![]);
    }
    let recs = crate::ndef::decode(bytes).map_err(|e| format!("This tag's data is damaged ({e:?})"))?;
    Ok(recs.iter().map(Content::from_record).filter(|c| *c != Content::Empty).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(c: Content) -> Content {
        let bytes = encode_contents(&[c]).unwrap();
        decode_contents(&bytes).unwrap().remove(0)
    }

    #[test]
    fn links_and_text() {
        assert_eq!(round(Content::Url { url: "https://cafe-sora.example/menu".into() }), Content::Url { url: "https://cafe-sora.example/menu".into() });
        assert_eq!(round(Content::Url { url: "example.com".into() }), Content::Url { url: "https://example.com".into() });
        assert_eq!(round(Content::Text { text: "Table 4 ☕".into(), lang: "en".into() }), Content::Text { text: "Table 4 ☕".into(), lang: "en".into() });
    }

    #[test]
    fn wifi() {
        let w = Content::Wifi { ssid: "Sora Guest".into(), password: "coffee123".into(), auth: WifiAuth::Wpa };
        assert_eq!(round(w.clone()), w);
        let o = Content::Wifi { ssid: "Open Cafe".into(), password: String::new(), auth: WifiAuth::Open };
        assert_eq!(round(o.clone()), o);
        assert!(encode_contents(&[Content::Wifi { ssid: "x".into(), password: "short".into(), auth: WifiAuth::Wpa }]).is_err());
        // The record is the Wi-Fi Simple Configuration MIME type Android understands.
        let rec = w.to_record().unwrap();
        assert_eq!(rec.kind, WIFI_MIME.as_bytes());
        assert_eq!(&rec.payload[..2], &[0x10, 0x0E]);
    }

    #[test]
    fn contact() {
        let c = Content::Contact { name: "Priya Nair".into(), phone: "+65 8123 4567".into(), email: "priya@example.com".into(), org: "Sora; Co".into(), url: String::new() };
        assert_eq!(round(c.clone()), c);
    }

    #[test]
    fn uris() {
        assert_eq!(round(Content::Phone { number: "+65 8123-4567".into() }), Content::Phone { number: "+6581234567".into() });
        let e = Content::Email { to: "hi@example.com".into(), subject: "Table 4 & bill".into(), body: "Thanks!".into() };
        assert_eq!(round(e.clone()), e);
        let s = Content::Sms { number: "+6581234567".into(), body: "On my way".into() };
        assert_eq!(round(s.clone()), s);
        let p = round(Content::Place { lat: 1.28, lon: 103.85, label: "Marina Bay".into() });
        assert_eq!(p, Content::Place { lat: 1.28, lon: 103.85, label: "Marina Bay".into() });
        assert_eq!(round(Content::App { package: "com.example.app".into() }), Content::App { package: "com.example.app".into() });
        assert!(Content::App { package: "nope".into() }.to_record().is_err());
    }

    #[test]
    fn erase_and_unknown() {
        assert_eq!(decode_contents(&encode_contents(&[]).unwrap()).unwrap(), vec![]);
        let odd = crate::ndef::encode(&[Record::mime("application/x-thing", b"\x00\x01")]);
        match &decode_contents(&odd).unwrap()[0] {
            Content::Other { kind, size, .. } => {
                assert_eq!(kind, "application/x-thing");
                assert_eq!(*size, 2);
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn serde_shape() {
        let j = serde_json::to_string(&Content::Wifi { ssid: "a".into(), password: "b".into(), auth: WifiAuth::Wpa }).unwrap();
        assert_eq!(j, r#"{"kind":"wifi","ssid":"a","password":"b","auth":"wpa"}"#);
        let c: Content = serde_json::from_str(r#"{"kind":"url","url":"x.com"}"#).unwrap();
        assert_eq!(c, Content::Url { url: "x.com".into() });
    }
}
