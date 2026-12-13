//! Cross-platform global hotkey accelerator parser and native OS hotkey registration.
//!
//! - Linux X11: grabs keys on the root window via `x11rb` across NumLock/CapsLock masks,
//!   reaping grabs cleanly on `Drop`.
//! - macOS: registers system hotkeys via Carbon `HIToolbox` (`RegisterEventHotKey`) on the
//!   main run loop without requiring Accessibility / Input Monitoring permissions.
//! - Linux Wayland: validates bindings and reports Wayland compositor/CLI fallback cleanly.

use std::sync::Arc;

use desktop_organizer_core::config::AppConfig;
use desktop_organizer_core::groups::GroupsFile;
use desktop_organizer_core::ipc::IpcCommand;

use crate::HotkeyRegistrationResult;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct HotkeyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl HotkeyModifiers {
    pub fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.super_key
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyCode {
    Letter(char),
    Digit(u8),
    Function(u8),
    Space,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParsedHotkey {
    pub modifiers: HotkeyModifiers,
    pub key: HotkeyCode,
}

/// Strictly parse an accelerator string such as `"Ctrl+Alt+V"`, `"Super+Shift+Space"`,
/// or `"F9"`. Rejects unknown tokens, duplicate keys, and bare non-function keys.
pub fn parse_accelerator(spec: &str) -> Result<ParsedHotkey, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("empty hotkey accelerator".into());
    }

    let mut modifiers = HotkeyModifiers::default();
    let mut key: Option<HotkeyCode> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(format!("malformed hotkey accelerator '{spec}'"));
        }
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers.ctrl = true,
            "alt" | "option" | "opt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "super" | "cmd" | "command" | "meta" | "win" => modifiers.super_key = true,
            other => {
                if key.is_some() {
                    return Err(format!("multiple primary keys in accelerator '{spec}'"));
                }
                let parsed = match other {
                    "space" => HotkeyCode::Space,
                    "tab" => HotkeyCode::Tab,
                    "esc" | "escape" => HotkeyCode::Escape,
                    "left" | "arrowleft" => HotkeyCode::Left,
                    "right" | "arrowright" => HotkeyCode::Right,
                    "up" | "arrowup" => HotkeyCode::Up,
                    "down" | "arrowdown" => HotkeyCode::Down,
                    "pageup" | "pgup" => HotkeyCode::PageUp,
                    "pagedown" | "pgdn" => HotkeyCode::PageDown,
                    s if s.len() == 1 => {
                        let ch = s.chars().next().unwrap();
                        if ch.is_ascii_alphabetic() {
                            HotkeyCode::Letter(ch.to_ascii_uppercase())
                        } else if ch.is_ascii_digit() {
                            HotkeyCode::Digit((ch as u8) - b'0')
                        } else {
                            return Err(format!("unsupported key '{part}' in '{spec}'"));
                        }
                    }
                    s if s.starts_with('f') && s.len() <= 3 => {
                        let num: u8 = s[1..]
                            .parse()
                            .map_err(|_| format!("unsupported key '{part}' in '{spec}'"))?;
                        if (1..=12).contains(&num) {
                            HotkeyCode::Function(num)
                        } else {
                            return Err(format!("function key out of range '{part}' in '{spec}'"));
                        }
                    }
                    _ => return Err(format!("unknown key token '{part}' in '{spec}'")),
                };
                key = Some(parsed);
            }
        }
    }

    let Some(key) = key else {
        return Err(format!("accelerator '{spec}' is missing a primary key"));
    };

    if !modifiers.any() && !matches!(key, HotkeyCode::Function(_)) {
        return Err(format!(
            "accelerator '{spec}' requires at least one modifier (Ctrl/Alt/Shift/Super)"
        ));
    }

    Ok(ParsedHotkey { modifiers, key })
}

