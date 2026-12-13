use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use desktop_organizer_core::catalog::item_from_dropped_path;
use desktop_organizer_core::filter::{FilterMatch, FilterQuery, filter_items};
use desktop_organizer_core::groups::{
    FenceGroup, GroupVisibility, TargetHealth, evaluate_target_health,
};
use desktop_organizer_core::icons::item_monogram;
use desktop_organizer_core::inbox::DESKTOP_INBOX_GROUP_ID;
use desktop_organizer_core::state::{
    FENCE_GRID_SNAP, MAX_FENCE_DIM, MIN_FENCE_HEIGHT, MIN_FENCE_WIDTH, snap_to_grid,
};
use desktop_organizer_core::tags::{add_tag, collect_group_tags, remove_tag};
use desktop_organizer_theme::resolve::ResolvedTheme;
use gpui::{
    Context, ExternalPaths, FocusHandle, Image, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, ObjectFit, Window, div, img, prelude::*, px, rgba,
};

pub type LaunchCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type GroupChangedCallback = Arc<dyn Fn(&FenceGroup) + Send + Sync>;
pub type RollUpCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type GeometryChangedCallback = Arc<dyn Fn(&str, i32, i32, u32, u32) + Send + Sync>;

#[derive(Copy, Clone, Debug)]
enum DragMode {
    Move { start_x: f32, start_y: f32 },
    Resize { start_x: f32, start_y: f32 },
}

