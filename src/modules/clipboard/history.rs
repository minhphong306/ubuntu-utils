use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Name of the built-in tab every new clip lands in. It cannot be
/// renamed or deleted.
pub const DEFAULT_TAB: &str = "Clipboard";

/// A single clipboard history item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    /// Seconds since the UNIX epoch.
    pub timestamp: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct TabData {
    name: String,
    entries: Vec<ClipboardEntry>,
}

/// On-disk format, version 2: a list of named tabs.
#[derive(Debug, Serialize, Deserialize)]
struct HistoryFileV2 {
    version: u32,
    tabs: Vec<TabData>,
}

/// On-disk format, version 1 (flat entry list).
#[derive(Debug, Deserialize)]
struct HistoryFileV1 {
    entries: Vec<ClipboardEntry>,
}

/// Deduplicated, capped clipboard history organized into named tabs.
/// Entries inside each tab are stored newest-first. New clips always go
/// to the default tab.
#[derive(Debug)]
pub struct ClipboardHistory {
    tabs: Vec<TabData>,
    cap: usize,
}

impl ClipboardHistory {
    pub fn new(cap: usize) -> Self {
        Self {
            tabs: vec![TabData {
                name: DEFAULT_TAB.to_string(),
                entries: Vec::new(),
            }],
            cap: cap.max(1),
        }
    }

    /// Insert `text` at the front of the default tab. If the same text
    /// already exists anywhere in that tab it is moved to the front and
    /// its timestamp refreshed. Empty/whitespace-only text is ignored.
    pub fn push(&mut self, text: String, timestamp: i64) {
        self.push_to(DEFAULT_TAB, text, timestamp);
    }

    /// Like [`Self::push`], but targets a specific tab. A missing tab
    /// name is silently ignored.
    pub fn push_to(&mut self, tab: &str, text: String, timestamp: i64) {
        if text.trim().is_empty() {
            return;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.name == tab) else {
            return;
        };
        if let Some(pos) = tab.entries.iter().position(|e| e.text == text) {
            tab.entries.remove(pos);
        }
        tab.entries.insert(0, ClipboardEntry { text, timestamp });
        tab.entries.truncate(self.cap);
    }

    /// Entries of a tab, newest-first. Missing tabs yield an empty slice.
    pub fn entries(&self, tab: &str) -> &[ClipboardEntry] {
        self.tabs
            .iter()
            .find(|t| t.name == tab)
            .map(|t| t.entries.as_slice())
            .unwrap_or(&[])
    }

    /// Tab names in order; the default tab is always first.
    pub fn tab_names(&self) -> Vec<&str> {
        self.tabs.iter().map(|t| t.name.as_str()).collect()
    }

    /// Create a new empty tab. Fails for the default name, duplicates,
    /// or blank names.
    pub fn add_tab(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || self.tab_names().contains(&name) {
            return false;
        }
        self.tabs.push(TabData {
            name: name.to_string(),
            entries: Vec::new(),
        });
        true
    }

    /// Delete a tab and its entries. The default tab cannot be deleted.
    pub fn remove_tab(&mut self, name: &str) -> bool {
        if name == DEFAULT_TAB {
            return false;
        }
        let Some(pos) = self.tabs.iter().position(|t| t.name == name) else {
            return false;
        };
        self.tabs.remove(pos);
        true
    }

    /// Rename a tab. The default tab cannot be renamed, and the new name
    /// must be non-blank and unused.
    pub fn rename_tab(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if old == DEFAULT_TAB || new.is_empty() || self.tab_names().contains(&new) {
            return false;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.name == old) else {
            return false;
        };
        tab.name = new.to_string();
        true
    }