/// Collect all configured global hotkeys from `config.toml` and `groups.toml`.
pub fn collect_hotkey_bindings(
    config: &AppConfig,
    groups: &GroupsFile,
) -> Vec<(String, IpcCommand)> {
    let mut out = Vec::new();
    let mut push_opt = |opt: &Option<String>, cmd: IpcCommand| {
        if let Some(acc) = opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out.push((acc.to_string(), cmd));
        }
    };
    push_opt(&config.hotkeys.peek, IpcCommand::TogglePeek);
    push_opt(
        &config.hotkeys.toggle_hidden_all,
        IpcCommand::ToggleHiddenAll,
    );
    push_opt(&config.hotkeys.toggle_desktop, IpcCommand::ToggleDesktop);
    push_opt(&config.hotkeys.prev_page, IpcCommand::PrevPage);
    push_opt(&config.hotkeys.next_page, IpcCommand::NextPage);
    for group in &groups.groups {
        push_opt(
            &group.hotkey,
            IpcCommand::ToggleGroup {
                id: group.id.clone(),
            },
        );
    }
    out
}

/// Handle holding active OS global hotkey registrations; dropping cleanly unregisters all grabs.
pub struct HotkeyRuntime {
    #[cfg(target_os = "linux")]
    x11_stop: Option<Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(target_os = "linux")]
    x11_thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "windows")]
    win_stop: Option<Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(target_os = "windows")]
    win_thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "macos")]
    _macos_guard: Option<macos_carbon::CarbonHotkeyGuard>,
}

impl Default for HotkeyRuntime {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            x11_stop: None,
            #[cfg(target_os = "linux")]
            x11_thread: None,
            #[cfg(target_os = "windows")]
            win_stop: None,
            #[cfg(target_os = "windows")]
            win_thread: None,
            #[cfg(target_os = "macos")]
            _macos_guard: None,
        }
    }
}

impl Drop for HotkeyRuntime {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if let Some(ref stop) = self.x11_stop {
                stop.store(true, std::sync::atomic::Ordering::Release);
            }
            if let Some(handle) = self.x11_thread.take() {
                let _ = handle.join();
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(ref stop) = self.win_stop {
                stop.store(true, std::sync::atomic::Ordering::Release);
            }
            if let Some(handle) = self.win_thread.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Parse and register global hotkeys on the active OS/display backend.
/// Must be called on the main thread on macOS.
pub fn start_hotkey_listener(
    bindings: Vec<(String, IpcCommand)>,
    on_trigger: Arc<dyn Fn(IpcCommand) + Send + Sync>,
) -> (Vec<HotkeyRegistrationResult>, HotkeyRuntime) {
    let mut results = Vec::with_capacity(bindings.len());
    let mut valid: Vec<(String, ParsedHotkey, IpcCommand)> = Vec::new();

    for (acc, cmd) in bindings {
        match parse_accelerator(&acc) {
            Ok(parsed) => valid.push((acc, parsed, cmd)),
            Err(err) => results.push(HotkeyRegistrationResult {
                accelerator: acc,
                command: cmd,
                registered: false,
                error: Some(err),
            }),
        }
    }

    if valid.is_empty() {
        return (results, HotkeyRuntime::default());
    }

    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some() {
            let (x11_results, stop, thread) = linux_x11_hotkeys::start(valid, on_trigger);
            results.extend(x11_results);
            return (
                results,
                HotkeyRuntime {
                    x11_stop: stop,
                    x11_thread: thread,
                },
            );
        }
        for (acc, _, cmd) in valid {
            results.push(HotkeyRegistrationResult {
                accelerator: acc,
                command: cmd,
                registered: false,
                error: Some(
                    "Wayland compositor shortcuts: bind `desktop-organizer <cmd>` in compositor settings"
                        .into(),
                ),
            });
        }
        return (results, HotkeyRuntime::default());
    }

    #[cfg(target_os = "macos")]
    {
        let (mac_results, guard) = macos_carbon::start(valid, on_trigger);
        results.extend(mac_results);
        return (results, HotkeyRuntime { _macos_guard: guard });
    }

    #[cfg(target_os = "windows")]
    {
        let (win_results, stop, thread) = windows_hotkeys::start(valid, on_trigger);
        results.extend(win_results);
        return (
            results,
            HotkeyRuntime {
                win_stop: stop,
                win_thread: thread,
            },
        );
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = on_trigger;
        for (acc, _, cmd) in valid {
            results.push(HotkeyRegistrationResult {
                accelerator: acc,
                command: cmd,
                registered: true,
                error: None,
            });
        }
        (results, HotkeyRuntime::default())
    }
}

#[cfg(target_os = "linux")]
mod linux_x11_hotkeys {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use desktop_organizer_core::ipc::IpcCommand;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};

