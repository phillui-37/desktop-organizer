use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use desktop_organizer_core::catalog::{CatalogEntry, default_app_search_dirs, discover_apps};
use desktop_organizer_core::config::{
    AppConfig, BlurMode, load_toml_or_default, save_toml_atomic,
};
use desktop_organizer_core::groups::{FenceGroup, GroupsFile};
use desktop_organizer_core::icons::resolve_icon_path;
use desktop_organizer_core::inbox::{
    DESKTOP_INBOX_GROUP_ID, DesktopInboxState, default_desktop_dir, project_desktop_inbox,
};
use desktop_organizer_core::ipc::{IpcCommand, IpcListener, IpcResponse};
use desktop_organizer_core::launcher::{build_launch_plan, execute_launch_plan};
use desktop_organizer_core::monitors::MonitorsFile;
use desktop_organizer_core::paths::{ConfigPaths, HostOs, PathEnv, current_home_dir};
use desktop_organizer_core::state::{
    ConnectedMonitor, DesktopStateMachine, LayerShellCapability, NormalFenceSurface,
    OverlayBoardPlan, StateEvent, SurfacePlan,
};
use desktop_organizer_platform::appearance::{
    detect_current_wallpaper_for_appearance, detect_system_appearance,
};
use desktop_organizer_platform::desktop_click::{
    DesktopClickRuntime, start_desktop_double_click_listener,
};
use desktop_organizer_platform::hotkeys::{
    HotkeyRuntime, collect_hotkey_bindings, start_hotkey_listener,
};
use desktop_organizer_platform::watcher::ConfigWatcher;
use desktop_organizer_platform::{
    DesktopWindowBackend, SurfaceBounds, SurfaceVisualOptions, WindowRole, default_window_backend,
};
use desktop_organizer_theme::backdrop::{crop_and_blur_wallpaper_png, load_wallpaper_rgba};
use desktop_organizer_theme::palette::{
    SystemColorHints, WallpaperPalette, extract_palette_from_image_path,
};
use desktop_organizer_theme::resolve::{ResolvedTheme, resolve_theme_adaptive};
use desktop_organizer_theme::schema::{ThemePack, builtin_dark_theme, load_theme_packs};
use gpui::{
    ActivationPolicy, AnyWindowHandle, App, Bounds, Image, ImageFormat, QuitMode, Size,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    prelude::*, px,
};
use raw_window_handle::HasWindowHandle;

use crate::fence_view::FenceView;
use crate::manager_view::ManagerView;
use crate::overlay_board::OverlayBoardView;

pub const GNOME_WAYLAND_DEGRADED_BANNER: &str =
    "Desktop-pinned fences require the optional GNOME Shell extension on GNOME Wayland. Peek and Hidden hotkey overlays remain active.";

fn compose_effective_groups(
    user_groups: &GroupsFile,
    config: &AppConfig,
    desktop_dir: &Path,
    desktop_state: &DesktopInboxState,
) -> GroupsFile {
    let mut groups: Vec<FenceGroup> = user_groups
        .groups
        .iter()
        .filter(|g| g.id != DESKTOP_INBOX_GROUP_ID)
        .cloned()
        .collect();
    if config.desktop_inbox_enabled {
        groups.push(project_desktop_inbox(desktop_dir, desktop_state));
    }
    GroupsFile { groups }
}

/// Headless-testable daemon controller coordinating config, themes, adaptive wallpaper palette,
/// runtime `~/Desktop` Inbox projection, state machine, IPC commands, and Manager visibility.
pub struct DaemonController {
    paths: ConfigPaths,
    path_env: PathEnv,
    host_os: HostOs,
    desktop_dir: PathBuf,
    user_groups: GroupsFile,
    desktop_state: DesktopInboxState,
    state: DesktopStateMachine,
    themes: BTreeMap<String, ThemePack>,
    wallpaper_palette: Option<WallpaperPalette>,
    wallpaper_path: Option<PathBuf>,
    wallpaper_rgba: Option<Arc<desktop_organizer_theme::RgbaImage>>,
    system_hints: SystemColorHints,
    manager_open: bool,
    manager_activate_pending: bool,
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
        Self::new_with_env(
            paths,
            PathEnv::from_process(),
            HostOs::current(),
            config,
            groups,
            monitors,
            themes,
            connected_monitors,
            capability,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_env(
        paths: ConfigPaths,
        path_env: PathEnv,
        host_os: HostOs,
        config: AppConfig,
        groups: GroupsFile,
        monitors: MonitorsFile,
        themes: BTreeMap<String, ThemePack>,
        connected_monitors: Vec<ConnectedMonitor>,
        capability: LayerShellCapability,
    ) -> Self {
        let desktop_dir = default_desktop_dir(&path_env.home_dir);
        let desktop_state: DesktopInboxState =
            load_toml_or_default(&paths.desktop_state_file).unwrap_or_default();
        let clean_user_groups = GroupsFile {
            groups: groups
                .groups
                .into_iter()
                .filter(|g| g.id != DESKTOP_INBOX_GROUP_ID)
                .collect(),
        };
        let effective = compose_effective_groups(
            &clean_user_groups,
            &config,
            &desktop_dir,
            &desktop_state,
        );
        let manager_open = effective.groups.is_empty();
        let state = DesktopStateMachine::new(
            config,
            effective,
            monitors,
            connected_monitors,
            capability,
        );
        Self {
            paths,
            path_env,
            host_os,
            desktop_dir,
            user_groups: clean_user_groups,
            desktop_state,
            state,
            themes,
            wallpaper_palette: None,
            wallpaper_path: None,
            wallpaper_rgba: None,
            system_hints: SystemColorHints::default(),
            manager_open,
            manager_activate_pending: manager_open,
            quit_requested: false,
        }
    }

    pub fn paths(&self) -> &ConfigPaths {
        &self.paths
    }

    pub fn config(&self) -> &AppConfig {
        self.state.config()
    }

    /// Effective runtime groups (user groups + opt-in projected `~/Desktop` Inbox).
    pub fn groups(&self) -> &GroupsFile {
        self.state.groups()
    }

    /// Persisted user-authored groups only (excludes runtime-projected `desktop-inbox`).
    pub fn user_groups(&self) -> &GroupsFile {
        &self.user_groups
    }

    pub fn available_theme_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.themes.keys().cloned().collect();
        if names.is_empty() {
            names = vec!["dark".into(), "light".into(), "frosted".into()];
        }
        names
    }