    /// Move the entry at `index` of `from` to the front of `to`. Fails
    /// when the index is out of range, `to` does not exist, or the tabs
    /// are identical.
    pub fn move_entry(&mut self, from: &str, index: usize, to: &str) -> bool {
        if from == to || !self.tab_names().contains(&to) {
            return false;
        }
        let Some(src) = self.tabs.iter_mut().find(|t| t.name == from) else {
            return false;
        };
        if index >= src.entries.len() {
            return false;
        }
        let entry = src.entries.remove(index);
        // Keep the destination deduplicated.
        let dst = self.tabs.iter_mut().find(|t| t.name == to).unwrap();
        if let Some(pos) = dst.entries.iter().position(|e| e.text == entry.text) {
            dst.entries.remove(pos);
        }
        dst.entries.insert(0, entry);
        dst.entries.truncate(self.cap);
        true
    }

    /// Wipe the entries of a tab. Used by "Clear history".
    pub fn clear_tab(&mut self, tab: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.name == tab) {
            tab.entries.clear();
        }
    }

    /// Load history from a JSON file. Version-1 files (flat list) are
    /// migrated into the default tab. Missing or malformed files produce
    /// an empty history.
    pub fn load(path: &Path, cap: usize) -> Self {
        let mut history = Self::new(cap);
        let Ok(text) = std::fs::read_to_string(path) else {
            return history;
        };
        if let Ok(file) = serde_json::from_str::<HistoryFileV2>(&text) {
            for tab in file.tabs {
                // Skip a duplicate default tab defensively.
                if tab.name == DEFAULT_TAB {
                    history.tabs[0].entries = tab.entries;
                    history.tabs[0].entries.truncate(history.cap);
                } else if history.add_tab(&tab.name) {
                    let last = history.tabs.last_mut().unwrap();
                    last.entries = tab.entries;
                    last.entries.truncate(history.cap);
                }
            }
        } else if let Ok(file) = serde_json::from_str::<HistoryFileV1>(&text) {
            history.tabs[0].entries = file.entries;
            history.tabs[0].entries.truncate(history.cap);
        } else {
            eprintln!("ubuntu-utils: ignoring malformed {}", path.display());
        }
        history
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = HistoryFileV2 {
            version: 2,
            tabs: self
                .tabs
                .iter()
                .map(|t| TabData {
                    name: t.name.clone(),
                    entries: t.entries.clone(),
                })
                .collect(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
        std::fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("uu-{tag}-{}", std::process::id()));
        dir.join("history.json")
    }

    #[test]
    fn push_goes_to_default_tab() {
        let mut h = ClipboardHistory::new(10);
        h.add_tab("Work");
        h.push("hello".into(), 1);
        assert_eq!(h.entries(DEFAULT_TAB)[0].text, "hello");
        assert!(h.entries("Work").is_empty());
    }

    #[test]
    fn push_deduplicates_and_moves_to_front() {
        let mut h = ClipboardHistory::new(10);
        h.push("one".into(), 1);
        h.push("two".into(), 2);
        h.push("one".into(), 3);
        assert_eq!(h.entries(DEFAULT_TAB).len(), 2);
        assert_eq!(h.entries(DEFAULT_TAB)[0].text, "one");
        assert_eq!(h.entries(DEFAULT_TAB)[0].timestamp, 3);
    }

    #[test]
    fn push_ignores_empty_text() {
        let mut h = ClipboardHistory::new(10);
        h.push("   ".into(), 1);
        h.push(String::new(), 1);
        assert!(h.entries(DEFAULT_TAB).is_empty());
    }

    #[test]
    fn cap_is_enforced_per_tab() {
        let mut h = ClipboardHistory::new(3);
        h.add_tab("Work");
        for i in 0..5 {
            h.push(format!("item{i}"), i);
            h.push_to("Work", format!("w{i}"), i);
        }
        assert_eq!(h.entries(DEFAULT_TAB).len(), 3);
        assert_eq!(h.entries("Work").len(), 3);
        assert_eq!(h.entries("Work")[0].text, "w4");
    }

    #[test]
    fn add_tab_rules() {
        let mut h = ClipboardHistory::new(10);
        assert!(h.add_tab("Work"));
        assert!(!h.add_tab("Work")); // duplicate
        assert!(!h.add_tab(DEFAULT_TAB)); // default exists
        assert!(!h.add_tab("   ")); // blank
        assert_eq!(h.tab_names(), vec!["Clipboard", "Work"]);
    }

    #[test]
    fn remove_tab_rules() {
        let mut h = ClipboardHistory::new(10);
        h.add_tab("Work");
        assert!(!h.remove_tab(DEFAULT_TAB));
        assert!(h.remove_tab("Work"));
        assert!(!h.remove_tab("Work"));
    }

    #[test]
    fn rename_tab_rules() {
        let mut h = ClipboardHistory::new(10);
        h.add_tab("Work");
        assert!(h.rename_tab("Work", "Job"));
        assert_eq!(h.tab_names(), vec!["Clipboard", "Job"]);
        assert!(!h.rename_tab(DEFAULT_TAB, "X"));
        assert!(!h.rename_tab("Job", DEFAULT_TAB));
        assert!(!h.rename_tab("Nope", "X"));
    }

    #[test]
    fn move_entry_moves_and_dedupes() {
        let mut h = ClipboardHistory::new(10);
        h.add_tab("Work");
        h.push("a".into(), 1);
        h.push("b".into(), 2);
        h.push_to("Work", "b".into(), 0); // duplicate in destination

        assert!(h.move_entry(DEFAULT_TAB, 0, "Work"));
        assert_eq!(h.entries(DEFAULT_TAB).len(), 1);
        assert_eq!(h.entries(DEFAULT_TAB)[0].text, "a");
        assert_eq!(h.entries("Work").len(), 1);
        assert_eq!(h.entries("Work")[0].timestamp, 2);
    }

    #[test]
    fn move_entry_rejects_bad_args() {
        let mut h = ClipboardHistory::new(10);
        h.push("a".into(), 1);
        assert!(!h.move_entry(DEFAULT_TAB, 0, DEFAULT_TAB)); // same tab
        assert!(!h.move_entry(DEFAULT_TAB, 5, "X")); // out of range
        assert!(!h.move_entry(DEFAULT_TAB, 0, "Nope")); // missing dest
    }

    #[test]
    fn save_and_load_roundtrip_with_tabs() {
        let path = temp_path("rt");
        let mut h = ClipboardHistory::new(10);
        h.add_tab("Work");
        h.push("alpha".into(), 100);
        h.push_to("Work", "beta".into(), 200);
        h.save(&path).unwrap();

        let loaded = ClipboardHistory::load(&path, 10);
        assert_eq!(loaded.tab_names(), h.tab_names());
        assert_eq!(loaded.entries(DEFAULT_TAB), h.entries(DEFAULT_TAB));
        assert_eq!(loaded.entries("Work"), h.entries("Work"));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn load_migrates_v1_file() {
        let path = temp_path("v1");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"entries":[{"text":"old","timestamp":7},{"text":"older","timestamp":3}]}"#,
        )
        .unwrap();

        let h = ClipboardHistory::load(&path, 10);
        assert_eq!(h.tab_names(), vec![DEFAULT_TAB]);
        assert_eq!(h.entries(DEFAULT_TAB).len(), 2);
        assert_eq!(h.entries(DEFAULT_TAB)[0].text, "old");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn load_missing_file_is_empty() {
        let h = ClipboardHistory::load(Path::new("/nonexistent/history.json"), 10);
        assert_eq!(h.tab_names(), vec![DEFAULT_TAB]);
        assert!(h.entries(DEFAULT_TAB).is_empty());
    }

    #[test]
    fn load_respects_cap() {
        let path = temp_path("cap");
        let mut h = ClipboardHistory::new(10);
        for i in 0..10 {
            h.push(format!("item{i}"), i);
        }
        h.save(&path).unwrap();

        let loaded = ClipboardHistory::load(&path, 4);
        assert_eq!(loaded.entries(DEFAULT_TAB).len(), 4);
        assert_eq!(loaded.entries(DEFAULT_TAB)[0].text, "item9");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
