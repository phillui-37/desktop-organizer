use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::thread;

use desktop_organizer_core::catalog::{default_app_search_dirs, discover_apps};
use desktop_organizer_core::config::{AppConfig, BlurMode, load_toml_or_default};
use desktop_organizer_core::groups::GroupsFile;
use desktop_organizer_core::ipc::{IpcCommand, IpcListener, IpcResponse};
use desktop_organizer_core::launcher::{build_launch_plan, execute_launch_plan};
use desktop_organizer_core::monitors::MonitorsFile;
use desktop_organizer_core::paths::{ConfigPaths, HostOs};
use desktop_organizer_core::state::{
    ConnectedMonitor, DesktopStateMachine, LayerShellCapability, NormalFenceSurface, StateEvent,
    SurfacePlan,
};
use desktop_organizer_theme::resolve::{ResolvedTheme, resolve_theme};
use desktop_organizer_theme::schema::{ThemePack, builtin_dark_theme, load_theme_packs};
use gpui::{
    App, Bounds, Size, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point,
    prelude::*, px,
};

use crate::fence_view::FenceView;
use crate::manager_view::ManagerView;

pub const GNOME_WAYLAND_DEGRADED_BANNER: &str =
    "Desktop-pinned fences require the optional GNOME Shell extension on GNOME Wayland. Peek and Hidden hotkey overlays remain active.";

/// Headless-testable daemon controller coordinating config, themes, state machine,
/// IPC commands, and Manager fallback visibility.
pub struct DaemonController {
    paths: ConfigPaths,
    state: DesktopStateMachine,
    themes: BTreeMap<String, ThemePack>,
    manager_open: bool,
    quit_requested: bool,
}

impl DaemonController {
    pub fn new(
        paths: ConfigPaths,
        config: AppConfig,
        groups: GroupsFile,
        monitors: MonitorsFile,
        themes: BTreeMap<String, ThemePack>,
        connected_monitors: Vec<ConnectedMonitor>,
        capability: LayerShellCapability,
    ) -> Self {
        let manager_open = groups.groups.is_empty();
        let state = DesktopStateMachine::new(
            config,
            groups,
            monitors,
            connected_monitors,
            capability,
        );
        Self {
            paths,
            state,
            themes,
            manager_open,
            quit_requested: false,
        }
    }

    pub fn manager_open(&self) -> bool {
        self.manager_open
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    pub fn current_plan(&self) -> SurfacePlan {
        self.state.plan()
    }

    pub fn gnome_pinning_banner(&self) -> Option<&'static str> {
        if self.state.plan().desktop_pinning_degraded {
            Some(GNOME_WAYLAND_DEGRADED_BANNER)
        } else {
            None
        }
    }

    pub fn active_theme_pack(&self) -> ThemePack {
        self.themes
            .get(&self.state.config().theme)
            .cloned()
            .unwrap_or_else(builtin_dark_theme)
    }

    pub fn resolved_theme_for_group(&self, group_id: &str) -> ResolvedTheme {
        let active = self.active_theme_pack();
        let override_cfg = self
            .state
            .groups()
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .and_then(|g| g.theme_override.as_ref());
        resolve_theme(&active, &self.themes, override_cfg)
            .unwrap_or_else(|_| resolve_theme(&builtin_dark_theme(), &self.themes, None).unwrap())
    }

    pub fn handle_ipc_command(&mut self, cmd: IpcCommand) -> (IpcResponse, SurfacePlan) {
        let plan = match cmd {
            IpcCommand::Ping => return (IpcResponse::Pong, self.state.plan()),
            IpcCommand::TogglePeek => self.state.apply(StateEvent::TogglePeek),
            IpcCommand::ToggleHiddenAll => self.state.apply(StateEvent::ToggleHiddenAll),
            IpcCommand::ToggleGroup { id } => self.state.apply(StateEvent::ToggleGroup(id)),
            IpcCommand::ToggleDesktop => self.state.apply(StateEvent::ToggleDesktop),
            IpcCommand::OpenManager => {
                self.manager_open = true;
                self.state.plan()
            }
            IpcCommand::ReloadConfig => {
                let config: AppConfig =
                    load_toml_or_default(&self.paths.config_file).unwrap_or_default();
                let groups: GroupsFile =
                    load_toml_or_default(&self.paths.groups_file).unwrap_or_default();
                let monitors: MonitorsFile =
                    load_toml_or_default(&self.paths.monitors_file).unwrap_or_default();
                self.themes = load_theme_packs(&self.paths.themes_dir);
                self.state.apply(StateEvent::ConfigReloaded {
                    config,
                    groups,
                    monitors,
                })
            }
            IpcCommand::Quit => {
                self.quit_requested = true;
                self.state.plan()
            }
        };
        (IpcResponse::Ok, plan)
    }
}

