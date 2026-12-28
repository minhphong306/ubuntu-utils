use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A single clipboard history item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    /// Seconds since the UNIX epoch.
    pub timestamp: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct HistoryFile {
    entries: Vec<ClipboardEntry>,
}

/// Deduplicated, capped clipboard history. Entries are stored newest-first.
#[derive(Debug)]
pub struct ClipboardHistory {
    entries: Vec<ClipboardEntry>,
    cap: usize,
}

impl ClipboardHistory {
    pub fn new(cap: usize) -> Self {
        Self {
            entries: Vec::new(),
            cap: cap.max(1),
        }
    }

    /// Insert `text` at the front of the history. If the same text already
    /// exists it is moved to the front and its timestamp is refreshed.
    /// Empty/whitespace-only text is ignored.
    pub fn push(&mut self, text: String, timestamp: i64) {
        if text.trim().is_empty() {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.text == text) {
            self.entries.remove(pos);
        }
        self.entries.insert(0, ClipboardEntry { text, timestamp });
        self.entries.truncate(self.cap);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Load history from a JSON file. Missing or malformed files produce
    /// an empty history.
    pub fn load(path: &Path, cap: usize) -> Self {
        let mut history = Self::new(cap);
        if let Ok(text) = std::fs::read_to_string(path) {
            match serde_json::from_str::<HistoryFile>(&text) {
                Ok(file) => {
                    history.entries = file.entries;
                    history.entries.truncate(history.cap);
                }
                Err(_) => eprintln!("ubuntu-utils: ignoring malformed {}", path.display()),
            }
        }
        history
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = HistoryFile {
            entries: self.entries.clone(),
        };
        let json = serde_json::to_string_pretty(&file)
            .map_err(io::Error::other)?;
        std::fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_inserts_newest_first() {
        let mut h = ClipboardHistory::new(10);
        h.push("one".into(), 1);
        h.push("two".into(), 2);
        assert_eq!(h.entries()[0].text, "two");
        assert_eq!(h.entries()[1].text, "one");
    }

    #[test]
    fn push_deduplicates_and_moves_to_front() {
        let mut h = ClipboardHistory::new(10);
        h.push("one".into(), 1);
        h.push("two".into(), 2);
        h.push("one".into(), 3);
        assert_eq!(h.len(), 2);
        assert_eq!(h.entries()[0].text, "one");
        assert_eq!(h.entries()[0].timestamp, 3);
    }

    #[test]
    fn push_ignores_empty_text() {
        let mut h = ClipboardHistory::new(10);
        h.push("   ".into(), 1);
        h.push(String::new(), 1);
        assert!(h.entries().is_empty());
    }

    #[test]
    fn cap_is_enforced() {
        let mut h = ClipboardHistory::new(3);
        for i in 0..5 {
            h.push(format!("item{i}"), i);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.entries()[0].text, "item4");
        assert_eq!(h.entries()[2].text, "item2");
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("uu-test-{}", std::process::id()));
        let path = dir.join("history.json");
        let mut h = ClipboardHistory::new(10);
        h.push("alpha".into(), 100);
        h.push("beta".into(), 200);
        h.save(&path).unwrap();

        let loaded = ClipboardHistory::load(&path, 10);
        assert_eq!(loaded.entries(), h.entries());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_missing_file_is_empty() {
        let h = ClipboardHistory::load(Path::new("/nonexistent/history.json"), 10);
        assert_eq!(h.len(), 0);
    }

    #[test]
    fn load_respects_cap() {
        let dir = std::env::temp_dir().join(format!("uu-test-cap-{}", std::process::id()));
        let path = dir.join("history.json");
        let mut h = ClipboardHistory::new(10);
        for i in 0..10 {
            h.push(format!("item{i}"), i);
        }
        h.save(&path).unwrap();

        let loaded = ClipboardHistory::load(&path, 4);
        assert_eq!(loaded.len(), 4);
        assert_eq!(loaded.entries()[0].text, "item9");
        std::fs::remove_dir_all(&dir).ok();
    }
}
