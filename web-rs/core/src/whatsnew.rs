//! Product changelog of Storm Codex (not the HotS patch notes). `version` grows with the date; the "What's new"
//! panel shows the entries newer than the last seen one. Add an entry at the top for each batch of features.

use crate::i18n::{t_key, Key};

pub const APP_VERSION: &str = "2027.01.01";

pub struct Entry {
    pub version: &'static str,
    pub title: Key,
    pub items: &'static [Key],
}

pub const CHANGELOG: [Entry; 4] = [
    Entry {
        version: "2027.01.01",
        title: t_key("whatsnew.2027_01_01.title"),
        items: &[
            t_key("whatsnew.2027_01_01.item_1"),
            t_key("whatsnew.2027_01_01.item_2"),
            t_key("whatsnew.2027_01_01.item_3"),
        ],
    },
    Entry {
        version: "2026.12.31",
        title: t_key("whatsnew.2026_12_31.title"),
        items: &[
            t_key("whatsnew.2026_12_31.item_1"),
            t_key("whatsnew.2026_12_31.item_2"),
            t_key("whatsnew.2026_12_31.item_3"),
            t_key("whatsnew.2026_12_31.item_4"),
        ],
    },
    Entry {
        version: "2026.09.26",
        title: t_key("whatsnew.2026_09_26.title"),
        items: &[
            t_key("whatsnew.2026_09_26.item_1"),
            t_key("whatsnew.2026_09_26.item_2"),
            t_key("whatsnew.2026_09_26.item_3"),
            t_key("whatsnew.2026_09_26.item_4"),
            t_key("whatsnew.2026_09_26.item_5"),
        ],
    },
    Entry {
        version: "2026.06.16",
        title: t_key("whatsnew.2026_06_16.title"),
        items: &[
            t_key("whatsnew.2026_06_16.item_1"),
            t_key("whatsnew.2026_06_16.item_2"),
            t_key("whatsnew.2026_06_16.item_3"),
            t_key("whatsnew.2026_06_16.item_4"),
            t_key("whatsnew.2026_06_16.item_5"),
        ],
    },
];

/// Entries to show: all of them when forced from the `?` button, else the ones newer than `seen`.
pub fn entries_since(seen: &str, force: bool) -> Vec<&'static Entry> {
    CHANGELOG
        .iter()
        .filter(|c| force || c.version > seen)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_entries_are_shown_unless_forced() {
        assert_eq!(entries_since("", false).len(), 4);
        assert_eq!(entries_since("2026.06.16", false).len(), 3);
        assert_eq!(entries_since("2026.09.26", false).len(), 2);
        assert_eq!(entries_since("2026.12.31", false).len(), 1);
        assert!(entries_since(APP_VERSION, false).is_empty());
        assert_eq!(entries_since(APP_VERSION, true).len(), 4);
    }

    #[test]
    fn the_newest_entry_is_the_app_version() {
        assert_eq!(CHANGELOG[0].version, APP_VERSION);
    }
}
