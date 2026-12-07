//! Replay folder detection.
//!
//! Heroes of the Storm stores replays under:
//! - Windows: `Documents/Heroes of the Storm/Accounts/{account_id}/{toon_handle}/Replays/Multiplayer`
//!   (resolved via `dirs::document_dir`, so OneDrive-relocated Documents folders work).
//! - macOS: `~/Library/Application Support/Blizzard/Heroes of the Storm/Accounts/{account_id}/{toon_handle}/Replays/Multiplayer`
//!   (resolved via `dirs::data_dir`), with `Documents/Heroes of the Storm/Accounts` also checked as fallback.

use std::path::{Path, PathBuf};

/// Maximum folder depth explored by [`find_replay_dirs_under`].
const MAX_DEPTH: u32 = 8;

/// Every `Replays/Multiplayer` folder of the local HotS install (empty folders included, they
/// are watched for new games). Empty when the game is not installed.
pub fn detect_replay_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(app_support) = dirs::data_dir() {
        out.extend(detect_replay_dirs_in_macos_data_dir(&app_support));
    }
    if let Some(documents) = dirs::document_dir() {
        out.extend(detect_replay_dirs_in(&documents));
    }
    out.sort();
    out.dedup();
    out
}

/// [`detect_replay_dirs`] for an explicit Documents folder (`<documents>/Heroes of the Storm/Accounts`).
pub fn detect_replay_dirs_in(documents: &Path) -> Vec<PathBuf> {
    detect_replay_dirs_in_accounts(&documents.join("Heroes of the Storm").join("Accounts"))
}

/// [`detect_replay_dirs`] for an explicit macOS Application Support folder
/// (`<data_dir>/Blizzard/Heroes of the Storm/Accounts`).
pub fn detect_replay_dirs_in_macos_data_dir(data_dir: &Path) -> Vec<PathBuf> {
    detect_replay_dirs_in_accounts(
        &data_dir
            .join("Blizzard")
            .join("Heroes of the Storm")
            .join("Accounts"),
    )
}

fn detect_replay_dirs_in_accounts(accounts: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for account in subdirs(accounts) {
        for toon in subdirs(&account) {
            let replay_dir = toon.join("Replays").join("Multiplayer");
            if replay_dir.is_dir() {
                out.push(replay_dir);
            }
        }
    }
    out.sort();
    out
}

/// Every folder under `parent` (depth ≤ 8, `parent` included) that contains at least one
/// `.StormReplay`. Lets the user point at a single parent (a backup drive, several accounts)
/// without knowing the `Accounts/<id>/<toon>/Replays/Multiplayer` layout.
pub fn find_replay_dirs_under(parent: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(parent.to_path_buf(), 0u32)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut has_replay = false;
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            // `FileType::is_dir` does not follow symlinks/junctions, preventing traversal loops.
            if ft.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if ft.is_file() && !has_replay && is_storm_replay(&path) {
                has_replay = true;
            }
        }
        if has_replay {
            out.push(dir);
        }
    }

    out.sort();
    out.dedup();
    out
}

/// True for a `.StormReplay` file name (extension compared case-insensitively).
pub fn is_storm_replay(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("StormReplay"))
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn detects_macos_application_support_replay_folders() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let replays = tmp
            .path()
            .join("Blizzard")
            .join("Heroes of the Storm")
            .join("Accounts")
            .join("123456")
            .join("2-Hero-1-99999")
            .join("Replays")
            .join("Multiplayer");
        std::fs::create_dir_all(&replays).expect("create replay dir");
        assert_eq!(
            detect_replay_dirs_in_macos_data_dir(tmp.path()),
            vec![replays]
        );
        assert!(detect_replay_dirs_in(tmp.path()).is_empty());
    }
}
