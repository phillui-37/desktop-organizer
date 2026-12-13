use desktop_organizer_core::catalog::CatalogEntry;
use desktop_organizer_core::groups::{FenceGroup, GroupVisibility};
use gpui::{Context, Window, div, prelude::*, px, rgba};

/// Manager & Settings window providing first-run onboarding and a universal control surface
/// on tray-less desktops such as stock GNOME Wayland.
pub struct ManagerView {
    groups: Vec<FenceGroup>,
    catalog: Vec<CatalogEntry>,
    active_theme: String,
    gnome_banner: Option<String>,
}

impl ManagerView {
    pub fn new(
        groups: Vec<FenceGroup>,
        catalog: Vec<CatalogEntry>,
        active_theme: String,
        gnome_banner: Option<String>,
    ) -> Self {
        Self {
            groups,
            catalog,
            active_theme,
            gnome_banner,
        }
    }

    pub fn gnome_banner(&self) -> Option<&str> {
        self.gnome_banner.as_deref()
    }
}

impl Render for ManagerView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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

        for group in &self.groups {
            let vis = match group.visibility {
                GroupVisibility::Normal => "normal",
                GroupVisibility::Hidden => "hidden",
            };
            root = root.child(
                div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(0x1d2430ff))
                    .child(format!(
                        "{} [{}] ({} items)",
                        group.title,
                        vis,
                        group.items.len()
                    )),
            );
        }

        root
    }
}