/// Transparent GPUI Fence container with inline name + `#tag` filter, tag chips,
/// inline tag editor, drag-and-drop import, drag-move/resize, Roll-up collapse,
/// and missing-target health indicators.
pub struct FenceView {
    group: FenceGroup,
    theme: ResolvedTheme,
    known_app_ids: HashSet<String>,
    icon_paths: HashMap<String, PathBuf>,
    backdrop_image: Option<Arc<Image>>,
    filter_text: String,
    selected_match_idx: usize,
    editing_tags_for_item: Option<String>,
    tag_draft: String,
    highlighted: bool,
    rolled_up: bool,
    geometry: (i32, i32, u32, u32),
    drag_mode: Option<DragMode>,
    focus_handle: FocusHandle,
    on_launch: Option<LaunchCallback>,
    on_group_changed: Option<GroupChangedCallback>,
    on_toggle_rollup: Option<RollUpCallback>,
    on_geometry_changed: Option<GeometryChangedCallback>,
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
            icon_paths: HashMap::new(),
            backdrop_image: None,
            filter_text: String::new(),
            selected_match_idx: 0,
            editing_tags_for_item: None,
            tag_draft: String::new(),
            highlighted: false,
            rolled_up: false,
            geometry: (48, 48, 340, 280),
            drag_mode: None,
            focus_handle: cx.focus_handle(),
            on_launch,
            on_group_changed,
            on_toggle_rollup: None,
            on_geometry_changed: None,
        }
    }

    pub fn with_highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    pub fn with_rolled_up(mut self, rolled_up: bool) -> Self {
        self.rolled_up = rolled_up;
        self
    }

    pub fn with_rollup_callback(mut self, cb: Option<RollUpCallback>) -> Self {
        self.on_toggle_rollup = cb;
        self
    }

    pub fn with_geometry(mut self, x: i32, y: i32, width: u32, height: u32) -> Self {
        self.geometry = (x, y, width, height);
        self
    }

    pub fn with_geometry_callback(mut self, cb: Option<GeometryChangedCallback>) -> Self {
        self.on_geometry_changed = cb;
        self
    }

    pub fn with_icon_paths(mut self, icon_paths: HashMap<String, PathBuf>) -> Self {
        self.icon_paths = icon_paths;
        self
    }

    pub fn with_backdrop_image(mut self, backdrop: Option<Arc<Image>>) -> Self {
        self.backdrop_image = backdrop;
        self
    }

    pub fn has_backdrop_image(&self) -> bool {
        self.backdrop_image.is_some()
    }

    pub fn geometry(&self) -> (i32, i32, u32, u32) {
        self.geometry
    }

    /// Apply a drag-move delta `(dx, dy)` (snapped to grid) and emit `on_geometry_changed` if changed.
    pub fn apply_drag_delta(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        if dx == 0 && dy == 0 {
            return;
        }
        let (x, y, w, h) = self.geometry;
        let nx = snap_to_grid(x + dx, FENCE_GRID_SNAP);
        let ny = snap_to_grid(y + dy, FENCE_GRID_SNAP);
        if (nx, ny) == (x, y) {
            return;
        }
        self.geometry = (nx, ny, w, h);
        if let Some(ref cb) = self.on_geometry_changed {
            cb(&self.group.id, nx, ny, w, h);
        }
        cx.notify();
    }

    /// Apply a resize delta `(dw, dh)` (grid-snapped & clamped) and emit `on_geometry_changed` if changed.
    pub fn apply_resize_delta(&mut self, dw: i32, dh: i32, cx: &mut Context<Self>) {
        if dw == 0 && dh == 0 {
            return;
        }
        let (x, y, w, h) = self.geometry;
        let nw = snap_to_grid(
            (w as i32 + dw).clamp(MIN_FENCE_WIDTH as i32, MAX_FENCE_DIM as i32),
            FENCE_GRID_SNAP,
        )
        .clamp(MIN_FENCE_WIDTH as i32, MAX_FENCE_DIM as i32) as u32;
        let nh = snap_to_grid(
            (h as i32 + dh).clamp(MIN_FENCE_HEIGHT as i32, MAX_FENCE_DIM as i32),
            FENCE_GRID_SNAP,
        )
        .clamp(MIN_FENCE_HEIGHT as i32, MAX_FENCE_DIM as i32) as u32;
        if (nw, nh) == (w, h) {
            return;
        }
        self.geometry = (x, y, nw, nh);
        if let Some(ref cb) = self.on_geometry_changed {
            cb(&self.group.id, x, y, nw, nh);
        }
        cx.notify();
    }

    fn finish_drag(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(mode) = self.drag_mode.take() else {
            return;
        };
        let end_x = f32::from(ev.position.x);
        let end_y = f32::from(ev.position.y);
        match mode {
            DragMode::Move { start_x, start_y } => {
                let dx = (end_x - start_x).round() as i32;
                let dy = (end_y - start_y).round() as i32;
                if dx.abs() >= 4 || dy.abs() >= 4 {
                    self.apply_drag_delta(dx, dy, cx);
                }
            }
            DragMode::Resize { start_x, start_y } => {
                let dw = (end_x - start_x).round() as i32;
                let dh = (end_y - start_y).round() as i32;
                if dw.abs() >= 4 || dh.abs() >= 4 {
                    self.apply_resize_delta(dw, dh, cx);
                }
            }
        }
    }

    pub fn is_rolled_up(&self) -> bool {
        self.rolled_up
    }

    pub fn toggle_rollup(&mut self, cx: &mut Context<Self>) {
        self.rolled_up = !self.rolled_up;
        if let Some(ref cb) = self.on_toggle_rollup {
            cb(&self.group.id);
        }
        cx.notify();
    }

    pub fn group_id(&self) -> &str {
        &self.group.id
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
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

    fn unique_item_id(&self, base: &str) -> String {
        if !self.group.items.iter().any(|i| i.id == base) {
            return base.to_string();
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("{base}-{n}");
            if !self.group.items.iter().any(|i| i.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    /// Add dropped filesystem paths as virtual entries, disambiguating slug collisions
    /// while avoiding exact duplicate targets.
    pub fn handle_dropped_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) -> usize {
        // Desktop Inbox is a read-only runtime projection of ~/Desktop; never add phantom entries.
        if self.group.id == DESKTOP_INBOX_GROUP_ID {
            return 0;
        }
        let mut added = 0;
        for path in paths {
            let mut item = item_from_dropped_path(path);
            if self.group.items.iter().any(|existing| existing.target == item.target) {
                continue;
            }
            item.id = self.unique_item_id(&item.id);
            self.group.items.push(item);
            added += 1;
        }
        if added > 0 {
            if let Some(ref cb) = self.on_group_changed {
                cb(&self.group);
            }
            cx.notify();
        }
        added
    }

    /// Handle Escape locally (closing tag editor or clearing non-empty filter).
    /// Returns `true` if Escape was consumed (caller must not dismiss parent overlay).
    pub fn handle_escape_local(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editing_tags_for_item.is_some() {
            self.editing_tags_for_item = None;
            self.tag_draft.clear();
            cx.notify();
            return true;
        }
        if !self.filter_text.is_empty() {
            self.filter_text.clear();
            self.selected_match_idx = 0;
            cx.notify();
            return true;
        }
        false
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
                cx.stop_propagation();
            }
            "escape" => {
                if self.handle_escape_local(cx) {
                    cx.stop_propagation();
                }
            }
            "backspace" => {
                if self.editing_tags_for_item.is_some() {
                    self.tag_draft.pop();
                } else {
                    self.filter_text.pop();
                    self.selected_match_idx = 0;
                }
                cx.stop_propagation();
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
                        cx.stop_propagation();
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

        let title_text = if self.rolled_up {
            format!("{} ({})", self.group.title, self.group.items.len())
        } else {
            self.group.title.clone()
        };

        let mut header_right = div().flex().items_center().gap(px(8.0));
        if !visibility_label.is_empty() {
            header_right = header_right.child(
                div()
                    .text_color(rgba(theme.accent.to_u32_rgba()))
                    .child(visibility_label),
            );
        }
        if self.group.visibility == GroupVisibility::Normal && self.on_toggle_rollup.is_some() {
            let chevron = if self.rolled_up { "▸" } else { "▾" };
            header_right = header_right.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(rgba(theme.tag_chip_bg.to_u32_rgba()))
                    .text_color(rgba(theme.text_primary.to_u32_rgba()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_rollup(cx);
                        }),
                    )
                    .child(chevron),
            );
        }

        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.0))
            .py(px(8.0))
            .bg(rgba(theme.header_bg.to_u32_rgba()))
            .child(
                div()
                    .text_color(rgba(theme.text_primary.to_u32_rgba()))
                    .child(title_text),
            )
            .child(header_right);

        if self.on_geometry_changed.is_some() {
            header = header.on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus_handle, cx);
                    this.drag_mode = Some(DragMode::Move {
                        start_x: f32::from(ev.position.x),
                        start_y: f32::from(ev.position.y),
                    });
                }),
            );
        }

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
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus_handle, cx);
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
            let item_id_left = item.id.clone();
            let item_id_right = item.id.clone();
            let label = match health {
                TargetHealth::Available => item.name.clone(),
                TargetHealth::Missing => format!("{} (missing)", item.name),
            };
            let text_col = match health {
                TargetHealth::Available => rgba(theme.text_primary.to_u32_rgba()),
                TargetHealth::Missing => rgba(theme.text_muted.to_u32_rgba()),
            };

            let icon_sz = theme.icon_size.clamp(24.0, 48.0);
            let (badge, initial) = item_monogram(&item.name, &item.target);
            let tag_bg_u32 = theme.tag_chip_bg.to_u32_rgba();
            let accent_u32 = theme.accent.to_u32_rgba();
            let muted_u32 = theme.text_muted.to_u32_rgba();
            let build_monogram = move || {
                div()
                    .w(px(icon_sz))
                    .h(px(icon_sz))
                    .rounded(px(8.0))
                    .bg(rgba(tag_bg_u32))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(div().text_color(rgba(accent_u32)).child(initial.clone()))
                    .child(div().text_xs().text_color(rgba(muted_u32)).child(badge))
            };
            let icon_el = if let Some(path) = self.icon_paths.get(&item.id) {
                div()
                    .w(px(icon_sz))
                    .h(px(icon_sz))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .child(
                        img(path.clone())
                            .w(px(icon_sz))
                            .h(px(icon_sz))
                            .object_fit(ObjectFit::Contain)
                            .with_fallback(move || build_monogram().into_any_element()),
                    )
            } else {
                build_monogram()
            };

            let mut text_col_box = div().flex().flex_col().child(label);
            if !item.tags.is_empty() {
                let tag_summary = item
                    .tags
                    .iter()
                    .map(|t| format!("#{t}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                text_col_box = text_col_box.child(
                    div()
                        .text_xs()
                        .text_color(rgba(theme.text_muted.to_u32_rgba()))
                        .child(tag_summary),
                );
            }

            let card = div()
                .flex()
                .items_center()
                .gap(px(8.0))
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
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus_handle, cx);
                        if let Some(ref cb) = this.on_launch {
                            cb(&item_id_left);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus_handle, cx);
                        this.open_tag_editor(&item_id_right, cx);
                    }),
                )
                .child(icon_el)
                .child(text_col_box);

            grid = grid.child(card);
        }

        let border_col = if self.highlighted {
            rgba(theme.accent.to_u32_rgba())
        } else {
            rgba(theme.border_color.to_u32_rgba())
        };

        let mut root = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _window, cx| {
                    this.finish_drag(ev, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _window, cx| {
                    this.finish_drag(ev, cx);
                }),
            )
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _window, cx| {
                this.handle_dropped_paths(dropped.paths(), cx);
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(theme.corner_radius))
            .border(px(if self.highlighted {
                (theme.border_width + 1.0).max(2.0)
            } else {
                theme.border_width
            }))
            .border_color(border_col)
            .bg(rgba(theme.surface_bg.to_u32_rgba()));

        if let Some(ref backdrop) = self.backdrop_image {
            root = root.child(
                img(backdrop.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }

        root = root.child(header);

        if self.rolled_up {
            return root;
        }

        root = root.child(filter_bar).child(tag_row);

        if let Some(ref editing_id) = self.editing_tags_for_item {
            root = root.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .bg(rgba(theme.header_bg.to_u32_rgba()))
                    .text_color(rgba(theme.accent.to_u32_rgba()))
                    .child(format!(
                        "Add tag for '{editing_id}' (Enter to save, Esc to cancel): #{}",
                        self.tag_draft
                    )),
            );
        }

        root = root.child(grid);

        if self.on_geometry_changed.is_some() {
            root = root.child(
                div()
                    .absolute()
                    .right(px(4.0))
                    .bottom(px(2.0))
                    .px(px(4.0))
                    .text_color(rgba(theme.text_muted.to_u32_rgba()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus_handle, cx);
                            this.drag_mode = Some(DragMode::Resize {
                                start_x: f32::from(ev.position.x),
                                start_y: f32::from(ev.position.y),
                            });
                        }),
                    )
                    .child("⌟"),
            );
        }

        root
    }
}