    pub fn wallpaper_palette(&self) -> Option<&WallpaperPalette> {
        self.wallpaper_palette.as_ref()
    }

    pub fn set_adaptive_context(
        &mut self,
        palette: Option<WallpaperPalette>,
        hints: SystemColorHints,
    ) {
        self.wallpaper_palette = palette;
        self.system_hints = hints;
    }

    pub fn set_wallpaper_backdrop(
        &mut self,
        path: Option<PathBuf>,
        rgba: Option<Arc<desktop_organizer_theme::RgbaImage>>,
    ) {
        self.wallpaper_path = path;
        self.wallpaper_rgba = rgba;
    }

    pub fn wallpaper_path(&self) -> Option<&PathBuf> {
        self.wallpaper_path.as_ref()
    }

    pub fn wallpaper_rgba(&self) -> Option<Arc<desktop_organizer_theme::RgbaImage>> {
        self.wallpaper_rgba.clone()
    }

    pub fn monitor_dimensions(&self, monitor_id: &str) -> (u32, u32) {
        self.state
            .connected_monitors()
            .iter()
            .find(|m| m.id == monitor_id)
            .map(|m| (m.width, m.height))
            .unwrap_or((1920, 1080))
    }

    pub fn set_desktop_dir(&mut self, dir: PathBuf) {
        self.desktop_dir = dir;
        let effective = compose_effective_groups(
            &self.user_groups,
            self.state.config(),
            &self.desktop_dir,
            &self.desktop_state,
        );
        self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: effective,
            monitors: self.state.monitors().clone(),
        });
    }

    pub fn manager_open(&self) -> bool {
        self.manager_open
    }

    pub fn set_manager_open(&mut self, open: bool) {
        self.manager_open = open;
        if !open {
            self.manager_activate_pending = false;
        }
    }

    pub fn take_manager_activate_pending(&mut self) -> bool {
        let was = self.manager_activate_pending;
        self.manager_activate_pending = false;
        was
    }

    pub fn refresh_desktop_inbox(&mut self) -> SurfacePlan {
        if !self.state.config().desktop_inbox_enabled {
            return self.state.plan();
        }
        let effective = compose_effective_groups(
            &self.user_groups,
            self.state.config(),
            &self.desktop_dir,
            &self.desktop_state,
        );
        self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: effective,
            monitors: self.state.monitors().clone(),
        })
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    pub fn current_plan(&self) -> SurfacePlan {
        self.state.plan()
    }

    pub fn apply_event(&mut self, event: StateEvent) -> SurfacePlan {
        self.state.apply(event)
    }

    pub fn group_pages(&self) -> BTreeMap<String, u32> {
        let mut out = BTreeMap::new();
        for map in self.state.monitors().monitors.values() {
            for (gid, geom) in map {
                out.entry(gid.clone()).or_insert(geom.page);
            }
        }
        out
    }

    pub fn move_group_to_page(&mut self, group_id: &str, page: u32) -> Result<SurfacePlan, String> {
        let plan = self.state.apply(StateEvent::MoveGroupToPage {
            group_id: group_id.to_string(),
            page,
        });
        save_toml_atomic(&self.paths.monitors_file, self.state.monitors())
            .map_err(|e| e.to_string())?;
        Ok(plan)
    }

    pub fn toggle_rollup(&mut self, group_id: &str) -> Result<SurfacePlan, String> {
        let plan = self.state.apply(StateEvent::ToggleRollUp {
            group_id: group_id.to_string(),
        });
        save_toml_atomic(&self.paths.monitors_file, self.state.monitors())
            .map_err(|e| e.to_string())?;
        Ok(plan)
    }

    pub fn update_geometry(
        &mut self,
        group_id: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<SurfacePlan, String> {
        let plan = self.state.apply(StateEvent::UpdateGeometry {
            group_id: group_id.to_string(),
            x,
            y,
            width,
            height,
        });
        save_toml_atomic(&self.paths.monitors_file, self.state.monitors())
            .map_err(|e| e.to_string())?;
        Ok(plan)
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

    pub fn resolved_default_theme(&self) -> ResolvedTheme {
        let active = self.active_theme_pack();
        resolve_theme_adaptive(
            &active,
            &self.themes,
            self.state.config(),
            None,
            self.wallpaper_palette.as_ref(),
            Some(&self.system_hints),
        )
        .unwrap_or_else(|_| {
            resolve_theme_adaptive(
                &builtin_dark_theme(),
                &self.themes,
                self.state.config(),
                None,
                self.wallpaper_palette.as_ref(),
                Some(&self.system_hints),
            )
            .unwrap()
        })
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
        resolve_theme_adaptive(
            &active,
            &self.themes,
            self.state.config(),
            override_cfg,
            self.wallpaper_palette.as_ref(),
            Some(&self.system_hints),
        )
        .unwrap_or_else(|_| self.resolved_default_theme())
    }

    pub fn resolved_themes_by_group(&self) -> BTreeMap<String, ResolvedTheme> {
        self.state
            .groups()
            .groups
            .iter()
            .map(|g| (g.id.clone(), self.resolved_theme_for_group(&g.id)))
            .collect()
    }

    /// Update a single group. Edits on the runtime-projected `desktop-inbox` persist tags only
    /// into `desktop-state.toml` and NEVER write temporary desktop files into `groups.toml`.
    pub fn update_single_group(&mut self, updated: FenceGroup) -> Result<SurfacePlan, String> {
        if updated.id == DESKTOP_INBOX_GROUP_ID {
            self.desktop_state.sync_tags_from_group(&updated);
            save_toml_atomic(&self.paths.desktop_state_file, &self.desktop_state)
                .map_err(|e| e.to_string())?;
            let effective = compose_effective_groups(
                &self.user_groups,
                self.state.config(),
                &self.desktop_dir,
                &self.desktop_state,
            );
            return Ok(self.state.apply(StateEvent::ConfigReloaded {
                config: self.state.config().clone(),
                groups: effective,
                monitors: self.state.monitors().clone(),
            }));
        }

        let mut next_user = self.user_groups.clone();
        if let Some(slot) = next_user.groups.iter_mut().find(|g| g.id == updated.id) {
            *slot = updated;
        } else {
            next_user.groups.push(updated);
        }
        save_toml_atomic(&self.paths.groups_file, &next_user).map_err(|e| e.to_string())?;
        self.user_groups = next_user;
        let effective = compose_effective_groups(
            &self.user_groups,
            self.state.config(),
            &self.desktop_dir,
            &self.desktop_state,
        );
        Ok(self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: effective,
            monitors: self.state.monitors().clone(),
        }))
    }

    pub fn replace_all_groups(&mut self, groups: Vec<FenceGroup>) -> Result<SurfacePlan, String> {
        let next_user = GroupsFile {
            groups: groups
                .into_iter()
                .filter(|g| g.id != DESKTOP_INBOX_GROUP_ID)
                .collect(),
        };
        save_toml_atomic(&self.paths.groups_file, &next_user).map_err(|e| e.to_string())?;
        self.user_groups = next_user;
        let effective = compose_effective_groups(
            &self.user_groups,
            self.state.config(),
            &self.desktop_dir,
            &self.desktop_state,
        );
        Ok(self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: effective,
            monitors: self.state.monitors().clone(),
        }))
    }

    pub fn update_config(&mut self, next_config: AppConfig) -> Result<SurfacePlan, String> {
        save_toml_atomic(&self.paths.config_file, &next_config).map_err(|e| e.to_string())?;
        let next_paths = ConfigPaths::resolve(
            &self.path_env,
            self.host_os,
            next_config.device_profile.as_deref(),
        );
        self.paths = next_paths;
        let effective = compose_effective_groups(
            &self.user_groups,
            &next_config,
            &self.desktop_dir,
            &self.desktop_state,
        );
        Ok(self.state.apply(StateEvent::ConfigReloaded {
            config: next_config,
            groups: effective,
            monitors: self.state.monitors().clone(),
        }))
    }

    /// Dispatch an IPC command. On `ReloadConfig`, malformed TOML preserves the last
    /// known good in-memory state and returns `IpcResponse::Error`.
    pub fn handle_ipc_command(&mut self, cmd: IpcCommand) -> (IpcResponse, SurfacePlan) {
        let plan = match cmd {
            IpcCommand::Ping => return (IpcResponse::Pong, self.state.plan()),
            IpcCommand::TogglePeek => self.state.apply(StateEvent::TogglePeek),
            IpcCommand::ToggleHiddenAll => self.state.apply(StateEvent::ToggleHiddenAll),
            IpcCommand::ToggleGroup { id } => self.state.apply(StateEvent::ToggleGroup(id)),
            IpcCommand::ToggleDesktop => self.state.apply(StateEvent::ToggleDesktop),
            IpcCommand::NextPage => self.state.apply(StateEvent::NextPage),
            IpcCommand::PrevPage => self.state.apply(StateEvent::PrevPage),
            IpcCommand::SwitchPage { page } => self.state.apply(StateEvent::SwitchPage(page)),
            IpcCommand::MoveToPage { id, page } => match self.move_group_to_page(&id, page) {
                Ok(plan) => plan,
                Err(message) => {
                    return (IpcResponse::Error { message }, self.state.plan());
                }
            },
            IpcCommand::ToggleRollUp { id } => match self.toggle_rollup(&id) {
                Ok(plan) => plan,
                Err(message) => {
                    return (IpcResponse::Error { message }, self.state.plan());
                }
            },
            IpcCommand::MoveResize {
                id,
                x,
                y,
                width,
                height,
            } => match self.update_geometry(&id, x, y, width, height) {
                Ok(plan) => plan,
                Err(message) => {
                    return (IpcResponse::Error { message }, self.state.plan());
                }
            },
            IpcCommand::OpenManager => {
                self.manager_open = true;
                self.manager_activate_pending = true;
                // Dismiss any topmost Peek/Hidden overlay so Manager is immediately visible.
                self.state.apply(StateEvent::DismissOverlay)
            }
            IpcCommand::ReloadConfig => {
                let config: AppConfig = match load_toml_or_default(&self.paths.config_file) {
                    Ok(c) => c,
                    Err(err) => {
                        return (
                            IpcResponse::Error {
                                message: err.to_string(),
                            },
                            self.state.plan(),
                        );
                    }
                };
                let next_paths = ConfigPaths::resolve(
                    &self.path_env,
                    self.host_os,
                    config.device_profile.as_deref(),
                );
                let user_groups: GroupsFile =
                    match load_toml_or_default::<GroupsFile>(&next_paths.groups_file) {
                    Ok(g) => GroupsFile {
                        groups: g
                            .groups
                            .into_iter()
                            .filter(|g| g.id != DESKTOP_INBOX_GROUP_ID)
                            .collect(),
                    },
                    Err(err) => {
                        return (
                            IpcResponse::Error {
                                message: err.to_string(),
                            },
                            self.state.plan(),
                        );
                    }
                };
                let monitors: MonitorsFile = match load_toml_or_default(&next_paths.monitors_file) {
                    Ok(m) => m,
                    Err(err) => {
                        return (
                            IpcResponse::Error {
                                message: err.to_string(),
                            },
                            self.state.plan(),
                        );
                    }
                };
                let desktop_state: DesktopInboxState =
                    match load_toml_or_default(&next_paths.desktop_state_file) {
                        Ok(s) => s,
                        Err(err) => {
                            return (
                                IpcResponse::Error {
                                    message: err.to_string(),
                                },
                                self.state.plan(),
                            );
                        }
                    };
                self.paths = next_paths;
                self.user_groups = user_groups;
                self.desktop_state = desktop_state;
                self.themes = load_theme_packs(&self.paths.themes_dir);
                let effective = compose_effective_groups(
                    &self.user_groups,
                    &config,
                    &self.desktop_dir,
                    &self.desktop_state,
                );
                self.state.apply(StateEvent::ConfigReloaded {
                    config,
                    groups: effective,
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

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn normal_fence_window_options(
    surface: &NormalFenceSurface,
    theme: &ResolvedTheme,
) -> WindowOptions {
    let height = surface.effective_height();
    let bounds = WindowBounds::Windowed(Bounds {
        origin: point(px(surface.geometry.x as f32), px(surface.geometry.y as f32)),
        size: Size::new(px(surface.geometry.width as f32), px(height as f32)),
    });

    let background = match theme.blur_mode {
        BlurMode::NativeBlur => WindowBackgroundAppearance::Blurred,
        BlurMode::WallpaperCropBlur | BlurMode::SolidAlpha => {
            WindowBackgroundAppearance::Transparent
        }
    };

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let kind = if is_wayland_session() {
        WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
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
        })
    } else {
        WindowKind::Normal
    };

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

pub fn overlay_board_window_options(
    theme: &ResolvedTheme,
    use_xdg_fallback: bool,
) -> WindowOptions {
    let bounds = WindowBounds::Windowed(Bounds {
        origin: point(px(120.0), px(100.0)),
        size: Size::new(px(1120.0), px(680.0)),
    });

    let background = match theme.blur_mode {
        BlurMode::NativeBlur => WindowBackgroundAppearance::Blurred,
        BlurMode::WallpaperCropBlur | BlurMode::SolidAlpha => {
            WindowBackgroundAppearance::Transparent
        }
    };

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let kind = if use_xdg_fallback || !is_wayland_session() {
        WindowKind::Floating
    } else {
        WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
            namespace: "desktop-organizer-overlay".into(),
            layer: gpui::layer_shell::Layer::Overlay,
            anchor: gpui::layer_shell::Anchor::empty(),
            keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::OnDemand,
            ..Default::default()
        })
    };

    #[cfg(target_os = "macos")]
    let kind = {
        let _ = use_xdg_fallback;
        WindowKind::Normal
    };

    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
    let kind = {
        let _ = use_xdg_fallback;
        WindowKind::PopUp
    };

    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: None,
        focus: true,
        show: true,
        kind,
        window_background: background,
        app_id: Some("desktop-organizer-overlay".into()),
        ..Default::default()
    }
}

pub fn manager_window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(140.0), px(120.0)),
            size: Size::new(px(760.0), px(580.0)),
        })),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("desktop-organizer-manager".into()),
        ..Default::default()
    }
}