pub fn normal_fence_window_options(
    surface: &NormalFenceSurface,
    theme: &ResolvedTheme,
) -> WindowOptions {
    let bounds = WindowBounds::Windowed(Bounds {
        origin: point(px(surface.geometry.x as f32), px(surface.geometry.y as f32)),
        size: Size::new(
            px(surface.geometry.width as f32),
            px(surface.geometry.height as f32),
        ),
    });

    let background = match theme.blur_mode {
        BlurMode::NativeBlur => WindowBackgroundAppearance::Blurred,
        BlurMode::WallpaperCropBlur | BlurMode::SolidAlpha => {
            WindowBackgroundAppearance::Transparent
        }
    };

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let kind = WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
        namespace: format!("desktop-organizer-fence-{}", surface.group_id),
        layer: gpui::layer_shell::Layer::Bottom,
        anchor: gpui::layer_shell::Anchor::TOP | gpui::layer_shell::Anchor::LEFT,
        margin: Some((
            px(surface.geometry.y as f32),
            px(0.0),
            px(0.0),
            px(surface.geometry.x as f32),
        )),
        keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::OnDemand,
        ..Default::default()
    });

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let kind = WindowKind::Normal;

    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: None,
        focus: false,
        show: true,
        kind,
        window_background: background,
        app_id: Some("desktop-organizer".into()),
        ..Default::default()
    }
}

pub fn manager_window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(140.0), px(120.0)),
            size: Size::new(px(720.0), px(520.0)),
        })),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("desktop-organizer".into()),
        ..Default::default()
    }
}

/// Boot the live GPUI daemon process, spawn the IPC listener loop, and open initial windows.
pub fn run_daemon(paths: ConfigPaths, ipc_listener: IpcListener) {
    let config: AppConfig = load_toml_or_default(&paths.config_file).unwrap_or_default();
    let paths = ConfigPaths::from_current_env(config.device_profile.as_deref());
    let groups: GroupsFile = load_toml_or_default(&paths.groups_file).unwrap_or_default();
    let monitors: MonitorsFile = load_toml_or_default(&paths.monitors_file).unwrap_or_default();
    let themes = load_theme_packs(&paths.themes_dir);

    let os = HostOs::current();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let catalog = discover_apps(&default_app_search_dirs(os, &home), os);
    let known_app_ids: HashSet<String> = catalog.iter().map(|c| c.app_id.clone()).collect();

    let connected = vec![ConnectedMonitor {
        id: "PRIMARY".into(),
        width: 1920,
        height: 1080,
        is_active: true,
        is_primary: true,
    }];
    let controller = DaemonController::new(
        paths,
        config,
        groups.clone(),
        monitors,
        themes,
        connected,
        LayerShellCapability::Supported,
    );

    thread::spawn(move || {
        loop {
            let Ok(cmd) = ipc_listener.accept_one(|cmd| match cmd {
                IpcCommand::Ping => IpcResponse::Pong,
                _ => IpcResponse::Ok,
            }) else {
                continue;
            };
            if cmd == IpcCommand::Quit {
                std::process::exit(0);
            }
        }
    });

    gpui_platform::application().run(move |cx: &mut App| {
        let plan = controller.current_plan();
        for surface in &plan.normal_surfaces {
            if let Some(group) = groups.groups.iter().find(|g| g.id == surface.group_id) {
                let theme = controller.resolved_theme_for_group(&group.id);
                let opts = normal_fence_window_options(surface, &theme);
                let group_clone = group.clone();
                let known = known_app_ids.clone();
                let launch_group = group.clone();
                let on_launch = Arc::new(move |item_id: &str| {
                    if let Some(item) = launch_group.items.iter().find(|i| i.id == item_id) {
                        if let Ok(plan) = build_launch_plan(&item.target, os) {
                            let _ = execute_launch_plan(&plan);
                        }
                    }
                });
                cx.open_window(opts, move |_window, cx| {
                    cx.new(|cx| FenceView::new(group_clone, theme, known, Some(on_launch), None, cx))
                })
                .detach();
            }
        }

        if controller.manager_open() {
            let mgr_groups = groups.groups.clone();
            let mgr_catalog = catalog.clone();
            let active_theme = controller.active_theme_pack().name;
            let banner = controller.gnome_pinning_banner().map(ToString::to_string);
            cx.open_window(manager_window_options(), move |_window, cx| {
                cx.new(|_| ManagerView::new(mgr_groups, mgr_catalog, active_theme, banner))
            })
            .detach();
        }
    });
}
