use std::collections::HashSet;
use std::sync::Arc;

use desktop_organizer_core::groups::FenceGroup;
use desktop_organizer_core::state::{OverlayBoardPlan, OverlayKind};
use desktop_organizer_theme::resolve::ResolvedTheme;
use gpui::{Context, Entity, FocusHandle, KeyDownEvent, Window, div, prelude::*, px, rgba};

use crate::fence_view::{FenceView, LaunchCallback};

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
    pub fn new(
        plan: OverlayBoardPlan,
        all_groups: &[FenceGroup],
        theme: ResolvedTheme,
        known_app_ids: HashSet<String>,
        on_launch: Option<LaunchCallback>,
        on_dismiss: Option<DismissCallback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let allowed_ids: Vec<String> = match &plan.kind {
            OverlayKind::Peek { group_ids, .. } | OverlayKind::HiddenAll { group_ids } => {
                group_ids.clone()
            }
            OverlayKind::HiddenGroup { group_id } => vec![group_id.clone()],
        };

        let mut fences = Vec::new();
        let mut rendered_ids = Vec::new();
        for id in &allowed_ids {
            if let Some(group) = all_groups.iter().find(|g| &g.id == id) {
                let entity = cx.new(|cx| {
                    FenceView::new(
                        group.clone(),
                        theme.clone(),
                        known_app_ids.clone(),
                        on_launch.clone(),
                        None,
                        cx,
                    )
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

    pub fn trigger_escape(&mut self, _cx: &mut Context<Self>) {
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
            OverlayKind::Peek { .. } => "Peek — Active Desktop Groups",
            OverlayKind::HiddenGroup { .. } => "Hidden Group",
            OverlayKind::HiddenAll { .. } => "Hidden Groups",
        };

        let mut board = div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .p(px(20.0));

        for fence in &self.fences {
            board = board.child(
                div()
                    .w(px(340.0))
                    .h(px(280.0))
                    .child(fence.clone()),
            );
        }

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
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
