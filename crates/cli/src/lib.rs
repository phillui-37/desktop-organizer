use desktop_organizer_core::ipc::IpcCommand;

pub const USAGE: &str = "Usage: desktop-organizer <toggle-peek|toggle-hidden-all|toggle-group <id>|toggle-desktop|toggle-rollup <id>|open-manager|reload|quit>";

pub fn parse_cli_args(args: &[String]) -> Result<IpcCommand, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Err(USAGE.to_string());
    };
    match first {
        "toggle-peek" => Ok(IpcCommand::TogglePeek),
        "toggle-hidden-all" => Ok(IpcCommand::ToggleHiddenAll),
        "toggle-group" => {
            let Some(id) = args.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                return Err("toggle-group requires a <group_id> argument".to_string());
            };
            Ok(IpcCommand::ToggleGroup { id: id.to_string() })
        }
        "toggle-desktop" => Ok(IpcCommand::ToggleDesktop),
        "toggle-rollup" => {
            let Some(id) = args.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                return Err("toggle-rollup requires a <group_id> argument".to_string());
            };
            Ok(IpcCommand::ToggleRollUp { id: id.to_string() })
        }
        "open-manager" => Ok(IpcCommand::OpenManager),
        "reload" => Ok(IpcCommand::ReloadConfig),
        "quit" => Ok(IpcCommand::Quit),
        other => Err(format!("unknown command '{other}'\n{USAGE}")),
    }
}
