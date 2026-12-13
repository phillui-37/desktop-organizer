use crate::groups::GroupItem;
use crate::tags::normalize_tag;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterQuery {
    pub required_tags: Vec<String>,
    pub text_tokens: Vec<String>,
}

impl FilterQuery {
    pub fn parse(raw: &str) -> Self {
        let mut required_tags = Vec::new();
        let mut text_tokens = Vec::new();

        for token in raw.split_whitespace() {
            if token.starts_with('#') {
                if let Some(tag) = normalize_tag(token) {
                    if !required_tags.contains(&tag) {
                        required_tags.push(tag);
                    }
                }
            } else {
                let lowered = token.to_lowercase();
                if !lowered.is_empty() {
                    text_tokens.push(lowered);
                }
            }
        }

        Self {
            required_tags,
            text_tokens,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.required_tags.is_empty() && self.text_tokens.is_empty()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FilterMatch {
    pub item_index: usize,
    pub score: i32,
}

fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i32> {
    let mut hay_chars = haystack.chars().enumerate();
    let mut score = 0i32;
    let mut last_idx: Option<usize> = None;

    for nc in needle.chars() {
        let mut found = None;
        for (idx, hc) in hay_chars.by_ref() {
            if hc == nc {
                found = Some(idx);
                break;
            }
        }
        let idx = found?;
        if let Some(prev) = last_idx {
            if idx == prev + 1 {
                score += 4;
            } else {
                score += 1;
            }
        } else {
            score += if idx == 0 { 6 } else { 2 };
        }
        last_idx = Some(idx);
    }

    Some(score)
}

fn score_token(name_lower: &str, normalized_tags: &[String], token: &str) -> Option<i32> {
    if name_lower == token {
        return Some(100);
    }
    if name_lower.starts_with(token) {
        return Some(80);
    }
    if name_lower.contains(token) {
        return Some(60);
    }
    if normalized_tags.iter().any(|t| t == token) {
        return Some(55);
    }
    if normalized_tags.iter().any(|t| t.contains(token)) {
        return Some(40);
    }
    if let Some(fuzzy) = fuzzy_subsequence_score(name_lower, token) {
        return Some(20 + fuzzy);
    }
    None
}

/// Filter and rank items inside a group by required `#tag` tokens (AND) and free-text tokens.
pub fn filter_items(items: &[GroupItem], query: &FilterQuery) -> Vec<FilterMatch> {
    if query.is_empty() {
        return (0..items.len())
            .map(|item_index| FilterMatch {
                item_index,
                score: 0,
            })
            .collect();
    }

    let mut results = Vec::new();
    for (item_index, item) in items.iter().enumerate() {
        let normalized_tags: Vec<String> = item
            .tags
            .iter()
            .filter_map(|t| normalize_tag(t))
            .collect();

        if !query
            .required_tags
            .iter()
            .all(|req| normalized_tags.iter().any(|t| t == req))
        {
            continue;
        }

        let name_lower = item.name.to_lowercase();
        let mut total_score = (query.required_tags.len() as i32) * 30;
        let mut all_matched = true;

        for token in &query.text_tokens {
            if let Some(s) = score_token(&name_lower, &normalized_tags, token) {
                total_score += s;
            } else {
                all_matched = false;
                break;
            }
        }

        if all_matched {
            results.push(FilterMatch {
                item_index,
                score: total_score,
            });
        }
    }

    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.item_index.cmp(&b.item_index))
    });
    results
}
