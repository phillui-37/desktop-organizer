use desktop_organizer_core::ipc::IpcCommand;

pub const USAGE: &str = "Usage: desktop-organizer <toggle-peek|toggle-hidden-all|toggle-group <id>|toggle-desktop|next-page|prev-page|switch-page <n>|move-to-page <id> <n>|toggle-rollup <id>|move-resize <id> <x> <y> <width> <height>|open-manager|reload|quit>";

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
        "next-page" => Ok(IpcCommand::NextPage),
        "prev-page" => Ok(IpcCommand::PrevPage),
        "switch-page" => {
            let Some(raw) = args.get(1) else {
                return Err("switch-page requires a <page> index (0-based)".to_string());
            };
            let page: u32 = raw
                .parse()
                .map_err(|_| format!("invalid page index '{raw}'"))?;
            Ok(IpcCommand::SwitchPage { page })
        }
        "move-to-page" => {
            if args.len() < 3 {
                return Err("move-to-page requires <group_id> <page>".to_string());
            }
            let id = args[1].trim();
            if id.is_empty() {
                return Err("move-to-page requires a non-empty <group_id>".to_string());
            }
            let page: u32 = args[2]
                .parse()
                .map_err(|_| format!("invalid page index '{}'", args[2]))?;
            Ok(IpcCommand::MoveToPage {
                id: id.to_string(),
                page,
            })
        }
        "toggle-rollup" => {
            let Some(id) = args.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                return Err("toggle-rollup requires a <group_id> argument".to_string());
            };
            Ok(IpcCommand::ToggleRollUp { id: id.to_string() })
        }
        "move-resize" => {
            if args.len() < 6 {
                return Err(
                    "move-resize requires <group_id> <x> <y> <width> <height>".to_string(),
                );
            }
            let id = args[1].trim();
            if id.is_empty() {
                return Err("move-resize requires a non-empty <group_id>".to_string());
            }
            let x: i32 = args[2]
                .parse()
                .map_err(|_| format!("invalid x coordinate '{}'", args[2]))?;
            let y: i32 = args[3]
                .parse()
                .map_err(|_| format!("invalid y coordinate '{}'", args[3]))?;
            let width: u32 = args[4]
                .parse()
                .map_err(|_| format!("invalid width '{}'", args[4]))?;
            let height: u32 = args[5]
                .parse()
                .map_err(|_| format!("invalid height '{}'", args[5]))?;
            Ok(IpcCommand::MoveResize {
                id: id.to_string(),
                x,
                y,
                width,
                height,
            })
        }
        "open-manager" => Ok(IpcCommand::OpenManager),
        "reload" => Ok(IpcCommand::ReloadConfig),
        "quit" => Ok(IpcCommand::Quit),
        other => Err(format!("unknown command '{other}'\n{USAGE}")),
    }
}