    use super::{HotkeyCode, HotkeyModifiers, ParsedHotkey};
    use crate::HotkeyRegistrationResult;

    fn to_keysym(code: HotkeyCode) -> u32 {
        match code {
            HotkeyCode::Letter(c) => (c.to_ascii_lowercase()) as u32,
            HotkeyCode::Digit(d) => (b'0' + d) as u32,
            HotkeyCode::Function(n) => 0xffbe + (n as u32 - 1),
            HotkeyCode::Space => 0x0020,
            HotkeyCode::Tab => 0xff09,
            HotkeyCode::Escape => 0xff1b,
            HotkeyCode::Left => 0xff51,
            HotkeyCode::Up => 0xff52,
            HotkeyCode::Right => 0xff53,
            HotkeyCode::Down => 0xff54,
            HotkeyCode::PageUp => 0xff55,
            HotkeyCode::PageDown => 0xff56,
        }
    }

    fn to_modmask(m: HotkeyModifiers) -> u16 {
        let mut mask = 0u16;
        if m.shift {
            mask |= u16::from(ModMask::SHIFT);
        }
        if m.ctrl {
            mask |= u16::from(ModMask::CONTROL);
        }
        if m.alt {
            mask |= u16::from(ModMask::M1);
        }
        if m.super_key {
            mask |= u16::from(ModMask::M4);
        }
        mask
    }

    pub fn start(
        valid: Vec<(String, ParsedHotkey, IpcCommand)>,
        on_trigger: Arc<dyn Fn(IpcCommand) + Send + Sync>,
    ) -> (
        Vec<HotkeyRegistrationResult>,
        Option<Arc<AtomicBool>>,
        Option<thread::JoinHandle<()>>,
    ) {
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            let results = valid
                .into_iter()
                .map(|(acc, _, cmd)| HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("failed to connect to X11 display".into()),
                })
                .collect();
            return (results, None, None);
        };

        let setup = conn.setup();
        let root = setup.roots[screen_num].root;
        let min_kc = setup.min_keycode;
        let max_kc = setup.max_keycode;
        let Some(mapping) = conn
            .get_keyboard_mapping(min_kc, max_kc.saturating_sub(min_kc).saturating_add(1))
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            let results = valid
                .into_iter()
                .map(|(acc, _, cmd)| HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("failed to query X11 keyboard mapping".into()),
                })
                .collect();
            return (results, None, None);
        };

        let syms_per_kc = mapping.keysyms_per_keycode.max(1) as usize;
        let find_keycode = |target_sym: u32| -> Option<u8> {
            for (idx, chunk) in mapping.keysyms.chunks(syms_per_kc).enumerate() {
                if chunk.first().copied() == Some(target_sym)
                    || chunk.get(1).copied() == Some(target_sym)
                {
                    return Some(min_kc.saturating_add(idx as u8));
                }
            }
            None
        };

        let lock_combos = [
            0u16,
            u16::from(ModMask::LOCK),
            u16::from(ModMask::M2),
            u16::from(ModMask::LOCK) | u16::from(ModMask::M2),
        ];

        let mut results = Vec::with_capacity(valid.len());
        let mut active: Vec<(u8, u16, IpcCommand)> = Vec::new();

        for (acc, parsed, cmd) in valid {
            let Some(kc) = find_keycode(to_keysym(parsed.key)) else {
                results.push(HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("key not present in current X11 keymap".into()),
                });
                continue;
            };
            let mask = to_modmask(parsed.modifiers);
            let mut grabbed_locks = Vec::with_capacity(lock_combos.len());
            let mut ok = true;
            for lock in lock_combos {
                let grabbed = conn
                    .grab_key(
                        false,
                        root,
                        ModMask::from(mask | lock),
                        kc,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )
                    .ok()
                    .and_then(|c| c.check().ok())
                    .is_some();
                if grabbed {
                    grabbed_locks.push(lock);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                active.push((kc, mask, cmd.clone()));
            } else {
                for lock in grabbed_locks {
                    let _ = conn.ungrab_key(kc, root, ModMask::from(mask | lock));
                }
            }
            results.push(HotkeyRegistrationResult {
                accelerator: acc,
                command: cmd,
                registered: ok,
                error: (!ok).then(|| "X11 grab_key failed (conflict or BadAccess)".into()),
            });
        }

        let _ = conn.flush();
        if active.is_empty() {
            return (results, None, None);
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let relevant_mask = u16::from(ModMask::SHIFT)
            | u16::from(ModMask::CONTROL)
            | u16::from(ModMask::M1)
            | u16::from(ModMask::M4);

        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::Acquire) {
                match conn.poll_for_event() {
                    Ok(Some(Event::KeyPress(ev))) => {
                        let state = u16::from(ev.state) & relevant_mask;
                        if let Some((_, _, cmd)) =
                            active.iter().find(|(kc, m, _)| *kc == ev.detail && *m == state)
                        {
                            on_trigger(cmd.clone());
                        }
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => thread::sleep(Duration::from_millis(25)),
                    Err(_) => break,
                }
            }
            for (kc, mask, _) in &active {
                for lock in lock_combos {
                    let _ = conn.ungrab_key(*kc, root, ModMask::from(*mask | lock));
                }
            }
            let _ = conn.flush();
        });

        (results, Some(stop), Some(handle))
    }
}

