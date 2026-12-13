use std::collections::BTreeSet;

use crate::groups::GroupItem;

/// Normalize a user-authored tag: trim whitespace, strip leading `#`, lowercase Unicode.
/// Returns `None` if nothing remains.
pub fn normalize_tag(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_start_matches('#').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_lowercase())
    }
}

/// Normalize and deduplicate a slice of user tags while preserving first-seen order.
pub fn normalize_tags(raw_tags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in raw_tags {
        if let Some(norm) = normalize_tag(raw) {
            if !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    out
}

/// Add a normalized user tag to an item if not already present (case-insensitive).
pub fn add_tag(item: &mut GroupItem, raw: &str) -> bool {
    let Some(norm) = normalize_tag(raw) else {
        return false;
    };
    if item
        .tags
        .iter()
        .any(|existing| normalize_tag(existing).as_deref() == Some(norm.as_str()))
    {
        return false;
    }
    item.tags.push(norm);
    true
}

/// Remove a tag from an item (case-insensitive). Returns true if removed.
pub fn remove_tag(item: &mut GroupItem, raw: &str) -> bool {
    let Some(norm) = normalize_tag(raw) else {
        return false;
    };
    let before = item.tags.len();
    item.tags
        .retain(|existing| normalize_tag(existing).as_deref() != Some(norm.as_str()));
    item.tags.len() != before
}

/// Collect all distinct normalized tags present across items in a group, sorted ascending.
pub fn collect_group_tags(items: &[GroupItem]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for item in items {
        for tag in &item.tags {
            if let Some(norm) = normalize_tag(tag) {
                set.insert(norm);
            }
        }
    }
    set.into_iter().collect()
}
