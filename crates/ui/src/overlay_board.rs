use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use desktop_organizer_core::groups::FenceGroup;
use desktop_organizer_core::state::{OverlayBoardPlan, OverlayKind};
use desktop_organizer_theme::resolve::ResolvedTheme;
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, MouseButton, Window, div, prelude::*, px, rgba,
};

use crate::fence_view::{FenceView, GroupChangedCallback, LaunchCallback};

pub type DismissCallback = Arc<dyn Fn() + Send + Sync>;

/// Unified translucent overlay board shown on the currently active monitor for Peek
/// and Hidden-group hotkeys. Never renders groups outside the supplied `OverlayBoardPlan`.
pub struct OverlayBoardView {
    plan: OverlayBoardPlan,
    fences: Vec<Entity<FenceView>>,
    rendered_ids: Vec<String>,
    focus_handle: FocusHandle,
    on_dismiss: Option<DismissCallback>,
}

impl OverlayBoardView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        plan: OverlayBoardPlan,
        all_groups: &[FenceGroup],
        default_theme: ResolvedTheme,
        per_group_themes: &BTreeMap<String, ResolvedTheme>,
        per_group_icons: &BTreeMap<String, HashMap<String, PathBuf>>,
        known_app_ids: HashSet<String>,
        on_launch: Option<LaunchCallback>,
        on_group_changed: Option<GroupChangedCallback>,
        on_dismiss: Option<DismissCallback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (allowed_ids, focused_id): (Vec<String>, Option<String>) = match &plan.kind {
            OverlayKind::Peek {
                group_ids,
                focused_group_id,
            } => (group_ids.clone(), focused_group_id.clone()),
            OverlayKind::HiddenAll { group_ids } => (group_ids.clone(), None),
            OverlayKind::HiddenGroup { group_id } => (vec![group_id.clone()], Some(group_id.clone())),
        };

        let mut fences = Vec::new();
        let mut rendered_ids = Vec::new();
        for id in &allowed_ids {
            if let Some(group) = all_groups.iter().find(|g| &g.id == id) {
                let theme = per_group_themes
                    .get(&group.id)
                    .cloned()
                    .unwrap_or_else(|| default_theme.clone());
                let is_focused = focused_id.as_deref() == Some(group.id.as_str());
                let group_icons = per_group_icons
                    .get(&group.id)
                    .cloned()
                    .unwrap_or_default();
                let entity = cx.new(|cx| {
                    FenceView::new(
                        group.clone(),
                        theme,
                        known_app_ids.clone(),
                        on_launch.clone(),
                        on_group_changed.clone(),
                        cx,
                    )
                    .with_highlighted(is_focused)
                    .with_icon_paths(group_icons)
                });
                fences.push(entity);
                rendered_ids.push(group.id.clone());
            }
        }

        Self {
            plan,
            fences,
            rendered_ids,
            focus_handle: cx.focus_handle(),
            on_dismiss,
        }
    }

    pub fn plan(&self) -> &OverlayBoardPlan {
        &self.plan
    }

    pub fn rendered_group_ids(&self) -> Vec<String> {
        self.rendered_ids.clone()
    }

    pub fn fences(&self) -> &[Entity<FenceView>] {
        &self.fences
    }

    pub fn trigger_escape(&mut self, cx: &mut Context<Self>) {
        // First give any child fence with an active filter or tag edit a chance to clear locally.
        for fence in &self.fences {
            let consumed = fence.update(cx, |f, cx| f.handle_escape_local(cx));
            if consumed {
                return;
            }
        }
        if let Some(ref cb) = self.on_dismiss {
            cb();
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key.as_str() == "escape" {
            self.trigger_escape(cx);
        }
    }
}

impl Render for OverlayBoardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match &self.plan.kind {
            OverlayKind::Peek { .. } => "Peek — Active Desktop Groups (Esc to close)",
            OverlayKind::HiddenGroup { .. } => "Hidden Group (Esc to close)",
            OverlayKind::HiddenAll { .. } => "Hidden Groups (Esc to close)",
        };

        let mut board = div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .p(px(20.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                // Keep clicks inside the board container from dismissing the backdrop.
                cx.stop_propagation();
            });

        for fence in &self.fences {
            board = board.child(div().w(px(340.0)).h(px(280.0)).child(fence.clone()));
        }

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.trigger_escape(cx);
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(rgba(0x0a0d12aa))
            .child(
                div()
                    .p(px(12.0))
                    .text_color(rgba(0xf3f5f8ff))
                    .child(title),
            )
            .child(board)
    }
}
