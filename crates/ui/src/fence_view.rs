use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use desktop_organizer_core::catalog::item_from_dropped_path;
use desktop_organizer_core::filter::{FilterMatch, FilterQuery, filter_items};
use desktop_organizer_core::groups::{
    FenceGroup, GroupVisibility, TargetHealth, evaluate_target_health,
};
use desktop_organizer_core::tags::{add_tag, collect_group_tags, remove_tag};
use desktop_organizer_theme::resolve::ResolvedTheme;
use gpui::{
    Context, FocusHandle, KeyDownEvent, Window, div, prelude::*, px, rgba,
};

pub type LaunchCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type GroupChangedCallback = Arc<dyn Fn(&FenceGroup) + Send + Sync>;

/// Transparent GPUI Fence container with inline name + `#tag` filter, tag chips,
/// tag editor popover, drag-and-drop import, and missing-target health indicators.
pub struct FenceView {
    group: FenceGroup,
    theme: ResolvedTheme,
    known_app_ids: HashSet<String>,
    filter_text: String,
    selected_match_idx: usize,
    editing_tags_for_item: Option<String>,
    tag_draft: String,
    focus_handle: FocusHandle,
    on_launch: Option<LaunchCallback>,
    on_group_changed: Option<GroupChangedCallback>,
}