#[cfg(target_os = "macos")]
mod macos_carbon {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex, OnceLock};

    use desktop_organizer_core::ipc::IpcCommand;

    use super::{HotkeyCode, HotkeyModifiers, ParsedHotkey};
    use crate::HotkeyRegistrationResult;

    const SIGNATURE: u32 = u32::from_be_bytes(*b"DORG");
    const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
    const K_EVENT_PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
    const TYPE_EVENT_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");

    const EVENT_NOT_HANDLED_ERR: i32 = -9874;

    const CMD_KEY: u32 = 1 << 8;
    const SHIFT_KEY: u32 = 1 << 9;
    const OPTION_KEY: u32 = 1 << 11;
    const CONTROL_KEY: u32 = 1 << 12;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct EventTypeSpec {
        event_class: u32,
        event_kind: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct EventHotKeyID {
        signature: u32,
        id: u32,
    }

    type EventHandlerCallRef = *mut c_void;
    type EventRef = *mut c_void;
    type EventTargetRef = *mut c_void;
    type EventHandlerRef = *mut c_void;
    type EventHotKeyRef = *mut c_void;
    type OSStatus = i32;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> EventTargetRef;
        fn InstallEventHandler(
            in_target: EventTargetRef,
            in_handler: extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus,
            in_num_types: usize,
            in_list: *const EventTypeSpec,
            in_user_data: *mut c_void,
            out_ref: *mut EventHandlerRef,
        ) -> OSStatus;
        fn GetEventParameter(
            in_event: EventRef,
            in_name: u32,
            in_desired_type: u32,
            out_actual_type: *mut u32,
            in_buffer_size: usize,
            out_actual_size: *mut usize,
            out_data: *mut c_void,
        ) -> OSStatus;
        fn RegisterEventHotKey(
            in_hot_key_code: u32,
            in_hot_key_modifiers: u32,
            in_hot_key_id: EventHotKeyID,
            in_target: EventTargetRef,
            in_options: u32,
            out_ref: *mut EventHotKeyRef,
        ) -> OSStatus;
        fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> OSStatus;
    }

    struct DispatchState {
        commands: HashMap<u32, IpcCommand>,
        callback: Option<Arc<dyn Fn(IpcCommand) + Send + Sync>>,
        handler_installed: bool,
    }

    static DISPATCH: OnceLock<Mutex<DispatchState>> = OnceLock::new();

    fn dispatch_lock() -> &'static Mutex<DispatchState> {
        DISPATCH.get_or_init(|| {
            Mutex::new(DispatchState {
                commands: HashMap::new(),
                callback: None,
                handler_installed: false,
            })
        })
    }

    extern "C" fn hotkey_handler(
        _next: EventHandlerCallRef,
        event: EventRef,
        _user_data: *mut c_void,
    ) -> OSStatus {
        let mut hk_id = EventHotKeyID::default();
        let status = unsafe {
            GetEventParameter(
                event,
                K_EVENT_PARAM_DIRECT_OBJECT,
                TYPE_EVENT_HOT_KEY_ID,
                std::ptr::null_mut(),
                std::mem::size_of::<EventHotKeyID>(),
                std::ptr::null_mut(),
                (&mut hk_id as *mut EventHotKeyID).cast::<c_void>(),
            )
        };
        if status == 0 && hk_id.signature == SIGNATURE {
            let hit = dispatch_lock().lock().ok().and_then(|st| {
                let cmd = st.commands.get(&hk_id.id)?.clone();
                let cb = st.callback.clone()?;
                Some((cmd, cb))
            });
            if let Some((cmd, cb)) = hit {
                cb(cmd);
                return 0;
            }
        }
        EVENT_NOT_HANDLED_ERR
    }

    fn to_carbon_keycode(code: HotkeyCode) -> Option<u32> {
        Some(match code {
            HotkeyCode::Letter('A') => 0x00,
            HotkeyCode::Letter('S') => 0x01,
            HotkeyCode::Letter('D') => 0x02,
            HotkeyCode::Letter('F') => 0x03,
            HotkeyCode::Letter('H') => 0x04,
            HotkeyCode::Letter('G') => 0x05,
            HotkeyCode::Letter('Z') => 0x06,
            HotkeyCode::Letter('X') => 0x07,
            HotkeyCode::Letter('C') => 0x08,
            HotkeyCode::Letter('V') => 0x09,
            HotkeyCode::Letter('B') => 0x0B,
            HotkeyCode::Letter('Q') => 0x0C,
            HotkeyCode::Letter('W') => 0x0D,
            HotkeyCode::Letter('E') => 0x0E,
            HotkeyCode::Letter('R') => 0x0F,
            HotkeyCode::Letter('Y') => 0x10,
            HotkeyCode::Letter('T') => 0x11,
            HotkeyCode::Letter('O') => 0x1F,
            HotkeyCode::Letter('U') => 0x20,
            HotkeyCode::Letter('I') => 0x22,
            HotkeyCode::Letter('P') => 0x23,
            HotkeyCode::Letter('L') => 0x25,
            HotkeyCode::Letter('J') => 0x26,
            HotkeyCode::Letter('K') => 0x28,
            HotkeyCode::Letter('N') => 0x2D,
            HotkeyCode::Letter('M') => 0x2E,
            HotkeyCode::Digit(1) => 0x12,
            HotkeyCode::Digit(2) => 0x13,
            HotkeyCode::Digit(3) => 0x14,
            HotkeyCode::Digit(4) => 0x15,
            HotkeyCode::Digit(6) => 0x16,
            HotkeyCode::Digit(5) => 0x17,
            HotkeyCode::Digit(9) => 0x19,
            HotkeyCode::Digit(7) => 0x1A,
            HotkeyCode::Digit(8) => 0x1C,
            HotkeyCode::Digit(0) => 0x1D,
            HotkeyCode::Space => 0x31,
            HotkeyCode::Tab => 0x30,
            HotkeyCode::Escape => 0x35,
            HotkeyCode::Left => 0x7B,
            HotkeyCode::Right => 0x7C,
            HotkeyCode::Down => 0x7D,
            HotkeyCode::Up => 0x7E,
            HotkeyCode::PageUp => 0x74,
            HotkeyCode::PageDown => 0x79,
            HotkeyCode::Function(1) => 0x7A,
            HotkeyCode::Function(2) => 0x78,
            HotkeyCode::Function(3) => 0x63,
            HotkeyCode::Function(4) => 0x76,
            HotkeyCode::Function(5) => 0x60,
            HotkeyCode::Function(6) => 0x61,
            HotkeyCode::Function(7) => 0x62,
            HotkeyCode::Function(8) => 0x64,
            HotkeyCode::Function(9) => 0x65,
            HotkeyCode::Function(10) => 0x6D,
            HotkeyCode::Function(11) => 0x67,
            HotkeyCode::Function(12) => 0x6F,
            _ => return None,
        })
    }

    fn to_carbon_mods(m: HotkeyModifiers) -> u32 {
        let mut out = 0u32;
        if m.ctrl {
            out |= CONTROL_KEY;
        }
        if m.alt {
            out |= OPTION_KEY;
        }
        if m.shift {
            out |= SHIFT_KEY;
        }
        if m.super_key {
            out |= CMD_KEY;
        }
        out
    }

    pub struct CarbonHotkeyGuard {
        refs: Vec<EventHotKeyRef>,
    }

    unsafe impl Send for CarbonHotkeyGuard {}

    impl Drop for CarbonHotkeyGuard {
        fn drop(&mut self) {
            if objc2::MainThreadMarker::new().is_some() {
                for r in self.refs.drain(..) {
                    if !r.is_null() {
                        unsafe {
                            let _ = UnregisterEventHotKey(r);
                        }
                    }
                }
            }
            if let Ok(mut st) = dispatch_lock().lock() {
                st.commands.clear();
            }
        }
    }

    pub fn start(
        valid: Vec<(String, ParsedHotkey, IpcCommand)>,
        on_trigger: Arc<dyn Fn(IpcCommand) + Send + Sync>,
    ) -> (Vec<HotkeyRegistrationResult>, Option<CarbonHotkeyGuard>) {
        if objc2::MainThreadMarker::new().is_none() {
            let results = valid
                .into_iter()
                .map(|(acc, _, cmd)| HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("macOS hotkeys require the main thread".into()),
                })
                .collect();
            return (results, None);
        }

        let target = unsafe { GetApplicationEventTarget() };
        if target.is_null() {
            let results = valid
                .into_iter()
                .map(|(acc, _, cmd)| HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("failed to acquire Carbon ApplicationEventTarget".into()),
                })
                .collect();
            return (results, None);
        }

        let handler_ok = {
            let mut st = dispatch_lock().lock().unwrap();
            st.callback = Some(on_trigger);
            st.commands.clear();
            if !st.handler_installed {
                let spec = EventTypeSpec {
                    event_class: K_EVENT_CLASS_KEYBOARD,
                    event_kind: K_EVENT_HOT_KEY_PRESSED,
                };
                let mut handler_ref: EventHandlerRef = std::ptr::null_mut();
                let status = unsafe {
                    InstallEventHandler(
                        target,
                        hotkey_handler,
                        1,
                        &spec,
                        std::ptr::null_mut(),
                        &mut handler_ref,
                    )
                };
                if status == 0 {
                    st.handler_installed = true;
                }
            }
            st.handler_installed
        };

        if !handler_ok {
            let results = valid
                .into_iter()
                .map(|(acc, _, cmd)| HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("InstallEventHandler failed for Carbon hotkeys".into()),
                })
                .collect();
            return (results, None);
        }

        let mut results = Vec::with_capacity(valid.len());
        let mut refs = Vec::new();
        for (idx, (acc, parsed, cmd)) in valid.into_iter().enumerate() {
            let id = (idx as u32) + 1;
            let Some(vk) = to_carbon_keycode(parsed.key) else {
                results.push(HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some("unsupported macOS virtual keycode".into()),
                });
                continue;
            };
            let mods = to_carbon_mods(parsed.modifiers);
            let mut hk_ref: EventHotKeyRef = std::ptr::null_mut();
            let status = unsafe {
                RegisterEventHotKey(
                    vk,
                    mods,
                    EventHotKeyID {
                        signature: SIGNATURE,
                        id,
                    },
                    target,
                    0,
                    &mut hk_ref,
                )
            };
            if status == 0 && !hk_ref.is_null() {
                refs.push(hk_ref);
                dispatch_lock().lock().unwrap().commands.insert(id, cmd.clone());
                results.push(HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: true,
                    error: None,
                });
            } else {
                results.push(HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: false,
                    error: Some(format!("RegisterEventHotKey failed (OSStatus {status})")),
                });
            }
        }

        (results, Some(CarbonHotkeyGuard { refs }))
    }
}