enum RuntimeMessage {
    Ipc {
        cmd: IpcCommand,
        reply: mpsc::Sender<IpcResponse>,
    },
    Event(StateEvent),
    ToggleRollUp(String),
    GeometryUpdated {
        group_id: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    GroupUpdated(FenceGroup),
    AllGroupsReplaced(Vec<FenceGroup>),
    ConfigUpdated(AppConfig),
    DesktopDirChanged,
    AppearanceUpdated {
        wallpaper_path: Option<PathBuf>,
        wallpaper_rgba: Option<Arc<desktop_organizer_theme::RgbaImage>>,
        palette: Option<WallpaperPalette>,
        hints: SystemColorHints,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct NormalSurfaceSignature {
    x: i32,
    y: i32,
    width: u32,
    effective_height: u32,
    rolled_up: bool,
    theme: ResolvedTheme,
    backdrop_key: Option<PathBuf>,
    group: FenceGroup,
}

#[derive(Clone, Debug, PartialEq)]
struct OverlaySignature {
    plan: OverlayBoardPlan,
    default_theme: ResolvedTheme,
    per_group_themes: BTreeMap<String, ResolvedTheme>,
    groups: Vec<FenceGroup>,
}

#[derive(Default)]
struct SurfaceHandles {
    normal: HashMap<String, (NormalSurfaceSignature, AnyWindowHandle)>,
    overlay: Option<(OverlaySignature, AnyWindowHandle)>,
    manager: Option<WindowHandle<ManagerView>>,
    hotkey_bindings: Vec<(String, IpcCommand)>,
    hotkey_runtime: Option<HotkeyRuntime>,
    desktop_click_runtime: Option<DesktopClickRuntime>,
}

fn close_window_handle(
    handle: AnyWindowHandle,
    backend: &dyn DesktopWindowBackend,
    cx: &mut App,
) {
    if let Err(err) = cx.update_window(handle, |_, window, _| {
        if let Ok(raw) = HasWindowHandle::window_handle(window) {
            if let Err(unmap_err) = backend.unmap_surface(raw.as_raw()) {
                eprintln!("desktop-organizer: unmap_surface error: {unmap_err}");
            }
        }
        window.remove_window();
    }) {
        eprintln!("desktop-organizer: close_window_handle failed: {err:#}");
    }
}

fn resolve_group_icons(
    group: &FenceGroup,
    catalog: &[CatalogEntry],
    os: HostOs,
    home: &Path,
) -> HashMap<String, PathBuf> {
    group
        .items
        .iter()
        .filter_map(|item| {
            resolve_icon_path(item.icon.as_deref(), &item.target, catalog, os, home)
                .map(|p| (item.id.clone(), p))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn reconcile_surfaces(
    controller: &Arc<Mutex<DaemonController>>,
    handles: &Arc<Mutex<SurfaceHandles>>,
    backend: &Arc<Box<dyn DesktopWindowBackend>>,
    known_app_ids: &Arc<HashSet<String>>,
    catalog: &Arc<Vec<CatalogEntry>>,
    tx: &mpsc::Sender<RuntimeMessage>,
    os: HostOs,
    cx: &mut App,
) {
    let (
        plan,
        groups,
        user_groups,
        config,
        available_themes,
        wallpaper_palette,
        wallpaper_path,
        wallpaper_rgba,
        default_theme,
        per_group_themes,
        manager_open,
        manager_activate,
        banner,
        group_pages,
    ) = {
        let mut ctrl = controller.lock().unwrap();
        (
            ctrl.current_plan(),
            ctrl.groups().groups.clone(),
            ctrl.user_groups().groups.clone(),
            ctrl.config().clone(),
            ctrl.available_theme_names(),
            ctrl.wallpaper_palette().cloned(),
            ctrl.wallpaper_path().cloned(),
            ctrl.wallpaper_rgba(),
            ctrl.resolved_default_theme(),
            ctrl.resolved_themes_by_group(),
            ctrl.manager_open(),
            ctrl.take_manager_activate_pending(),
            ctrl.gnome_pinning_banner().map(ToString::to_string),
            ctrl.group_pages(),
        )
    };

    // 0. Reconcile OS global hotkeys on the main thread when bindings change.
    let desired_hotkeys = collect_hotkey_bindings(&config, &GroupsFile { groups: user_groups.clone() });
    let hotkeys_changed = {
        let h = handles.lock().unwrap();
        h.hotkey_runtime.is_none() || h.hotkey_bindings != desired_hotkeys
    };
    if hotkeys_changed {
        // Drop previous runtime BEFORE registering new bindings so X11/macOS grabs never conflict.
        {
            let mut h = handles.lock().unwrap();
            h.hotkey_runtime = None;
            h.hotkey_bindings = desired_hotkeys.clone();
        }
        let tx_hk = tx.clone();
        let (results, runtime) = start_hotkey_listener(
            desired_hotkeys,
            Arc::new(move |cmd| {
                let (reply_tx, _reply_rx) = mpsc::channel();
                let _ = tx_hk.send(RuntimeMessage::Ipc {
                    cmd,
                    reply: reply_tx,
                });
            }),
        );
        for res in &results {
            if !res.registered {
                if let Some(ref err) = res.error {
                    eprintln!(
                        "desktop-organizer: hotkey '{}' not registered: {err}",
                        res.accelerator
                    );
                }
            }
        }
        handles.lock().unwrap().hotkey_runtime = Some(runtime);
    }

    // 0b. Reconcile opt-in empty-desktop double-click hide/show listener.
    let want_dblclick = config.double_click_desktop_hide;
    let has_dblclick = handles.lock().unwrap().desktop_click_runtime.is_some();
    if want_dblclick && !has_dblclick {
        let tx_dc = tx.clone();
        let rt = start_desktop_double_click_listener(Arc::new(move || {
            let (reply_tx, _reply_rx) = mpsc::channel();
            let _ = tx_dc.send(RuntimeMessage::Ipc {
                cmd: IpcCommand::ToggleDesktop,
                reply: reply_tx,
            });
        }));
        handles.lock().unwrap().desktop_click_runtime = Some(rt);
    } else if !want_dblclick && has_dblclick {
        handles.lock().unwrap().desktop_click_runtime = None;
    }

    // 1. Reconcile Normal desktop fence windows (recreating when Roll-up height, theme, or bounds change).
    let desired_normal: HashSet<String> = plan
        .normal_surfaces
        .iter()
        .map(|s| s.group_id.clone())
        .collect();
    let stale_normals: Vec<AnyWindowHandle> = {
        let mut h = handles.lock().unwrap();
        let to_remove: Vec<String> = h
            .normal
            .keys()
            .filter(|id| !desired_normal.contains(*id))
            .cloned()
            .collect();
        to_remove
            .into_iter()
            .filter_map(|id| h.normal.remove(&id).map(|(_, win)| win))
            .collect()
    };
    for win in stale_normals {
        close_window_handle(win, backend.as_ref().as_ref(), cx);
    }

    for surface in &plan.normal_surfaces {
        let Some(group) = groups.iter().find(|g| g.id == surface.group_id).cloned() else {
            continue;
        };
        let theme = per_group_themes
            .get(&group.id)
            .cloned()
            .unwrap_or_else(|| default_theme.clone());
        let effective_height = surface.effective_height();
        let backdrop_key = if theme.blur_mode == BlurMode::WallpaperCropBlur {
            wallpaper_path.clone()
        } else {
            None
        };
        let sig = NormalSurfaceSignature {
            x: surface.geometry.x,
            y: surface.geometry.y,
            width: surface.geometry.width,
            effective_height,
            rolled_up: surface.geometry.rolled_up,
            theme: theme.clone(),
            backdrop_key: backdrop_key.clone(),
            group: group.clone(),
        };

        let existing_matches = handles
            .lock()
            .unwrap()
            .normal
            .get(&surface.group_id)
            .is_some_and(|(cur_sig, _)| cur_sig == &sig);
        if existing_matches {
            continue;
        }
        if let Some((_, old_win)) = handles.lock().unwrap().normal.remove(&surface.group_id) {
            close_window_handle(old_win, backend.as_ref().as_ref(), cx);
        }

        let opts = normal_fence_window_options(surface, &theme);
        let visual = SurfaceVisualOptions {
            opacity: theme.opacity,
            blur_mode: theme.blur_mode,
            bounds: Some(SurfaceBounds {
                x: surface.geometry.x,
                y: surface.geometry.y,
                width: surface.geometry.width,
                height: effective_height,
            }),
        };
        let known = (**known_app_ids).clone();
        let launch_group = group.clone();
        let tx_launch = tx.clone();
        let on_launch = Arc::new(move |item_id: &str| {
            if let Some(item) = launch_group.items.iter().find(|i| i.id == item_id) {
                if let Ok(lp) = build_launch_plan(&item.target, os) {
                    let _ = execute_launch_plan(&lp);
                }
            }
            let _ = tx_launch.send(RuntimeMessage::Event(StateEvent::ItemLaunched {
                group_id: launch_group.id.clone(),
            }));
        });
        let tx_changed = tx.clone();
        let on_group_changed = Arc::new(move |updated: &FenceGroup| {
            let _ = tx_changed.send(RuntimeMessage::GroupUpdated(updated.clone()));
        });
        let tx_rollup = tx.clone();
        let on_toggle_rollup = Arc::new(move |gid: &str| {
            let _ = tx_rollup.send(RuntimeMessage::ToggleRollUp(gid.to_string()));
        });
        let tx_geom = tx.clone();
        let on_geometry_changed = Arc::new(move |gid: &str, x: i32, y: i32, w: u32, h: u32| {
            let _ = tx_geom.send(RuntimeMessage::GeometryUpdated {
                group_id: gid.to_string(),
                x,
                y,
                width: w,
                height: h,
            });
        });
        let geom_tuple = (
            surface.geometry.x,
            surface.geometry.y,
            surface.geometry.width,
            surface.geometry.height,
        );
        let backend_ref = Arc::clone(backend);
        let gid = group.id.clone();
        let handles_for_open = Arc::clone(handles);
        let sig_for_open = sig.clone();
        let rolled_up = surface.geometry.rolled_up;
        let tx_degrade = tx.clone();

        let icon_paths = resolve_group_icons(&group, catalog, os, &current_home_dir());
        let backdrop_image: Option<Arc<Image>> = if theme.blur_mode == BlurMode::WallpaperCropBlur {
            wallpaper_rgba.as_ref().and_then(|wp| {
                let (mon_w, mon_h) = controller.lock().unwrap().monitor_dimensions(&surface.monitor_id);
                let png = crop_and_blur_wallpaper_png(
                    wp,
                    mon_w,
                    mon_h,
                    (
                        surface.geometry.x,
                        surface.geometry.y,
                        surface.geometry.width,
                        effective_height,
                    ),
                    6.0,
                    theme.surface_bg,
                )?;
                Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
            })
        } else {
            None
        };
        let open_task = cx.open_window(opts, move |window, cx| {
            handles_for_open
                .lock()
                .unwrap()
                .normal
                .insert(gid, (sig_for_open, gpui::Window::window_handle(window)));
            if let Ok(raw) = HasWindowHandle::window_handle(window) {
                let _ = backend_ref.configure_surface(raw.as_raw(), WindowRole::NormalDesktop, visual);
            }
            cx.new(|cx| {
                FenceView::new(group, theme, known, Some(on_launch), Some(on_group_changed), cx)
                    .with_rolled_up(rolled_up)
                    .with_rollup_callback(Some(on_toggle_rollup))
                    .with_geometry(geom_tuple.0, geom_tuple.1, geom_tuple.2, geom_tuple.3)
                    .with_geometry_callback(Some(on_geometry_changed))
                    .with_icon_paths(icon_paths)
                    .with_backdrop_image(backdrop_image)
            })
        });

        cx.spawn(async move |_cx| {
            if let Err(err) = open_task.await {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if err
                    .downcast_ref::<gpui::layer_shell::LayerShellNotSupportedError>()
                    .is_some()
                {
                    let _ = tx_degrade.send(RuntimeMessage::Event(StateEvent::LayerShellDegraded));
                    return;
                }
                let _ = (&err, &tx_degrade);
            }
        })
        .detach();
    }

    // 2. Reconcile unified Peek / Hidden overlay board (unmapped immediately when None).
    let desired_overlay_sig = plan.overlay_board.clone().map(|board_plan| OverlaySignature {
        plan: board_plan,
        default_theme: default_theme.clone(),
        per_group_themes: per_group_themes.clone(),
        groups: groups.clone(),
    });
    let needs_overlay_replace = {
        let h = handles.lock().unwrap();
        match (&desired_overlay_sig, &h.overlay) {
            (None, None) => false,
            (Some(want), Some((cur, _))) => want != cur,
            _ => true,
        }
    };
    if needs_overlay_replace {
        if let Some((_, old_handle)) = handles.lock().unwrap().overlay.take() {
            close_window_handle(old_handle, backend.as_ref().as_ref(), cx);
        }
        if let Some(overlay_sig) = desired_overlay_sig {
            let board_plan = overlay_sig.plan.clone();
            let visual = SurfaceVisualOptions {
                opacity: default_theme.opacity,
                blur_mode: default_theme.blur_mode,
                bounds: None,
            };
            let opts = overlay_board_window_options(&default_theme, plan.desktop_pinning_degraded);
            let all_groups = groups.clone();
            let per_themes = per_group_themes.clone();
            let home_dir = current_home_dir();
            let per_icons: BTreeMap<String, HashMap<String, PathBuf>> = all_groups
                .iter()
                .map(|g| (g.id.clone(), resolve_group_icons(g, catalog, os, &home_dir)))
                .collect();
            let theme_clone = default_theme.clone();
            let known = (**known_app_ids).clone();
            let launch_groups = groups.clone();
            let tx_launch = tx.clone();
            let on_launch = Arc::new(move |item_id: &str| {
                for g in &launch_groups {
                    if let Some(item) = g.items.iter().find(|i| i.id == item_id) {
                        if let Ok(lp) = build_launch_plan(&item.target, os) {
                            let _ = execute_launch_plan(&lp);
                        }
                        let _ = tx_launch.send(RuntimeMessage::Event(StateEvent::ItemLaunched {
                            group_id: g.id.clone(),
                        }));
                        break;
                    }
                }
            });
            let tx_changed = tx.clone();
            let on_changed = Arc::new(move |updated: &FenceGroup| {
                let _ = tx_changed.send(RuntimeMessage::GroupUpdated(updated.clone()));
            });
            let tx_dismiss = tx.clone();
            let on_dismiss = Arc::new(move || {
                let _ = tx_dismiss.send(RuntimeMessage::Event(StateEvent::DismissOverlay));
            });
            let backend_ref = Arc::clone(backend);
            let handles_for_open = Arc::clone(handles);
            let open_task = cx.open_window(opts, move |window, cx| {
                handles_for_open.lock().unwrap().overlay =
                    Some((overlay_sig, gpui::Window::window_handle(window)));
                if let Ok(raw) = HasWindowHandle::window_handle(window) {
                    let _ = backend_ref.configure_surface(
                        raw.as_raw(),
                        WindowRole::UnifiedOverlay,
                        visual,
                    );
                }
                cx.new(|cx| {
                    OverlayBoardView::new(
                        board_plan,
                        &all_groups,
                        theme_clone,
                        &per_themes,
                        &per_icons,
                        known,
                        Some(on_launch),
                        Some(on_changed),
                        Some(on_dismiss),
                        cx,
                    )
                })
            });
            open_task.detach();
        }
    }

    // 3. Reconcile Manager window: sync live state into already-open ManagerView,
    // clear `manager_open` if the user closed it via OS chrome, and raise on `OpenManager`.
    let existing_manager = handles.lock().unwrap().manager;
    if let Some(mgr_handle) = existing_manager {
        let sync_res = mgr_handle.update(cx, |mgr, window, cx| {
            mgr.sync_state(
                user_groups.clone(),
                config.clone(),
                available_themes.clone(),
                wallpaper_palette,
                banner.clone(),
                plan.active_page,
                plan.page_count,
                group_pages.clone(),
                cx,
            );
            if manager_activate {
                window.activate_window();
            }
        });
        if sync_res.is_err() {
            handles.lock().unwrap().manager = None;
            if !manager_activate {
                controller.lock().unwrap().set_manager_open(false);
                return;
            }
        } else {
            return;
        }
    }

    if manager_open && handles.lock().unwrap().manager.is_none() {
        let mgr_groups = user_groups;
        let mgr_catalog = (**catalog).clone();
        let tx_mgr_groups = tx.clone();
        let on_groups_updated = Arc::new(move |updated: &[FenceGroup]| {
            let _ = tx_mgr_groups.send(RuntimeMessage::AllGroupsReplaced(updated.to_vec()));
        });
        let tx_mgr_cfg = tx.clone();
        let on_config_updated = Arc::new(move |updated: &AppConfig| {
            let _ = tx_mgr_cfg.send(RuntimeMessage::ConfigUpdated(updated.clone()));
        });
        let tx_mgr_page = tx.clone();
        let on_page_cmd = Arc::new(move |cmd: IpcCommand| {
            let (reply_tx, _reply_rx) = mpsc::channel();
            let _ = tx_mgr_page.send(RuntimeMessage::Ipc {
                cmd,
                reply: reply_tx,
            });
        });
        let active_page = plan.active_page;
        let page_count = plan.page_count;
        let handles_for_open = Arc::clone(handles);
        let ctrl_for_close = Arc::clone(controller);
        let handles_for_close = Arc::clone(handles);
        let open_task = cx.open_window(manager_window_options(), move |window, cx| {
            window.on_window_should_close(cx, move |_window, _cx| {
                ctrl_for_close.lock().unwrap().set_manager_open(false);
                handles_for_close.lock().unwrap().manager = None;
                true
            });
            cx.new(|_| {
                ManagerView::new(
                    mgr_groups,
                    mgr_catalog,
                    config,
                    available_themes,
                    wallpaper_palette,
                    banner,
                    Some(on_groups_updated),
                    Some(on_config_updated),
                )
                .with_page_controls(active_page, page_count, group_pages, Some(on_page_cmd))
            })
        });
        cx.spawn(async move |_cx| {
            if let Ok(win_handle) = open_task.await {
                handles_for_open.lock().unwrap().manager = Some(win_handle);
            }
        })
        .detach();
    }
}

/// Boot the live GPUI daemon process, spawn IPC + ConfigWatcher + appearance watcher bridges,
/// and reconcile surfaces.
pub fn run_daemon(paths: ConfigPaths, ipc_listener: IpcListener) {
    let config: AppConfig = match load_toml_or_default(&paths.config_file) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("desktop-organizer: failed to parse config.toml ({err}); using defaults");
            AppConfig::default()
        }
    };
    let paths = ConfigPaths::from_current_env(config.device_profile.as_deref());
    let groups: GroupsFile = match load_toml_or_default(&paths.groups_file) {
        Ok(g) => g,
        Err(err) => {
            eprintln!("desktop-organizer: failed to parse groups.toml ({err}); starting empty");
            GroupsFile::default()
        }
    };
    let monitors: MonitorsFile = match load_toml_or_default(&paths.monitors_file) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("desktop-organizer: failed to parse monitors.toml ({err}); using defaults");
            MonitorsFile::default()
        }
    };
    let themes = load_theme_packs(&paths.themes_dir);

    let os = HostOs::current();
    let home = current_home_dir();
    let catalog = Arc::new(discover_apps(&default_app_search_dirs(os, &home), os));
    let known_app_ids = Arc::new(
        catalog
            .iter()
            .map(|c| c.app_id.clone())
            .collect::<HashSet<_>>(),
    );

    let backend = Arc::new(default_window_backend());
    let connected = backend.list_monitors();
    let capability = backend.layer_shell_capability();
    let watch_roots = vec![
        paths.root.clone(),
        paths.device_dir.clone(),
        paths.themes_dir.clone(),
    ];

    let desktop_dir = default_desktop_dir(&home);
    let ctrl = DaemonController::new(
        paths, config, groups, monitors, themes, connected, capability,
    );

    let controller = Arc::new(Mutex::new(ctrl));
    let handles = Arc::new(Mutex::new(SurfaceHandles::default()));

    let (tx, rx) = mpsc::channel::<RuntimeMessage>();
    let rx = Arc::new(Mutex::new(rx));

    // IPC listener thread forwards commands to GPUI main loop and awaits exact response.
    let tx_ipc = tx.clone();
    thread::spawn(move || {
        let listener = ipc_listener;
        loop {
            let result = listener.accept_one(|cmd| {
                let (reply_tx, reply_rx) = mpsc::channel();
                if tx_ipc
                    .send(RuntimeMessage::Ipc {
                        cmd: cmd.clone(),
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    return IpcResponse::Error {
                        message: "daemon shutting down".into(),
                    };
                }
                reply_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or_else(|_| IpcResponse::Error {
                        message: "daemon command timeout".into(),
                    })
            });
            if matches!(result, Ok(IpcCommand::Quit)) {
                break;
            }
        }
    });

    // Debounced TOML config watcher triggers ReloadConfig through the same reconciliation loop.
    // Uses blocking `recv()` so idle periods > 60s never drop the watcher.
    if let Ok(watcher) = ConfigWatcher::start(watch_roots, Duration::from_millis(250)) {
        let tx_watch = tx.clone();
        thread::spawn(move || {
            while watcher.recv().is_some() {
                let (reply_tx, _reply_rx) = mpsc::channel();
                if tx_watch
                    .send(RuntimeMessage::Ipc {
                        cmd: IpcCommand::ReloadConfig,
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    // Non-recursive watcher on ~/Desktop refreshes runtime-projected Desktop Inbox live.
    if let Ok(desktop_watcher) =
        ConfigWatcher::start_directory(desktop_dir, Duration::from_millis(400))
    {
        let tx_desktop = tx.clone();
        thread::spawn(move || {
            while desktop_watcher.recv().is_some() {
                if tx_desktop.send(RuntimeMessage::DesktopDirChanged).is_err() {
                    break;
                }
            }
        });
    }

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            cx.set_activation_policy(ActivationPolicy::Accessory);

            reconcile_surfaces(
                &controller,
                &handles,
                &backend,
                &known_app_ids,
                &catalog,
                &tx,
                os,
                cx,
            );

            // Probe OS wallpaper & appearance on the GPUI main thread (required by macOS AppKit
            // NSWorkspace/NSScreen) and offload image palette quantization to background executor.
            let tx_appearance = tx.clone();
            cx.spawn(async move |cx| {
                let mut last_wp: Option<PathBuf> = None;
                let mut last_hints: Option<SystemColorHints> = None;
                let mut first_probe = true;
                loop {
                    if !first_probe {
                        cx.background_executor()
                            .timer(Duration::from_secs(5))
                            .await;
                    }
                    first_probe = false;

                    let (next_hints, next_wp) = cx.update(|_cx| {
                        let hints = detect_system_appearance();
                        let wp = detect_current_wallpaper_for_appearance(None, hints.is_dark);
                        (hints, wp)
                    });

                    if last_hints.as_ref() != Some(&next_hints) || last_wp != next_wp {
                        let wp_for_bg = next_wp.clone();
                        let is_dark = next_hints.is_dark;
                        let (palette, wp_rgba) = cx
                            .background_executor()
                            .spawn(async move {
                                let palette = wp_for_bg
                                    .as_deref()
                                    .and_then(|p| extract_palette_from_image_path(p, is_dark).ok());
                                let wp_rgba = wp_for_bg
                                    .as_deref()
                                    .and_then(load_wallpaper_rgba)
                                    .map(Arc::new);
                                (palette, wp_rgba)
                            })
                            .await;

                        last_wp = next_wp.clone();
                        last_hints = Some(next_hints);
                        if tx_appearance
                            .send(RuntimeMessage::AppearanceUpdated {
                                wallpaper_path: next_wp,
                                wallpaper_rgba: wp_rgba,
                                palette,
                                hints: next_hints,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            })
            .detach();

            let controller_loop = Arc::clone(&controller);
            let handles_loop = Arc::clone(&handles);
            let backend_loop = Arc::clone(&backend);
            let known_loop = Arc::clone(&known_app_ids);
            let catalog_loop = Arc::clone(&catalog);
            let tx_loop = tx.clone();
            let rx_loop = Arc::clone(&rx);

            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(25))
                        .await;

                    let mut pending = Vec::new();
                    if let Ok(guard) = rx_loop.lock() {
                        while let Ok(msg) = guard.try_recv() {
                            pending.push(msg);
                        }
                    }
                    if pending.is_empty() {
                        continue;
                    }

                    let should_quit = cx.update(|cx| {
                        let mut quit = false;
                        for msg in pending {
                            match msg {
                                RuntimeMessage::Ipc { cmd, reply } => {
                                    let (resp, _) =
                                        controller_loop.lock().unwrap().handle_ipc_command(cmd);
                                    let _ = reply.send(resp);
                                    if controller_loop.lock().unwrap().quit_requested() {
                                        quit = true;
                                    }
                                }
                                RuntimeMessage::Event(ev) => {
                                    controller_loop.lock().unwrap().apply_event(ev);
                                }
                                RuntimeMessage::ToggleRollUp(gid) => {
                                    let _ = controller_loop.lock().unwrap().toggle_rollup(&gid);
                                }
                                RuntimeMessage::GeometryUpdated {
                                    group_id,
                                    x,
                                    y,
                                    width,
                                    height,
                                } => {
                                    let _ = controller_loop.lock().unwrap().update_geometry(
                                        &group_id, x, y, width, height,
                                    );
                                }
                                RuntimeMessage::GroupUpdated(group) => {
                                    let _ = controller_loop
                                        .lock()
                                        .unwrap()
                                        .update_single_group(group);
                                }
                                RuntimeMessage::AllGroupsReplaced(groups) => {
                                    let _ = controller_loop
                                        .lock()
                                        .unwrap()
                                        .replace_all_groups(groups);
                                }
                                RuntimeMessage::ConfigUpdated(cfg) => {
                                    let _ = controller_loop.lock().unwrap().update_config(cfg);
                                }
                                RuntimeMessage::DesktopDirChanged => {
                                    controller_loop.lock().unwrap().refresh_desktop_inbox();
                                }
                                RuntimeMessage::AppearanceUpdated {
                                    wallpaper_path,
                                    wallpaper_rgba,
                                    palette,
                                    hints,
                                } => {
                                    let mut ctrl = controller_loop.lock().unwrap();
                                    ctrl.set_adaptive_context(palette, hints);
                                    ctrl.set_wallpaper_backdrop(wallpaper_path, wallpaper_rgba);
                                }
                            }
                        }
                        if quit {
                            cx.quit();
                        } else {
                            reconcile_surfaces(
                                &controller_loop,
                                &handles_loop,
                                &backend_loop,
                                &known_loop,
                                &catalog_loop,
                                &tx_loop,
                                os,
                                cx,
                            );
                        }
                        quit
                    });

                    if should_quit {
                        break;
                    }
                }
            })
            .detach();
        });
}
