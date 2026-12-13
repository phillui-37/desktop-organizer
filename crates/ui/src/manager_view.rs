use std::sync::Arc;

use desktop_organizer_core::catalog::CatalogEntry;
use desktop_organizer_core::groups::{FenceGroup, GroupItem, GroupVisibility, LaunchTarget};
use gpui::{Context, MouseButton, Window, div, prelude::*, px, rgba};

pub type GroupsUpdatedCallback = Arc<dyn Fn(&[FenceGroup]) + Send + Sync>;

/// Manager & Settings window providing first-run onboarding and a universal control surface
/// on tray-less desktops such as stock GNOME Wayland.
pub struct ManagerView {
    groups: Vec<FenceGroup>,
    catalog: Vec<CatalogEntry>,
    active_theme: String,
    gnome_banner: Option<String>,
    on_groups_updated: Option<GroupsUpdatedCallback>,
}

impl ManagerView {
    pub fn new(
        groups: Vec<FenceGroup>,
        catalog: Vec<CatalogEntry>,
        active_theme: String,
        gnome_banner: Option<String>,
        on_groups_updated: Option<GroupsUpdatedCallback>,
    ) -> Self {
        Self {
            groups,
            catalog,
            active_theme,
            gnome_banner,
            on_groups_updated,
        }
    }

    pub fn gnome_banner(&self) -> Option<&str> {
        self.gnome_banner.as_deref()
    }

    pub fn create_group(&mut self, visibility: GroupVisibility, cx: &mut Context<Self>) {
        let idx = self.groups.len() + 1;
        let (prefix, title) = match visibility {
            GroupVisibility::Normal => ("group", format!("Group {idx}")),
            GroupVisibility::Hidden => ("hidden", format!("Hidden {idx}")),
        };
        self.groups.push(FenceGroup {
            id: format!("{prefix}-{idx}"),
            title,
            visibility,
            hotkey: None,
            dismiss_on_launch: None,
            theme_override: None,
            items: Vec::new(),
        });
        self.persist_groups();
        cx.notify();
    }

    pub fn toggle_group_visibility(&mut self, group_id: &str, cx: &mut Context<Self>) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            group.visibility = match group.visibility {
                GroupVisibility::Normal => GroupVisibility::Hidden,
                GroupVisibility::Hidden => GroupVisibility::Normal,
            };
            self.persist_groups();
            cx.notify();
        }
    }

    pub fn quick_add_catalog_entry(
        &mut self,
        group_id: &str,
        entry: &CatalogEntry,
        cx: &mut Context<Self>,
    ) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            group.items.push(GroupItem {
                id: format!("app-{}", group.items.len() + 1),
                name: entry.name.clone(),
                tags: vec![],
                target: LaunchTarget::App {
                    app_id: entry.app_id.clone(),
                },
                icon: entry.icon.clone(),
            });
            self.persist_groups();
            cx.notify();
        }
    }

    fn persist_groups(&self) {
        if let Some(ref cb) = self.on_groups_updated {
            cb(&self.groups);
        }
    }
}

impl Render for ManagerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(18.0))
            .bg(rgba(0x141820f2))
            .text_color(rgba(0xf3f5f8ff))
            .child(format!(
                "Desktop Organizer Manager — Theme: {} — {} groups — {} discovered apps",
                self.active_theme,
                self.groups.len(),
                self.catalog.len()
            ));

        if let Some(ref banner) = self.gnome_banner {
            root = root.child(
                div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(0x3a2e14ff))
                    .text_color(rgba(0xffdf8eff))
                    .child(banner.clone()),
            );
        }

        let actions = div()
            .flex()
            .gap(px(10.0))
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2563ebff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.create_group(GroupVisibility::Normal, cx);
                        }),
                    )
                    .child("+ New Desktop Fence"),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x374151ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.create_group(GroupVisibility::Hidden, cx);
                        }),
                    )
                    .child("+ New Hidden Group"),
            );
        root = root.child(actions);

        for group in &self.groups {
            let vis = match group.visibility {
                GroupVisibility::Normal => "normal",
                GroupVisibility::Hidden => "hidden",
            };
            let gid = group.id.clone();
            root = root.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(0x1d2430ff))
                    .child(format!(
                        "{} [{}] ({} items)",
                        group.title,
                        vis,
                        group.items.len()
                    ))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgba(0x2d3748ff))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.toggle_group_visibility(&gid, cx);
                                }),
                            )
                            .child("Toggle Visibility"),
                    ),
            );
        }

        root
    }
}
