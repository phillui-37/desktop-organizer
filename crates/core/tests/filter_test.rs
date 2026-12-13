use desktop_organizer_core::filter::{FilterQuery, filter_items};
use desktop_organizer_core::groups::{GroupItem, LaunchTarget};
use desktop_organizer_core::tags::{add_tag, collect_group_tags, normalize_tag, remove_tag};

fn sample_item(id: &str, name: &str, tags: &[&str]) -> GroupItem {
    GroupItem {
        id: id.into(),
        name: name.into(),
        tags: tags.iter().map(|t| (*t).to_string()).collect(),
        target: LaunchTarget::Url {
            url: "https://example.com".into(),
        },
        icon: None,
    }
}

#[test]
fn tag_normalization_strips_hash_trims_and_deduplicates_case_insensitively() {
    assert_eq!(normalize_tag("  #Dev  "), Some("dev".into()));
    assert_eq!(normalize_tag("##Portable"), Some("portable".into()));
    assert_eq!(normalize_tag("   "), None);
    assert_eq!(normalize_tag("#"), None);
    assert_eq!(normalize_tag("工具"), Some("工具".into()));

    let mut item = sample_item("a", "Tool", &[]);
    assert!(add_tag(&mut item, " #Dev "));
    assert!(!add_tag(&mut item, "dev"));
    assert!(!add_tag(&mut item, "DEV"));
    assert!(!add_tag(&mut item, "  # "));
    assert_eq!(item.tags, vec!["dev"]);

    assert!(remove_tag(&mut item, "#DEV"));
    assert!(!remove_tag(&mut item, "dev"));
    assert!(item.tags.is_empty());
}

#[test]
fn collect_group_tags_returns_sorted_deduplicated_normalized_tags() {
    let items = vec![
        sample_item("1", "A", &["Dev", "cli"]),
        sample_item("2", "B", &["#dev", "Portable"]),
    ];
    assert_eq!(collect_group_tags(&items), vec!["cli", "dev", "portable"]);
}

#[test]
fn hash_tags_combine_with_logical_and() {
    let items = vec![
        sample_item("1", "VS Code", &["dev", "editor"]),
        sample_item("2", "Neovim AppImage", &["dev", "portable"]),
        sample_item("3", "Krita AppImage", &["art", "portable"]),
    ];
    let q = FilterQuery::parse("#dev #portable");
    assert_eq!(q.required_tags, vec!["dev", "portable"]);
    assert!(q.text_tokens.is_empty());

    let matches = filter_items(&items, &q);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].item_index, 1);
}

#[test]
fn plain_tokens_match_shortcut_name_or_tags_including_cjk_and_subsequence() {
    let items = vec![
        sample_item("1", "螢幕截圖工具", &["utility"]),
        sample_item("2", "VS Code", &["ide"]),
        sample_item("3", "Ripgrep Helper", &["cli", "search"]),
    ];

    let cjk = filter_items(&items, &FilterQuery::parse("截圖"));
    assert_eq!(cjk.len(), 1);
    assert_eq!(cjk[0].item_index, 0);

    let fuzzy = filter_items(&items, &FilterQuery::parse("vsc"));
    assert_eq!(fuzzy.len(), 1);
    assert_eq!(fuzzy[0].item_index, 1);

    let by_tag = filter_items(&items, &FilterQuery::parse("cli"));
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].item_index, 2);
}

#[test]
fn mixed_tag_and_name_query_ranks_prefix_above_subsequence() {
    let items = vec![
        sample_item("1", "Cloud Node", &["dev"]),
        sample_item("2", "Code", &["dev"]),
        sample_item("3", "Code", &["media"]),
    ];
    let matches = filter_items(&items, &FilterQuery::parse("#dev code"));
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].item_index, 1);
    assert_eq!(matches[1].item_index, 0);
    assert!(matches[0].score > matches[1].score);
}

#[test]
fn empty_or_whitespace_query_returns_all_items_in_original_order() {
    let items = vec![
        sample_item("1", "Alpha", &[]),
        sample_item("2", "Beta", &["dev"]),
    ];
    let matches = filter_items(&items, &FilterQuery::parse("   \t  "));
    let indices: Vec<usize> = matches.into_iter().map(|m| m.item_index).collect();
    assert_eq!(indices, vec![0, 1]);
}
