use anyhow::{bail, Context, Result};
use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcRequest, IpcResponse, WireMessage};
use dtm_common::paths::AppPaths;
use dtm_common::{IPC_PIPE_NAME, IPC_PROTOCOL_VERSION};
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ToNsName};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return Ok(());
    }

    let request = match args[0].as_str() {
        "ping" => IpcRequest::Ping,
        "status" => IpcRequest::GetSnapshot,
        "up" => {
            if args.len() < 3 {
                bail!("Usage: dtm up <profile_id> <tunnel_id>");
            }
            IpcRequest::StartTunnel {
                profile_id: args[1].clone(),
                tunnel_id: args[2].clone(),
            }
        }
        "down" => {
            if args.len() == 1 {
                IpcRequest::StopAllTunnels
            } else if args.len() >= 3 {
                IpcRequest::StopTunnel {
                    profile_id: args[1].clone(),
                    tunnel_id: args[2].clone(),
                }
            } else {
                bail!("Usage: dtm down [<profile_id> <tunnel_id>]");
            }
        }
        "preflight" => {
            if args.len() < 2 {
                bail!("Usage: dtm preflight <profile_id>");
            }
            IpcRequest::RunPreflight {
                profile_id: args[1].clone(),
            }
        }
        "shutdown" => IpcRequest::ShutdownDaemon,
        other => bail!("Unknown command '{other}'. Run `dtm --help` for usage."),
    };

    let name = IPC_PIPE_NAME
        .to_ns_name::<GenericNamespaced>()
        .context("Invalid IPC pipe name")?;
    let stream = interprocess::local_socket::tokio::Stream::connect(name)
        .await
        .context("Could not connect to dtm-daemon. Is it running?")?;

    let mut reader = &stream;
    let mut writer = &stream;

    let paths = AppPaths::resolve();
    let auth_token = std::fs::read_to_string(&paths.ipc_token_file)
        .with_context(|| {
            format!(
                "Could not read daemon IPC token ({}). Is dtm-daemon running?",
                paths.ipc_token_file.display()
            )
        })?
        .trim()
        .to_string();

    // 1. Handshake as a short-lived CLI client (does not subscribe to background events).
    write_frame(
        &mut writer,
        &WireMessage::Request {
            id: 1,
            payload: IpcRequest::Hello {
                protocol_version: IPC_PROTOCOL_VERSION,
                client_kind: ClientKind::Cli,
                auth_token,
            },
        },
    )
    .await?;
    match read_frame(&mut reader).await? {
        Some(WireMessage::Response {
            payload: IpcResponse::Welcome { .. },
            ..
        }) => {}
        Some(WireMessage::Response {
            payload: IpcResponse::Error { message },
            ..
        }) => bail!("Handshake rejected by daemon: {message}"),
        other => bail!("Unexpected handshake response: {other:?}"),
    }

    // 2. Send the requested command.
    write_frame(
        &mut writer,
        &WireMessage::Request {
            id: 2,
            payload: request,
        },
    )
    .await?;

    match read_frame(&mut reader).await? {
        Some(WireMessage::Response { payload, .. }) => print_response(payload),
        other => bail!("Unexpected response from daemon: {other:?}"),
    }

    Ok(())
}

fn print_response(resp: IpcResponse) {
    match resp {
        IpcResponse::Pong => println!("pong"),
        IpcResponse::Ok => println!("ok"),
        IpcResponse::Snapshot(snap) => {
            println!(
                "Profiles: {} | Active Tunnels: {} | Local Snapshots: {}/{}",
                snap.config.profiles.len(),
                snap.tunnels.len(),
                snap.snapshot_stats.snapshot_count,
                snap.snapshot_stats.max_retained
            );
            for t in &snap.tunnels {
                println!(
                    "  - [{}/{}] {:?} (conns: {}, reconnects: {})",
                    t.profile_id, t.tunnel_id, t.state, t.active_connections, t.reconnect_count
                );
            }
        }
        IpcResponse::PortConflict(c) => {
            eprintln!(
                "Port conflict: port {} is occupied by {} (PID {})",
                c.port, c.process_name, c.pid
            );
        }
        IpcResponse::Preflight(report) => {
            println!(
                "Preflight [{}]: {}",
                report.profile_id,
                if report.all_passed { "PASS" } else { "ISSUES FOUND" }
            );
            for item in &report.items {
                println!(
                    "  [{}] {}: {}",
                    if item.ok { "OK" } else { "FAIL" },
                    item.step,
                    item.detail
                );
            }
        }
        IpcResponse::Error { message } => eprintln!("Error: {message}"),
        other => println!("{other:?}"),
    }
}

fn print_usage() {
    println!(
        "dtm - DevTunnelManager CLI\n\n\
         USAGE:\n\
         \tdtm status                        Show daemon and tunnel status\n\
         \tdtm up <profile_id> <tunnel_id>   Start a configured tunnel\n\
         \tdtm down [profile_id tunnel_id]   Stop a tunnel or all active tunnels\n\
         \tdtm preflight <profile_id>        Run environment preflight check\n\
         \tdtm ping                          Check daemon responsiveness\n\
         \tdtm shutdown                      Gracefully stop dtm-daemon"
    );
}
