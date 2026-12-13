use desktop_organizer_core::config::{AppConfig, HotkeyConfig};
use desktop_organizer_core::groups::{FenceGroup, GroupVisibility, GroupsFile};
use desktop_organizer_core::ipc::IpcCommand;
use desktop_organizer_platform::hotkeys::{
    HotkeyCode, HotkeyModifiers, collect_hotkey_bindings, parse_accelerator,
};

#[test]
fn accelerator_parser_handles_modifiers_keys_and_rejects_invalid() {
    let parsed = parse_accelerator("Ctrl+Alt+v").unwrap();
    assert_eq!(
        parsed.modifiers,
        HotkeyModifiers {
            ctrl: true,
            alt: true,
            shift: false,
            super_key: false,
        }
    );
    assert_eq!(parsed.key, HotkeyCode::Letter('V'));

    let mac = parse_accelerator("Cmd+Shift+Space").unwrap();
    assert!(mac.modifiers.super_key && mac.modifiers.shift);
    assert_eq!(mac.key, HotkeyCode::Space);

    let fn_key = parse_accelerator("F9").unwrap();
    assert_eq!(fn_key.key, HotkeyCode::Function(9));

    assert_eq!(parse_accelerator("Ctrl+Alt+Left").unwrap().key, HotkeyCode::Left);
    assert_eq!(parse_accelerator("Ctrl+Alt+Right").unwrap().key, HotkeyCode::Right);
    assert_eq!(parse_accelerator("Super+PageDown").unwrap().key, HotkeyCode::PageDown);

    assert!(parse_accelerator("").is_err());
    assert!(parse_accelerator("a").is_err()); // bare letter disallowed
    assert!(parse_accelerator("Ctrl+Alt").is_err()); // missing key
    assert!(parse_accelerator("Ctrl+A+B").is_err()); // duplicate key
    assert!(parse_accelerator("Ctrl+F99").is_err());
}

#[test]
fn collect_hotkey_bindings_gathers_global_and_per_group_hotkeys() {
    let cfg = AppConfig {
        hotkeys: HotkeyConfig {
            peek: Some("Super+Space".into()),
            toggle_hidden_all: Some("Ctrl+Alt+H".into()),
            toggle_desktop: Some("Ctrl+Alt+D".into()),
            quick_add: None,
            prev_page: Some("Ctrl+Alt+1".into()),
            next_page: Some("Ctrl+Alt+2".into()),
        },
        ..AppConfig::default()
    };
    let groups = GroupsFile {
        groups: vec![FenceGroup {
            id: "vault".into(),
            title: "Vault".into(),
            visibility: GroupVisibility::Hidden,
            hotkey: Some("Ctrl+Alt+V".into()),
            dismiss_on_launch: None,
            theme_override: None,
            items: vec![],
        }],
    };
    let bindings = collect_hotkey_bindings(&cfg, &groups);
    assert_eq!(
        bindings,
        vec![
            ("Super+Space".into(), IpcCommand::TogglePeek),
            ("Ctrl+Alt+H".into(), IpcCommand::ToggleHiddenAll),
            ("Ctrl+Alt+D".into(), IpcCommand::ToggleDesktop),
            ("Ctrl+Alt+1".into(), IpcCommand::PrevPage),
            ("Ctrl+Alt+2".into(), IpcCommand::NextPage),
            (
                "Ctrl+Alt+V".into(),
                IpcCommand::ToggleGroup { id: "vault".into() }
            ),
        ]
    );
}
