use std::fs;
use std::time::Duration;

use desktop_organizer_core::ipc::IpcCommand;
use desktop_organizer_core::state::LayerShellCapability;
use desktop_organizer_platform::stub::{StubHotkeyBackend, StubWindowBackend};
use desktop_organizer_platform::watcher::ConfigWatcher;
use desktop_organizer_platform::{
    HotkeyBackend, LayerShellProbeError, classify_layer_shell_probe,
};
use tempfile::tempdir;

#[test]
fn wayland_layer_shell_not_supported_maps_to_gnome_fallback() {
    assert_eq!(
        classify_layer_shell_probe(Err(LayerShellProbeError::NotSupported)),
        LayerShellCapability::UnsupportedGnomeFallback
    );
    assert_eq!(
        classify_layer_shell_probe(Ok(())),
        LayerShellCapability::Supported
    );
}

#[test]
fn config_watcher_debounces_burst_edits_into_single_reload_event() {
    let dir = tempdir().unwrap();
    let groups_file = dir.path().join("groups.toml");
    fs::write(&groups_file, "groups = []\n").unwrap();

    let watcher = ConfigWatcher::start(vec![dir.path().to_path_buf()], Duration::from_millis(120))
        .expect("watcher should start");

    for i in 0..3 {
        fs::write(&groups_file, format!("# edit {i}\ngroups = []\n")).unwrap();
        std::thread::sleep(Duration::from_millis(15));
    }

    let first = watcher
        .recv_timeout(Duration::from_millis(900))
        .expect("should receive debounced reload event");
    assert!(first);

    // Burst should collapse into a single event rather than 3 separate events.
    assert!(
        watcher.recv_timeout(Duration::from_millis(220)).is_none(),
        "unexpected duplicate reload event after debounce"
    );
}

#[test]
fn stub_hotkey_backend_records_registrations_and_reports_invalid_binding_without_panicking() {
    let mut backend = StubHotkeyBackend::default();
    let results = backend.register_hotkeys(vec![
        ("Super+Space".into(), IpcCommand::TogglePeek),
        ("".into(), IpcCommand::ToggleHiddenAll),
        ("Ctrl+Alt+V".into(), IpcCommand::ToggleGroup { id: "vault".into() }),
    ]);

    assert_eq!(results.len(), 3);
    assert!(results[0].registered);
    assert!(!results[1].registered);
    assert!(results[1].error.is_some());
    assert!(results[2].registered);
    assert_eq!(backend.registered().len(), 2);

    let win = StubWindowBackend::with_capability(LayerShellCapability::UnsupportedGnomeFallback);
    assert_eq!(
        desktop_organizer_platform::DesktopWindowBackend::layer_shell_capability(&win),
        LayerShellCapability::UnsupportedGnomeFallback
    );
}
