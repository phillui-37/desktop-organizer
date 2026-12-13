use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::item_from_dropped_path;
use crate::groups::{FenceGroup, GroupItem, GroupVisibility, LaunchTarget};
use crate::tags::normalize_tags;

pub const DESKTOP_INBOX_GROUP_ID: &str = "desktop-inbox";
pub const DESKTOP_INBOX_TITLE: &str = "Desktop Inbox";

/// Per-device sidecar metadata for the opt-in runtime-projected `~/Desktop` Inbox.
/// Persisted in `desktop-state.toml` so temporary desktop files are never written to `groups.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopInboxState {
    pub tags: BTreeMap<String, Vec<String>>,
    pub hidden_files: BTreeSet<String>,
}

impl DesktopInboxState {
    pub fn set_tags(&mut self, file_name: &str, raw_tags: &[String]) {
        let normalized = normalize_tags(raw_tags);
        if normalized.is_empty() {
            self.tags.remove(file_name);
        } else {
            self.tags.insert(file_name.to_string(), normalized);
        }
    }

    pub fn hide_file(&mut self, file_name: &str) {
        self.hidden_files.insert(file_name.to_string());
    }

    pub fn unhide_file(&mut self, file_name: &str) {
        self.hidden_files.remove(file_name);
    }

    /// Update tag metadata from an edited `Desktop Inbox` runtime group without touching files on disk.
    pub fn sync_tags_from_group(&mut self, group: &FenceGroup) {
        for item in &group.items {
            if let Some(key) = inbox_entry_key(item) {
                self.set_tags(&key, &item.tags);
            }
        }
    }
}

/// Default `~/Desktop` directory for a given user home directory.
pub fn default_desktop_dir(home_dir: &Path) -> PathBuf {
    home_dir.join("Desktop")
}

/// Returns true for OS metadata / hidden dotfiles that should not appear in Desktop Inbox.
pub fn is_ignored_desktop_entry(file_name: &str) -> bool {
    let trimmed = file_name.trim();
    if trimmed.is_empty() || trimmed.starts_with('.') {
        return true;
    }
    trimmed.eq_ignore_ascii_case("desktop.ini") || trimmed.eq_ignore_ascii_case("thumbs.db")
}

/// Extract the `desktop-state.toml` filename key for a projected Desktop Inbox item.
pub fn inbox_entry_key(item: &GroupItem) -> Option<String> {
    let path = match &item.target {
        LaunchTarget::Portable { path, .. } => path.as_path(),
        LaunchTarget::Folder { path } => path.as_path(),
        LaunchTarget::App { app_id } => Path::new(app_id),
        LaunchTarget::Url { .. } => return None,
    };
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
}

/// Non-destructively project real entries inside `desktop_dir` into a virtual `FenceGroup`.
/// Never moves, renames, deletes, or symlinks files, and skips dotfiles/OS metadata.
pub fn project_desktop_inbox(desktop_dir: &Path, state: &DesktopInboxState) -> FenceGroup {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(desktop_dir) {
        for entry in read_dir.flatten() {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if is_ignored_desktop_entry(&file_name) || state.hidden_files.contains(&file_name) {
                continue;
            }
            entries.push((file_name, entry.path()));
        }
    }

    entries.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut used_ids: HashSet<String> = HashSet::new();
    let mut items = Vec::with_capacity(entries.len());

    for (file_name, path) in entries {
        let mut item = item_from_dropped_path(&path);
        // Preserve filename clarity for regular files in ~/Desktop (e.g. notes.md vs notes.txt)
        // while keeping parsed display names for .app and .desktop bundles.
        if matches!(item.target, LaunchTarget::Portable { .. }) {
            item.name = file_name.clone();
        }
        let base_id = format!("inbox-{}", item.id);
        let mut unique_id = base_id.clone();
        let mut suffix = 2usize;
        while !used_ids.insert(unique_id.clone()) {
            unique_id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        item.id = unique_id;
        let state_key = inbox_entry_key(&item).unwrap_or_else(|| file_name.clone());
        if let Some(raw_tags) = state.tags.get(&state_key).or_else(|| state.tags.get(&file_name)) {
            item.tags = normalize_tags(raw_tags);
        }
        items.push(item);
    }

    FenceGroup {
        id: DESKTOP_INBOX_GROUP_ID.to_string(),
        title: DESKTOP_INBOX_TITLE.to_string(),
        visibility: GroupVisibility::Normal,
        hotkey: None,
        dismiss_on_launch: None,
        theme_override: None,
        items,
    }
}
