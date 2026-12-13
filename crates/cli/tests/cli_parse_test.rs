use desktop_organizer_cli::parse_cli_args;
use desktop_organizer_core::ipc::IpcCommand;

fn args(slice: &[&str]) -> Vec<String> {
    slice.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn cli_parses_all_subcommands_and_rejects_missing_group_id() {
    assert_eq!(parse_cli_args(&args(&["toggle-peek"])).unwrap(), IpcCommand::TogglePeek);
    assert_eq!(
        parse_cli_args(&args(&["toggle-hidden-all"])).unwrap(),
        IpcCommand::ToggleHiddenAll
    );
    assert_eq!(
        parse_cli_args(&args(&["toggle-group", "vault"])).unwrap(),
        IpcCommand::ToggleGroup { id: "vault".into() }
    );
    assert_eq!(
        parse_cli_args(&args(&["toggle-desktop"])).unwrap(),
        IpcCommand::ToggleDesktop
    );
    assert_eq!(
        parse_cli_args(&args(&["next-page"])).unwrap(),
        IpcCommand::NextPage
    );
    assert_eq!(
        parse_cli_args(&args(&["prev-page"])).unwrap(),
        IpcCommand::PrevPage
    );
    assert_eq!(
        parse_cli_args(&args(&["switch-page", "2"])).unwrap(),
        IpcCommand::SwitchPage { page: 2 }
    );
    assert_eq!(
        parse_cli_args(&args(&["move-to-page", "dev", "1"])).unwrap(),
        IpcCommand::MoveToPage {
            id: "dev".into(),
            page: 1,
        }
    );
    assert_eq!(
        parse_cli_args(&args(&["toggle-rollup", "dev"])).unwrap(),
        IpcCommand::ToggleRollUp { id: "dev".into() }
    );
    assert_eq!(
        parse_cli_args(&args(&["move-resize", "dev", "120", "80", "400", "320"])).unwrap(),
        IpcCommand::MoveResize {
            id: "dev".into(),
            x: 120,
            y: 80,
            width: 400,
            height: 320,
        }
    );
    assert_eq!(
        parse_cli_args(&args(&["open-manager"])).unwrap(),
        IpcCommand::OpenManager
    );
    assert_eq!(
        parse_cli_args(&args(&["reload"])).unwrap(),
        IpcCommand::ReloadConfig
    );
    assert_eq!(parse_cli_args(&args(&["quit"])).unwrap(), IpcCommand::Quit);

    assert!(parse_cli_args(&args(&["toggle-group"])).is_err());
    assert!(parse_cli_args(&args(&["toggle-rollup"])).is_err());
    assert!(parse_cli_args(&args(&["move-resize", "dev", "10"])).is_err());
    assert!(parse_cli_args(&args(&["unknown"])).is_err());
    assert!(parse_cli_args(&args(&[])).is_err());
}
