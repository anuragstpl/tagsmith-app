//! Tags you have scanned (newest first) and records you saved to write again.

use crate::content::Content;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const HISTORY_MAX: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scan {
    pub id: String,
    pub time_ms: i64,
    pub uid: String,
    pub tag_type: String,
    pub tech: String,
    /// Bytes used by the message / bytes the tag can hold for one.
    pub used: u32,
    pub capacity: u32,
    pub writable: bool,
    pub contents: Vec<Content>,
    /// The message bytes, base64 (to copy the tag).
    pub raw: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    pub contents: Vec<Content>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Store {
    pub history: Vec<Scan>,
    pub saved: Vec<Saved>,
}

impl Store {
    pub fn load(path: &Path) -> Store {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)
    }

    pub fn add_scan(&mut self, s: Scan) {
        self.history.insert(0, s);
        self.history.truncate(HISTORY_MAX);
    }

    pub fn add_saved(&mut self, s: Saved) {
        self.saved.retain(|x| x.id != s.id);
        self.saved.insert(0, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_capped_newest_first() {
        let mut st = Store::default();
        for i in 0..(HISTORY_MAX + 5) {
            st.add_scan(Scan { id: i.to_string(), ..Default::default() });
        }
        assert_eq!(st.history.len(), HISTORY_MAX);
        assert_eq!(st.history[0].id, (HISTORY_MAX + 4).to_string());
        st.add_saved(Saved { id: "a".into(), name: "one".into(), ..Default::default() });
        st.add_saved(Saved { id: "a".into(), name: "two".into(), ..Default::default() });
        assert_eq!(st.saved.len(), 1);
        assert_eq!(st.saved[0].name, "two");
    }
}
