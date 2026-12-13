use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use desktop_organizer_core::catalog::{CatalogEntry, default_app_search_dirs, discover_apps};
use desktop_organizer_core::config::{
    AppConfig, BlurMode, load_toml_or_default, save_toml_atomic,
};
use desktop_organizer_core::groups::{FenceGroup, GroupsFile};
use desktop_organizer_core::ipc::{IpcCommand, IpcListener, IpcResponse};
use desktop_organizer_core::launcher::{build_launch_plan, execute_launch_plan};
use desktop_organizer_core::monitors::MonitorsFile;
use desktop_organizer_core::paths::{ConfigPaths, HostOs, PathEnv, current_home_dir};
use desktop_organizer_core::state::{
    ConnectedMonitor, DesktopStateMachine, LayerShellCapability, NormalFenceSurface,
    OverlayBoardPlan, StateEvent, SurfacePlan,
};
use desktop_organizer_platform::watcher::ConfigWatcher;
use desktop_organizer_platform::{
    DesktopWindowBackend, SurfaceBounds, SurfaceVisualOptions, WindowRole, default_window_backend,
};
use desktop_organizer_theme::resolve::{ResolvedTheme, resolve_theme_with_config};
use desktop_organizer_theme::schema::{ThemePack, builtin_dark_theme, load_theme_packs};
use gpui::{
    ActivationPolicy, AnyWindowHandle, App, Bounds, QuitMode, Size, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, prelude::*, px,
};
use raw_window_handle::HasWindowHandle;

use crate::fence_view::FenceView;
use crate::manager_view::ManagerView;
use crate::overlay_board::OverlayBoardView;

pub const GNOME_WAYLAND_DEGRADED_BANNER: &str =
    "Desktop-pinned fences require the optional GNOME Shell extension on GNOME Wayland. Peek and Hidden hotkey overlays remain active.";

