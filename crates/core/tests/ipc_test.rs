#[cfg(not(unix))]
use std::fs;
use std::thread;

use desktop_organizer_core::ipc::{
    BindOutcome, IpcCommand, IpcResponse, bind_single_instance, send_command,
};
use tempfile::tempdir;

#[test]
fn ipc_roundtrip_all_commands_over_local_socket() {
    let dir = tempdir().unwrap();
    let sock = dir.path().join("do.sock");

    let BindOutcome::Bound(listener) = bind_single_instance(&sock).unwrap() else {
        panic!("expected fresh bind");
    };

    let server = thread::spawn(move || {
        let mut received = Vec::new();
        for _ in 0..5 {
            let cmd = listener
                .accept_one(|cmd| match cmd {
                    IpcCommand::Ping => IpcResponse::Pong,
                    _ => IpcResponse::Ok,
                })
                .unwrap();
            received.push(cmd);
        }
        received
    });

    assert_eq!(send_command(&sock, &IpcCommand::Ping).unwrap(), IpcResponse::Pong);
    assert_eq!(send_command(&sock, &IpcCommand::TogglePeek).unwrap(), IpcResponse::Ok);
    assert_eq!(
        send_command(
            &sock,
            &IpcCommand::ToggleGroup {
                id: "vault".into()
            }
        )
        .unwrap(),
        IpcResponse::Ok
    );
    assert_eq!(
        send_command(&sock, &IpcCommand::ToggleRollUp { id: "dev".into() }).unwrap(),
        IpcResponse::Ok
    );
    assert_eq!(
        send_command(&sock, &IpcCommand::OpenManager).unwrap(),
        IpcResponse::Ok
    );

    let received = server.join().unwrap();
    assert_eq!(
        received,
        vec![
            IpcCommand::Ping,
            IpcCommand::TogglePeek,
            IpcCommand::ToggleGroup { id: "vault".into() },
            IpcCommand::ToggleRollUp { id: "dev".into() },
            IpcCommand::OpenManager,
        ]
    );
}

#[test]
fn stale_socket_file_is_unlinked_and_rebound_cleanly() {
    let dir = tempdir().unwrap();
    let sock = dir.path().join("stale.sock");
    #[cfg(unix)]
    {
        // Create a genuine dead Unix domain socket (simulating a crashed daemon).
        let dead = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        drop(dead);
        assert!(sock.exists());
    }
    #[cfg(not(unix))]
    {
        fs::write(&sock, "stale-dead-endpoint").unwrap();
    }

    let outcome = bind_single_instance(&sock).unwrap();
    assert!(matches!(outcome, BindOutcome::Bound(_)));
}

#[test]
fn second_instance_detects_live_daemon_and_can_dispatch_open_manager() {
    let dir = tempdir().unwrap();
    let sock = dir.path().join("live.sock");

    let BindOutcome::Bound(listener) = bind_single_instance(&sock).unwrap() else {
        panic!("expected first bind");
    };

    let server = thread::spawn(move || {
        // First connection is the liveness probe (Ping), second is OpenManager.
        let c1 = listener
            .accept_one(|cmd| match cmd {
                IpcCommand::Ping => IpcResponse::Pong,
                _ => IpcResponse::Ok,
            })
            .unwrap();
        let c2 = listener.accept_one(|_| IpcResponse::Ok).unwrap();
        (c1, c2)
    });

    let second = bind_single_instance(&sock).unwrap();
    assert!(matches!(second, BindOutcome::AlreadyRunning));

    let resp = send_command(&sock, &IpcCommand::OpenManager).unwrap();
    assert_eq!(resp, IpcResponse::Ok);

    let (c1, c2) = server.join().unwrap();
    assert_eq!(c1, IpcCommand::Ping);
    assert_eq!(c2, IpcCommand::OpenManager);
}
