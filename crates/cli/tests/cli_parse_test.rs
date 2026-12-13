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
        parse_cli_args(&args(&["toggle-rollup", "dev"])).unwrap(),
        IpcCommand::ToggleRollUp { id: "dev".into() }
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
    assert!(parse_cli_args(&args(&["unknown"])).is_err());
    assert!(parse_cli_args(&args(&[])).is_err());
}