impl FenceView {
    pub fn new(
        group: FenceGroup,
        theme: ResolvedTheme,
        known_app_ids: HashSet<String>,
        on_launch: Option<LaunchCallback>,
        on_group_changed: Option<GroupChangedCallback>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            group,
            theme,
            known_app_ids,
            filter_text: String::new(),
            selected_match_idx: 0,
            editing_tags_for_item: None,
            tag_draft: String::new(),
            focus_handle: cx.focus_handle(),
            on_launch,
            on_group_changed,
        }
    }

    pub fn group_id(&self) -> &str {
        &self.group.id
    }

    pub fn filter_text(&self) -> &str {
        &self.filter_text
    }

    pub fn set_filter_query(&mut self, query: impl Into<String>, cx: &mut Context<Self>) {
        self.filter_text = query.into();
        self.selected_match_idx = 0;
        cx.notify();
    }

    pub fn toggle_tag_chip(&mut self, tag: &str, cx: &mut Context<Self>) {
        let token = format!("#{tag}");
        let mut parts: Vec<String> = self
            .filter_text
            .split_whitespace()
            .map(ToString::to_string)
            .collect();
        if let Some(pos) = parts.iter().position(|p| p.eq_ignore_ascii_case(&token)) {
            parts.remove(pos);
        } else {
            parts.push(token);
        }
        self.filter_text = parts.join(" ");
        self.selected_match_idx = 0;
        cx.notify();
    }

    pub fn filtered_matches(&self) -> Vec<FilterMatch> {
        let query = FilterQuery::parse(&self.filter_text);
        filter_items(&self.group.items, &query)
    }

    pub fn visible_item_ids(&self) -> Vec<String> {
        self.filtered_matches()
            .into_iter()
            .map(|m| self.group.items[m.item_index].id.clone())
            .collect()
    }

    pub fn launch_selected(&self) -> bool {
        let matches = self.filtered_matches();
        let Some(selected) = matches.get(self.selected_match_idx).or_else(|| matches.first())
        else {
            return false;
        };
        let item = &self.group.items[selected.item_index];
        if let Some(ref cb) = self.on_launch {
            cb(&item.id);
        }
        true
    }

    pub fn open_tag_editor(&mut self, item_id: &str, cx: &mut Context<Self>) {
        self.editing_tags_for_item = Some(item_id.to_string());
        self.tag_draft.clear();
        cx.notify();
    }

    pub fn submit_tag_edit(&mut self, raw_tag: &str, cx: &mut Context<Self>) -> bool {
        let Some(ref target_id) = self.editing_tags_for_item else {
            return false;
        };
        let Some(item) = self.group.items.iter_mut().find(|i| &i.id == target_id) else {
            return false;
        };
        if !add_tag(item, raw_tag) {
            return false;
        }
        self.tag_draft.clear();
        if let Some(ref cb) = self.on_group_changed {
            cb(&self.group);
        }
        cx.notify();
        true
    }

    pub fn remove_item_tag(&mut self, item_id: &str, raw_tag: &str, cx: &mut Context<Self>) -> bool {
        let Some(item) = self.group.items.iter_mut().find(|i| i.id == item_id) else {
            return false;
        };
        if !remove_tag(item, raw_tag) {
            return false;
        }
        if let Some(ref cb) = self.on_group_changed {
            cb(&self.group);
        }
        cx.notify();
        true
    }

    pub fn handle_dropped_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) -> usize {
        let mut added = 0;
        for path in paths {
            let item = item_from_dropped_path(path);
            if !self.group.items.iter().any(|existing| existing.id == item.id) {
                self.group.items.push(item);
                added += 1;
            }
        }
        if added > 0 {
            if let Some(ref cb) = self.on_group_changed {
                cb(&self.group);
            }
            cx.notify();
        }
        added
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "enter" => {
                if self.editing_tags_for_item.is_some() {
                    let draft = self.tag_draft.clone();
                    self.submit_tag_edit(&draft, cx);
                } else {
                    self.launch_selected();
                }
            }
            "escape" => {
                if self.editing_tags_for_item.is_some() {
                    self.editing_tags_for_item = None;
                    self.tag_draft.clear();
                    cx.notify();
                } else if !self.filter_text.is_empty() {
                    self.filter_text.clear();
                    self.selected_match_idx = 0;
                    cx.notify();
                }
            }
            "backspace" => {
                if self.editing_tags_for_item.is_some() {
                    self.tag_draft.pop();
                } else {
                    self.filter_text.pop();
                    self.selected_match_idx = 0;
                }
                cx.notify();
            }
            _ => {
                if let Some(ref ch) = event.keystroke.key_char {
                    if !ch.chars().any(char::is_control) {
                        if self.editing_tags_for_item.is_some() {
                            self.tag_draft.push_str(ch);
                        } else {
                            self.filter_text.push_str(ch);
                            self.selected_match_idx = 0;
                        }
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for FenceView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let matches = self.filtered_matches();
        let tags = collect_group_tags(&self.group.items);
        let visibility_label = match self.group.visibility {
            GroupVisibility::Normal => "",
            GroupVisibility::Hidden => "HIDDEN",
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.0))
            .py(px(8.0))
            .bg(rgba(theme.header_bg.to_u32_rgba()))
            .child(
                div()
                    .text_color(rgba(theme.text_primary.to_u32_rgba()))
                    .child(self.group.title.clone()),
            )
            .child(
                div()
                    .text_color(rgba(theme.accent.to_u32_rgba()))
                    .child(visibility_label),
            );

        let filter_placeholder = if self.filter_text.is_empty() {
            "Filter by name or #tag...".to_string()
        } else {
            self.filter_text.clone()
        };

        let filter_bar = div()
            .px(px(10.0))
            .py(px(6.0))
            .text_color(if self.filter_text.is_empty() {
                rgba(theme.text_muted.to_u32_rgba())
            } else {
                rgba(theme.text_primary.to_u32_rgba())
            })
            .child(filter_placeholder);

        let mut tag_row = div().flex().flex_wrap().gap(px(6.0)).px(px(10.0));
        for tag in tags {
            let tag_for_click = tag.clone();
            tag_row = tag_row.child(
                div()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .bg(rgba(theme.tag_chip_bg.to_u32_rgba()))
                    .text_color(rgba(theme.text_primary.to_u32_rgba()))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_tag_chip(&tag_for_click, cx);
                        }),
                    )
                    .child(format!("#{tag}")),
            );
        }

        let mut grid = div()
            .flex()
            .flex_wrap()
            .gap(px(theme.grid_gap))
            .p(px(10.0));

        for (match_pos, m) in matches.iter().enumerate() {
            let item = &self.group.items[m.item_index];
            let health = evaluate_target_health(&item.target, &self.known_app_ids);
            let is_selected = match_pos == self.selected_match_idx;
            let item_id = item.id.clone();
            let label = match health {
                TargetHealth::Available => item.name.clone(),
                TargetHealth::Missing => format!("{} (missing)", item.name),
            };
            let text_col = match health {
                TargetHealth::Available => rgba(theme.text_primary.to_u32_rgba()),
                TargetHealth::Missing => rgba(theme.text_muted.to_u32_rgba()),
            };

            let mut card = div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(if is_selected {
                    rgba(theme.accent.to_u32_rgba())
                } else {
                    rgba(theme.border_color.to_u32_rgba())
                })
                .text_color(text_col)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, _, _| {
                        if let Some(ref cb) = this.on_launch {
                            cb(&item_id);
                        }
                    }),
                )
                .child(label);

            if !item.tags.is_empty() {
                let tag_summary = item
                    .tags
                    .iter()
                    .map(|t| format!("#{t}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                card = card.child(
                    div()
                        .text_color(rgba(theme.text_muted.to_u32_rgba()))
                        .child(tag_summary),
                );
            }

            grid = grid.child(card);
        }

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .size_full()
            .flex()
            .flex_col()
            .rounded(px(theme.corner_radius))
            .border(px(theme.border_width))
            .border_color(rgba(theme.border_color.to_u32_rgba()))
            .bg(rgba(theme.surface_bg.to_u32_rgba()))
            .child(header)
            .child(filter_bar)
            .child(tag_row)
            .child(grid)
    }
}