/// Headless-testable daemon controller coordinating config, themes, state machine,
/// IPC commands, and Manager fallback visibility.
pub struct DaemonController {
    paths: ConfigPaths,
    path_env: PathEnv,
    host_os: HostOs,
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
            path_env,
            host_os,
            state,
            themes,
            manager_open,
            quit_requested: false,
        }
    }

    pub fn paths(&self) -> &ConfigPaths {
        &self.paths
    }

    pub fn groups(&self) -> &GroupsFile {
        self.state.groups()
    }

    pub fn manager_open(&self) -> bool {
        self.manager_open
    }

    pub fn set_manager_open(&mut self, open: bool) {
        self.manager_open = open;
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
        resolve_theme_with_config(&active, &self.themes, self.state.config(), override_cfg)
            .unwrap_or_else(|_| {
                resolve_theme_with_config(
                    &builtin_dark_theme(),
                    &self.themes,
                    self.state.config(),
                    None,
                )
                .unwrap()
            })
    }

    pub fn resolved_themes_by_group(&self) -> BTreeMap<String, ResolvedTheme> {
        self.state
            .groups()
            .groups
            .iter()
            .map(|g| (g.id.clone(), self.resolved_theme_for_group(&g.id)))
            .collect()
    }

    pub fn update_single_group(&mut self, updated: FenceGroup) -> Result<SurfacePlan, String> {
        let mut next_groups = self.state.groups().clone();
        if let Some(slot) = next_groups.groups.iter_mut().find(|g| g.id == updated.id) {
            *slot = updated;
        } else {
            next_groups.groups.push(updated);
        }
        save_toml_atomic(&self.paths.groups_file, &next_groups).map_err(|e| e.to_string())?;
        Ok(self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: next_groups,
            monitors: self.state.monitors().clone(),
        }))
    }

    pub fn replace_all_groups(&mut self, groups: Vec<FenceGroup>) -> Result<SurfacePlan, String> {
        let next_groups = GroupsFile { groups };
        save_toml_atomic(&self.paths.groups_file, &next_groups).map_err(|e| e.to_string())?;
        Ok(self.state.apply(StateEvent::ConfigReloaded {
            config: self.state.config().clone(),
            groups: next_groups,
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
            IpcCommand::ToggleRollUp { id } => {
                let plan = self.state.apply(StateEvent::ToggleRollUp { group_id: id });
                let _ = save_toml_atomic(&self.paths.monitors_file, self.state.monitors());
                plan
            }
            IpcCommand::OpenManager => {
                self.manager_open = true;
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
                let groups: GroupsFile = match load_toml_or_default(&next_paths.groups_file) {
                    Ok(g) => g,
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
                self.paths = next_paths;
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

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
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
        // Use borderless WindowKind::Normal (GPUIWindow) rather than WindowKind::PopUp
        // (GPUIPanel) because gpui 0.3.0's GPUIPanel::close leaves NSPanels onscreen in
        // WindowServer; `MacOsWindowBackend::configure_surface` elevates this window to
        // NSFloatingWindowLevel + CanJoinAllSpaces | FullScreenAuxiliary under Accessory policy.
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

enum RuntimeMessage {
    Ipc {
        cmd: IpcCommand,
        reply: mpsc::Sender<IpcResponse>,
    },
    Event(StateEvent),
    GroupUpdated(FenceGroup),
    AllGroupsReplaced(Vec<FenceGroup>),
}

#[derive(Default)]
struct SurfaceHandles {
    normal: HashMap<String, AnyWindowHandle>,
    overlay: Option<(OverlayBoardPlan, AnyWindowHandle)>,
    manager: Option<AnyWindowHandle>,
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
    let (plan, groups, default_theme, per_group_themes, manager_open, active_theme_name, banner) = {
        let ctrl = controller.lock().unwrap();
        let active_pack = ctrl.active_theme_pack();
        let default_theme = resolve_theme_with_config(
            &active_pack,
            &ctrl.themes,
            ctrl.state.config(),
            None,
        )
        .unwrap_or_else(|_| {
            resolve_theme_with_config(
                &builtin_dark_theme(),
                &ctrl.themes,
                ctrl.state.config(),
                None,
            )
            .unwrap()
        });
        (
            ctrl.current_plan(),
            ctrl.groups().groups.clone(),
            default_theme,
            ctrl.resolved_themes_by_group(),
            ctrl.manager_open(),
            active_pack.name,
            ctrl.gnome_pinning_banner().map(ToString::to_string),
        )
    };

    // 1. Reconcile Normal desktop fence windows.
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
            .filter_map(|id| h.normal.remove(&id))
            .collect()
    };
    for win in stale_normals {
        close_window_handle(win, backend.as_ref().as_ref(), cx);
    }

    for surface in &plan.normal_surfaces {
        if handles.lock().unwrap().normal.contains_key(&surface.group_id) {
            continue;
        }
        let Some(group) = groups.iter().find(|g| g.id == surface.group_id).cloned() else {
            continue;
        };
        let theme = per_group_themes
            .get(&group.id)
            .cloned()
            .unwrap_or_else(|| default_theme.clone());
        let opts = normal_fence_window_options(surface, &theme);
        let visual = SurfaceVisualOptions {
            opacity: theme.opacity,
            blur_mode: theme.blur_mode,
            bounds: Some(SurfaceBounds {
                x: surface.geometry.x,
                y: surface.geometry.y,
                width: surface.geometry.width,
                height: surface.geometry.height,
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
        let backend_ref = Arc::clone(backend);
        let gid = group.id.clone();
        let handles_ref = Arc::clone(handles);
        let tx_degrade = tx.clone();

        let open_task = cx.open_window(opts, move |window, cx| {
            if let Ok(raw) = HasWindowHandle::window_handle(window) {
                let _ = backend_ref.configure_surface(raw.as_raw(), WindowRole::NormalDesktop, visual);
            }
            cx.new(|cx| FenceView::new(group, theme, known, Some(on_launch), Some(on_group_changed), cx))
        });

        cx.spawn(async move |_cx| {
            match open_task.await {
                Ok(win_handle) => {
                    handles_ref.lock().unwrap().normal.insert(gid, win_handle.into());
                }
                Err(err) => {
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
            }
        })
        .detach();
    }

    // 2. Reconcile unified Peek / Hidden overlay board (unmapped immediately when None).
    let needs_overlay_replace = {
        let h = handles.lock().unwrap();
        match (&plan.overlay_board, &h.overlay) {
            (None, None) => false,
            (Some(want), Some((cur, _))) => want != cur,
            _ => true,
        }
    };
    if needs_overlay_replace {
        if let Some((_, old_handle)) = handles.lock().unwrap().overlay.take() {
            close_window_handle(old_handle, backend.as_ref().as_ref(), cx);
        }
        if let Some(board_plan) = plan.overlay_board.clone() {
            let visual = SurfaceVisualOptions {
                opacity: default_theme.opacity,
                blur_mode: default_theme.blur_mode,
                bounds: None,
            };
            let opts = overlay_board_window_options(&default_theme, plan.desktop_pinning_degraded);
            let all_groups = groups.clone();
            let per_themes = per_group_themes.clone();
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
            let plan_for_open = board_plan.clone();
            let open_task = cx.open_window(opts, move |window, cx| {
                // Register overlay handle synchronously as soon as the window is constructed
                // so rapid transitions never lose track of a mapped overlay surface.
                handles_for_open
                    .lock()
                    .unwrap()
                    .overlay = Some((plan_for_open, gpui::Window::window_handle(window)));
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

    // 3. Reconcile Manager window.
    if manager_open && handles.lock().unwrap().manager.is_none() {
        let mgr_groups = groups;
        let mgr_catalog = (**catalog).clone();
        let tx_mgr = tx.clone();
        let on_updated = Arc::new(move |updated: &[FenceGroup]| {
            let _ = tx_mgr.send(RuntimeMessage::AllGroupsReplaced(updated.to_vec()));
        });
        let handles_ref = Arc::clone(handles);
        let open_task = cx.open_window(manager_window_options(), move |_window, cx| {
            cx.new(|_| {
                ManagerView::new(
                    mgr_groups,
                    mgr_catalog,
                    active_theme_name,
                    banner,
                    Some(on_updated),
                )
            })
        });
        cx.spawn(async move |_cx| {
            if let Ok(win_handle) = open_task.await {
                handles_ref.lock().unwrap().manager = Some(win_handle.into());
            }
        })
        .detach();
    }
}

/// Boot the live GPUI daemon process, spawn IPC + ConfigWatcher bridges, and reconcile surfaces.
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
    let watch_roots = vec![paths.root.clone(), paths.device_dir.clone(), paths.themes_dir.clone()];

    let controller = Arc::new(Mutex::new(DaemonController::new(
        paths, config, groups, monitors, themes, connected, capability,
    )));
    let handles = Arc::new(Mutex::new(SurfaceHandles::default()));

    let (tx, rx) = mpsc::channel::<RuntimeMessage>();
    let rx = Arc::new(Mutex::new(rx));

    // IPC listener thread forwards commands to GPUI main loop and awaits exact response.
    let tx_ipc = tx.clone();
    thread::spawn(move || {
        // Hold `ipc_listener` for daemon lifetime so Drop unlinks the socket on clean quit.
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
    if let Ok(watcher) = ConfigWatcher::start(watch_roots, Duration::from_millis(250)) {
        let tx_watch = tx.clone();
        thread::spawn(move || {
            while watcher.recv_timeout(Duration::from_secs(60)).is_some() {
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

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
        // Use GPUI's native Accessory activation policy (LSUIElement on macOS) so Cocoa's
        // GPUIApplication subclass is never bypassed.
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

                let should_quit = cx
                    .update(|cx| {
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
