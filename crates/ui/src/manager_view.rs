use std::collections::BTreeMap;
use std::sync::Arc;

use desktop_organizer_core::catalog::CatalogEntry;
use desktop_organizer_core::config::{AppConfig, BlurMode, ColorMode};
use desktop_organizer_core::groups::{FenceGroup, GroupItem, GroupVisibility, LaunchTarget};
use desktop_organizer_theme::palette::WallpaperPalette;
use desktop_organizer_theme::schema::RgbaColor;
use gpui::{Context, MouseButton, Window, div, prelude::*, px, rgba};

pub type GroupsUpdatedCallback = Arc<dyn Fn(&[FenceGroup]) + Send + Sync>;
pub type ConfigUpdatedCallback = Arc<dyn Fn(&AppConfig) + Send + Sync>;
pub type PageCommandCallback = Arc<dyn Fn(desktop_organizer_core::ipc::IpcCommand) + Send + Sync>;

fn color_mode_label(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::AutoWallpaper => "Auto Wallpaper",
        ColorMode::SystemAccent => "System Accent",
        ColorMode::Static => "Static Theme",
    }
}

fn blur_mode_label(mode: BlurMode) -> &'static str {
    match mode {
        BlurMode::NativeBlur => "Native Blur",
        BlurMode::WallpaperCropBlur => "Wallpaper Crop Blur",
        BlurMode::SolidAlpha => "Solid Alpha",
    }
}

fn swatch_hex(c: RgbaColor) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// Manager & Settings window providing first-run onboarding, an interactive Theme & Appearance
/// studio (theme pack, color mode, opacity, blur mode, live wallpaper palette swatches,
/// opt-in `~/Desktop` Inbox toggle), and universal control on tray-less desktops.
pub struct ManagerView {
    groups: Vec<FenceGroup>,
    catalog: Vec<CatalogEntry>,
    config: AppConfig,
    available_themes: Vec<String>,
    wallpaper_palette: Option<WallpaperPalette>,
    gnome_banner: Option<String>,
    active_page: u32,
    page_count: u32,
    group_pages: BTreeMap<String, u32>,
    on_groups_updated: Option<GroupsUpdatedCallback>,
    on_config_updated: Option<ConfigUpdatedCallback>,
    on_page_command: Option<PageCommandCallback>,
}