#[cfg(target_os = "windows")]
mod windows_hotkeys {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Duration;

    use desktop_organizer_core::ipc::IpcCommand;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
        VK_DOWN, VK_ESCAPE, VK_F1, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY};

    use super::{HotkeyCode, HotkeyModifiers, ParsedHotkey};
    use crate::HotkeyRegistrationResult;

    fn to_vk(code: HotkeyCode) -> u32 {
        match code {
            HotkeyCode::Letter(c) => (c.to_ascii_uppercase()) as u32,
            HotkeyCode::Digit(d) => (b'0' + d) as u32,
            HotkeyCode::Function(n) => (VK_F1 as u32) + (n as u32 - 1),
            HotkeyCode::Space => VK_SPACE as u32,
            HotkeyCode::Tab => VK_TAB as u32,
            HotkeyCode::Escape => VK_ESCAPE as u32,
            HotkeyCode::Left => VK_LEFT as u32,
            HotkeyCode::Right => VK_RIGHT as u32,
            HotkeyCode::Up => VK_UP as u32,
            HotkeyCode::Down => VK_DOWN as u32,
            HotkeyCode::PageUp => VK_PRIOR as u32,
            HotkeyCode::PageDown => VK_NEXT as u32,
        }
    }

    fn to_mods(m: HotkeyModifiers) -> u32 {
        let mut out = MOD_NOREPEAT;
        if m.ctrl {
            out |= MOD_CONTROL;
        }
        if m.alt {
            out |= MOD_ALT;
        }
        if m.shift {
            out |= MOD_SHIFT;
        }
        if m.super_key {
            out |= MOD_WIN;
        }
        out
    }

    pub fn start(
        valid: Vec<(String, ParsedHotkey, IpcCommand)>,
        on_trigger: Arc<dyn Fn(IpcCommand) + Send + Sync>,
    ) -> (
        Vec<HotkeyRegistrationResult>,
        Option<Arc<AtomicBool>>,
        Option<thread::JoinHandle<()>>,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let (init_tx, init_rx) = mpsc::sync_channel::<Vec<HotkeyRegistrationResult>>(1);

        let handle = thread::spawn(move || {
            let mut results = Vec::with_capacity(valid.len());
            let mut active: HashMap<i32, IpcCommand> = HashMap::new();

            for (idx, (acc, parsed, cmd)) in valid.into_iter().enumerate() {
                let id = (idx as i32) + 1;
                let ok = unsafe {
                    RegisterHotKey(
                        std::ptr::null_mut(),
                        id,
                        to_mods(parsed.modifiers),
                        to_vk(parsed.key),
                    )
                } != 0;
                if ok {
                    active.insert(id, cmd.clone());
                }
                results.push(HotkeyRegistrationResult {
                    accelerator: acc,
                    command: cmd,
                    registered: ok,
                    error: (!ok).then(|| "Win32 RegisterHotKey failed (key conflict)".into()),
                });
            }

            let _ = init_tx.send(results);
            if active.is_empty() {
                return;
            }

            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while !stop_thread.load(Ordering::Acquire) {
                let mut had_msg = false;
                while unsafe {
                    PeekMessageW(&mut msg, std::ptr::null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
                } != 0
                {
                    had_msg = true;
                    let id = msg.wParam as i32;
                    if let Some(cmd) = active.get(&id) {
                        on_trigger(cmd.clone());
                    }
                }
                if !had_msg {
                    thread::sleep(Duration::from_millis(20));
                }
            }

            for id in active.keys() {
                unsafe {
                    let _ = UnregisterHotKey(std::ptr::null_mut(), *id);
                }
            }
        });

        let results = init_rx.recv().unwrap_or_default();
        (results, Some(stop), Some(handle))
    }
}
