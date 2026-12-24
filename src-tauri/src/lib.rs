//! Tagsmith: the app's commands. The native side (Kotlin/Swift) talks to the NFC chip and
//! hands over raw NDEF bytes; this side turns them into links, Wi-Fi networks, contacts…
//! (and back, for writing), and keeps the scan history and saved records.

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tagsmith_core::{decode_contents, encode_contents, Content, Saved, Scan, Store};
use tauri::{Manager, State};

struct App {
    store: Mutex<Store>,
    data: PathBuf,
    cache: PathBuf,
}

type Res<T> = Result<T, String>;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("t{:x}{:x}", now_ms(), N.fetch_add(1, Ordering::Relaxed))
}

impl App {
    fn path(&self) -> PathBuf {
        self.data.join("tagsmith.json")
    }
    fn change(&self, f: impl FnOnce(&mut Store)) -> Res<Store> {
        let mut s = self.store.lock().unwrap();
        f(&mut s);
        s.save(&self.path()).map_err(|e| format!("Could not save: {e}"))?;
        Ok(s.clone())
    }
}

#[tauri::command]
fn store(state: State<App>) -> Store {
    state.store.lock().unwrap().clone()
}

#[derive(Serialize)]
struct Encoded {
    base64: String,
    size: usize,
}

/// The NDEF message for these records (empty list: an erased tag).
#[tauri::command]
fn encode(contents: Vec<Content>) -> Res<Encoded> {
    let bytes = encode_contents(&contents)?;
    Ok(Encoded { size: bytes.len(), base64: B64.encode(bytes) })
}

#[tauri::command]
fn decode(base64: String) -> Res<Vec<Content>> {
    let bytes = B64.decode(base64.trim()).map_err(|e| e.to_string())?;
    decode_contents(&bytes)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TagIn {
    uid: String,
    tag_type: String,
    tech: String,
    capacity: u32,
    writable: bool,
    raw: String,
}

#[derive(Serialize)]
struct Scanned {
    scan: Scan,
    store: Store,
}

/// A tag was read: decode it and put it at the top of the history.
#[tauri::command]
fn add_scan(state: State<App>, tag: TagIn) -> Res<Scanned> {
    let bytes = B64.decode(tag.raw.trim()).unwrap_or_default();
    let contents = decode_contents(&bytes).unwrap_or_else(|e| vec![Content::Other { tnf: 5, kind: "Damaged data".into(), size: bytes.len(), text: e }]);
    let scan = Scan {
        id: new_id(),
        time_ms: now_ms(),
        uid: tag.uid.chars().take(64).collect(),
        tag_type: tag.tag_type.chars().take(64).collect(),
        tech: tag.tech.chars().take(200).collect(),
        used: bytes.len() as u32,
        capacity: tag.capacity,
        writable: tag.writable,
        contents,
        raw: tag.raw,
    };
    let s = scan.clone();
    let store = state.change(move |st| st.add_scan(s))?;
    Ok(Scanned { scan, store })
}

#[tauri::command]
fn delete_scan(state: State<App>, id: String) -> Res<Store> {
    state.change(|s| s.history.retain(|x| x.id != id))
}

#[tauri::command]
fn clear_history(state: State<App>) -> Res<Store> {
    state.change(|s| s.history.clear())
}

#[tauri::command]
fn save_records(state: State<App>, name: String, contents: Vec<Content>) -> Res<Store> {
    encode_contents(&contents)?;
    let name: String = name.trim().chars().take(60).collect();
    let saved = Saved { id: new_id(), name: if name.is_empty() { "Saved tag".into() } else { name }, created_ms: now_ms(), contents };
    state.change(move |s| s.add_saved(saved))
}

#[tauri::command]
fn delete_saved(state: State<App>, id: String) -> Res<Store> {
    state.change(|s| s.saved.retain(|x| x.id != id))
}

/// A contact card file for the phone's Contacts app.
#[tauri::command]
fn contact_file(state: State<App>, content: Content) -> Res<String> {
    let rec = content.to_record()?;
    let dir = state.cache.join("share");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("contact.vcf");
    std::fs::write(&path, rec.payload).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

fn app_dirs(app: &tauri::App) -> (PathBuf, PathBuf) {
    let p = app.path();
    let data = p.app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("tagsmith"));
    let cache = p.app_cache_dir().unwrap_or_else(|_| data.join("cache"));
    (data, cache)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_mobilekit::init())
        .setup(|app| {
            let (data, cache) = app_dirs(app);
            let _ = std::fs::create_dir_all(&data);
            let _ = std::fs::create_dir_all(&cache);
            let store = Store::load(&data.join("tagsmith.json"));
            app.manage(App { store: Mutex::new(store), data, cache });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            store,
            encode,
            decode,
            add_scan,
            delete_scan,
            clear_history,
            save_records,
            delete_saved,
            contact_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tagsmith");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode() {
        let e = encode(vec![Content::Url { url: "https://example.com".into() }]).unwrap();
        assert_eq!(decode(e.base64).unwrap(), vec![Content::Url { url: "https://example.com".into() }]);
        assert!(encode(vec![Content::Url { url: "".into() }]).is_err());
    }
}