impl ManagerView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        groups: Vec<FenceGroup>,
        catalog: Vec<CatalogEntry>,
        config: AppConfig,
        available_themes: Vec<String>,
        wallpaper_palette: Option<WallpaperPalette>,
        gnome_banner: Option<String>,
        on_groups_updated: Option<GroupsUpdatedCallback>,
        on_config_updated: Option<ConfigUpdatedCallback>,
    ) -> Self {
        let themes = if available_themes.is_empty() {
            vec!["dark".into(), "light".into(), "frosted".into()]
        } else {
            available_themes
        };
        let page_count = config.page_count.max(1);
        Self {
            groups,
            catalog,
            config,
            available_themes: themes,
            wallpaper_palette,
            gnome_banner,
            active_page: 0,
            page_count,
            group_pages: BTreeMap::new(),
            on_groups_updated,
            on_config_updated,
            on_page_command: None,
        }
    }

    pub fn with_page_controls(
        mut self,
        active_page: u32,
        page_count: u32,
        group_pages: BTreeMap<String, u32>,
        cb: Option<PageCommandCallback>,
    ) -> Self {
        self.active_page = active_page;
        self.page_count = page_count.max(1);
        self.group_pages = group_pages;
        self.on_page_command = cb;
        self
    }

    pub fn gnome_banner(&self) -> Option<&str> {
        self.gnome_banner.as_deref()
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Synchronize an open `ManagerView` with the daemon's latest authoritative state
    /// so subsequent edits in Manager never overwrite external TOML or Fence edits.
    pub fn sync_state(
        &mut self,
        groups: Vec<FenceGroup>,
        config: AppConfig,
        available_themes: Vec<String>,
        wallpaper_palette: Option<WallpaperPalette>,
        gnome_banner: Option<String>,
        active_page: u32,
        page_count: u32,
        group_pages: BTreeMap<String, u32>,
        cx: &mut Context<Self>,
    ) {
        let themes = if available_themes.is_empty() {
            vec!["dark".into(), "light".into(), "frosted".into()]
        } else {
            available_themes
        };
        if self.groups != groups
            || self.config != config
            || self.available_themes != themes
            || self.wallpaper_palette != wallpaper_palette
            || self.gnome_banner != gnome_banner
            || self.active_page != active_page
            || self.page_count != page_count.max(1)
            || self.group_pages != group_pages
        {
            self.groups = groups;
            self.config = config;
            self.available_themes = themes;
            self.wallpaper_palette = wallpaper_palette;
            self.gnome_banner = gnome_banner;
            self.active_page = active_page;
            self.page_count = page_count.max(1);
            self.group_pages = group_pages;
            cx.notify();
        }
    }

    pub fn select_theme(&mut self, theme_name: &str, cx: &mut Context<Self>) {
        if self.config.theme != theme_name {
            self.config.theme = theme_name.to_string();
            self.persist_config();
            cx.notify();
        }
    }

    pub fn cycle_color_mode(&mut self, cx: &mut Context<Self>) {
        self.config.color_mode = match self.config.color_mode {
            ColorMode::AutoWallpaper => ColorMode::SystemAccent,
            ColorMode::SystemAccent => ColorMode::Static,
            ColorMode::Static => ColorMode::AutoWallpaper,
        };
        self.persist_config();
        cx.notify();
    }

    pub fn cycle_blur_mode(&mut self, cx: &mut Context<Self>) {
        self.config.blur_mode = match self.config.blur_mode {
            BlurMode::NativeBlur => BlurMode::WallpaperCropBlur,
            BlurMode::WallpaperCropBlur => BlurMode::SolidAlpha,
            BlurMode::SolidAlpha => BlurMode::NativeBlur,
        };
        self.persist_config();
        cx.notify();
    }

    pub fn adjust_opacity(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = ((self.config.default_opacity + delta).clamp(0.25, 1.0) * 100.0).round() / 100.0;
        if (next - self.config.default_opacity).abs() > f32::EPSILON {
            self.config.default_opacity = next;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn toggle_desktop_inbox(&mut self, cx: &mut Context<Self>) {
        self.config.desktop_inbox_enabled = !self.config.desktop_inbox_enabled;
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_double_click_hide(&mut self, cx: &mut Context<Self>) {
        self.config.double_click_desktop_hide = !self.config.double_click_desktop_hide;
        self.persist_config();
        cx.notify();
    }

    pub fn add_desktop_page(&mut self, cx: &mut Context<Self>) {
        let next = (self.config.page_count.max(self.page_count) + 1)
            .min(desktop_organizer_core::state::MAX_DESKTOP_PAGES);
        if next != self.config.page_count {
            self.config.page_count = next;
            self.page_count = next;
            self.persist_config();
            cx.notify();
        }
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
            let target = LaunchTarget::App {
                app_id: entry.app_id.clone(),
            };
            if group.items.iter().any(|existing| existing.target == target) {
                return;
            }
            let mut n = group.items.len() + 1;
            let unique_id = loop {
                let cand = format!("app-{n}");
                if !group.items.iter().any(|existing| existing.id == cand) {
                    break cand;
                }
                n += 1;
            };
            group.items.push(GroupItem {
                id: unique_id,
                name: entry.name.clone(),
                tags: vec![],
                target,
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

    fn persist_config(&self) {
        if let Some(ref cb) = self.on_config_updated {
            cb(&self.config);
        }
    }
}

impl Render for ManagerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity_pct = (self.config.default_opacity * 100.0).round() as u32;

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
                self.config.theme,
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

        // Theme & Appearance Studio card.
        let mut theme_pills = div().flex().flex_wrap().gap(px(8.0)).items_center();
        for name in &self.available_themes {
            let is_active = name == &self.config.theme;
            let name_for_click = name.clone();
            theme_pills = theme_pills.child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(if is_active {
                        rgba(0x2563ebff)
                    } else {
                        rgba(0x2a3342ff)
                    })
                    .text_color(rgba(0xf3f5f8ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.select_theme(&name_for_click, cx);
                        }),
                    )
                    .child(name.clone()),
            );
        }

        let appearance_controls = div()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .items_center()
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2d3748ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.cycle_color_mode(cx);
                        }),
                    )
                    .child(format!("Color: {}", color_mode_label(self.config.color_mode))),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2d3748ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.cycle_blur_mode(cx);
                        }),
                    )
                    .child(format!("Blur: {}", blur_mode_label(self.config.blur_mode))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2d3748ff))
                    .child(
                        div()
                            .px(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x1f2937ff))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.adjust_opacity(-0.05, cx);
                                }),
                            )
                            .child("-"),
                    )
                    .child(format!("Opacity: {opacity_pct}%"))
                    .child(
                        div()
                            .px(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x1f2937ff))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.adjust_opacity(0.05, cx);
                                }),
                            )
                            .child("+"),
                    ),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(if self.config.desktop_inbox_enabled {
                        rgba(0x0f766eff)
                    } else {
                        rgba(0x2d3748ff)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_desktop_inbox(cx);
                        }),
                    )
                    .child(format!(
                        "Desktop Inbox: {}",
                        if self.config.desktop_inbox_enabled {
                            "ON"
                        } else {
                            "OFF"
                        }
                    )),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(if self.config.double_click_desktop_hide {
                        rgba(0x0f766eff)
                    } else {
                        rgba(0x2d3748ff)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_double_click_hide(cx);
                        }),
                    )
                    .child(format!(
                        "Double-Click Hide: {}",
                        if self.config.double_click_desktop_hide {
                            "ON"
                        } else {
                            "OFF"
                        }
                    )),
            );

        let page_controls = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2d3748ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            if let Some(ref cb) = this.on_page_command {
                                cb(desktop_organizer_core::ipc::IpcCommand::PrevPage);
                            }
                        }),
                    )
                    .child("◀ Prev Page"),
            )
            .child(format!("Page {} / {}", self.active_page + 1, self.page_count))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2d3748ff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            if let Some(ref cb) = this.on_page_command {
                                cb(desktop_organizer_core::ipc::IpcCommand::NextPage);
                            }
                        }),
                    )
                    .child("Next Page ▶"),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x2563ebff))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.add_desktop_page(cx);
                        }),
                    )
                    .child("+ Page"),
            );

        let mut studio_card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(rgba(0x1b2230ff))
            .child("Theme & Appearance Studio")
            .child(theme_pills)
            .child(appearance_controls)
            .child(page_controls);

        if let Some(ref palette) = self.wallpaper_palette {
            let swatches = [
                ("Surface", palette.surface),
                ("Header", palette.header),
                ("Accent", palette.accent),
                ("Border", palette.border),
                ("Text", palette.on_surface),
            ];
            let mut row = div().flex().flex_wrap().gap(px(8.0)).items_center();
            for (label, color) in swatches {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(rgba(0x111827ff))
                        .child(
                            div()
                                .w(px(12.0))
                                .h(px(12.0))
                                .rounded(px(3.0))
                                .bg(rgba(color.with_alpha_f32(1.0).to_u32_rgba())),
                        )
                        .child(format!("{label} {}", swatch_hex(color))),
                );
            }
            studio_card = studio_card.child(row);
        }

        root = root.child(studio_card);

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
            let cur_page = self.group_pages.get(&group.id).copied().unwrap_or(0);
            let vis = match group.visibility {
                GroupVisibility::Normal => {
                    if self.page_count > 1 {
                        format!("normal · P{}", cur_page + 1)
                    } else {
                        "normal".to_string()
                    }
                }
                GroupVisibility::Hidden => "hidden".to_string(),
            };
            let gid = group.id.clone();
            let mut row_actions = div().flex().items_center().gap(px(6.0));
            if group.visibility == GroupVisibility::Normal && self.page_count > 1 {
                let next_page = (cur_page + 1) % self.page_count;
                let gid_page = group.id.clone();
                row_actions = row_actions.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(rgba(0x233044ff))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, _| {
                                if let Some(ref cb) = this.on_page_command {
                                    cb(desktop_organizer_core::ipc::IpcCommand::MoveToPage {
                                        id: gid_page.clone(),
                                        page: next_page,
                                    });
                                }
                            }),
                        )
                        .child(format!("→ P{}", next_page + 1)),
                );
            }
            row_actions = row_actions.child(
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
            );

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
                    .child(row_actions),
            );
        }

        if !self.catalog.is_empty() {
            if let Some(target_group) = self
                .groups
                .iter()
                .find(|g| g.visibility == GroupVisibility::Normal)
                .or_else(|| self.groups.first())
            {
                let target_id = target_group.id.clone();
                let target_title = target_group.title.clone();
                let mut chips = div().flex().flex_wrap().gap(px(6.0));
                for entry in self.catalog.iter().take(6) {
                    let entry_clone = entry.clone();
                    let tid = target_id.clone();
                    chips = chips.child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgba(0x233044ff))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.quick_add_catalog_entry(&tid, &entry_clone, cx);
                                }),
                            )
                            .child(format!("+ {}", entry.name)),
                    );
                }
                root = root.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(rgba(0x1b2230ff))
                        .child(format!("Quick-Add Discovered Apps → {target_title}"))
                        .child(chips),
                );
            }
        }

        root
    }
}
