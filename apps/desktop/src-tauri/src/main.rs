#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcRequest, IpcResponse, WireMessage};
use dtm_common::paths::AppPaths;
use dtm_common::{IPC_PIPE_NAME, IPC_PROTOCOL_VERSION};
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{mpsc, oneshot, Mutex};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Clone, Serialize)]
struct DaemonStatusPayload {
    connected: bool,
    daemon_version: Option<String>,
    error: Option<String>,
}

struct OutboundRequest {
    id: u64,
    payload: IpcRequest,
    resp_tx: oneshot::Sender<Result<IpcResponse, String>>,
}

struct IpcBridge {
    tx: mpsc::UnboundedSender<OutboundRequest>,
    next_id: AtomicU64,
    connected: Arc<AtomicBool>,
    daemon_version: Arc<Mutex<Option<String>>>,
}

impl IpcBridge {
    fn spawn(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::unbounded_channel::<OutboundRequest>();
        let connected = Arc::new(AtomicBool::new(false));
        let daemon_version = Arc::new(Mutex::new(None));

        let c_flag = connected.clone();
        let dv_lock = daemon_version.clone();

        tauri::async_runtime::spawn(async move {
            run_ipc_loop(app, rx, c_flag, dv_lock).await;
        });

        Self {
            tx,
            next_id: AtomicU64::new(10),
            connected,
            daemon_version,
        }
    }

    async fn send(&self, payload: IpcRequest) -> Result<IpcResponse, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(OutboundRequest {
                id,
                payload,
                resp_tx,
            })
            .map_err(|_| "IPC bridge channel closed".to_string())?;
        tokio::time::timeout(Duration::from_secs(180), resp_rx)
            .await
            .map_err(|_| "IPC 请求超时".to_string())?
            .map_err(|_| "守护进程连接中断".to_string())?
    }

    /// Fire-and-forget IPC write for interactive terminal keystrokes (eliminates roundtrip wait).
    fn send_fire_and_forget(&self, payload: IpcRequest) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (resp_tx, _resp_rx) = oneshot::channel();
        let _ = self.tx.send(OutboundRequest {
            id,
            payload,
            resp_tx,
        });
    }
}

async fn run_ipc_loop(
    app: AppHandle,
    mut out_rx: mpsc::UnboundedReceiver<OutboundRequest>,
    connected: Arc<AtomicBool>,
    daemon_version: Arc<Mutex<Option<String>>>,
) {
    let mut daemon_spawn_attempted = false;

    loop {
        match connect_and_handshake().await {
            Ok((stream, version)) => {
                daemon_spawn_attempted = false;
                info!(daemon_version = %version, "Connected to dtm-daemon IPC");
                connected.store(true, Ordering::SeqCst);
                *daemon_version.lock().await = Some(version.clone());
                let _ = app.emit(
                    "daemon-status",
                    DaemonStatusPayload {
                        connected: true,
                        daemon_version: Some(version),
                        error: None,
                    },
                );

                let stream = Arc::new(stream);
                let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<IpcResponse, String>>>>> =
                    Arc::new(Mutex::new(HashMap::new()));
                let (wire_tx, mut wire_rx) = mpsc::channel::<WireMessage>(128);

                let writer_stream = stream.clone();
                let writer_task = tokio::spawn(async move {
                    let mut w = &*writer_stream;
                    while let Some(msg) = wire_rx.recv().await {
                        if write_frame(&mut w, &msg).await.is_err() {
                            break;
                        }
                    }
                });

                let reader_stream = stream.clone();
                let reader_pending = pending.clone();
                let reader_app = app.clone();
                let mut reader_task = tokio::spawn(async move {
                    let mut r = &*reader_stream;
                    while let Ok(Some(msg)) = read_frame(&mut r).await {
                        match msg {
                            WireMessage::Response { id, payload } => {
                                if let Some(tx) = reader_pending.lock().await.remove(&id) {
                                    let _ = tx.send(Ok(payload));
                                }
                            }
                            WireMessage::Event { payload } => {
                                let _ = reader_app.emit("daemon-event", payload);
                            }
                            WireMessage::Request { .. } => {}
                        }
                    }
                });

                loop {
                    tokio::select! {
                        maybe_req = out_rx.recv() => {
                            let Some(req) = maybe_req else { return };
                            pending.lock().await.insert(req.id, req.resp_tx);
                            let wire = WireMessage::Request { id: req.id, payload: req.payload };
                            if wire_tx.send(wire).await.is_err() {
                                if let Some(tx) = pending.lock().await.remove(&req.id) {
                                    let _ = tx.send(Err("无法发送到守护进程".to_string()));
                                }
                                break;
                            }
                        }
                        _ = &mut reader_task => {
                            break;
                        }
                    }
                }

                writer_task.abort();
                for (_, tx) in pending.lock().await.drain() {
                    let _ = tx.send(Err("守护进程连接已断开".to_string()));
                }
                connected.store(false, Ordering::SeqCst);
                let _ = app.emit(
                    "daemon-status",
                    DaemonStatusPayload {
                        connected: false,
                        daemon_version: None,
                        error: Some("与 dtm-daemon 断开连接，正在自动重连...".to_string()),
                    },
                );
            }
            Err(err) => {
                if !daemon_spawn_attempted {
                    daemon_spawn_attempted = true;
                    if try_spawn_sibling_daemon() {
                        info!("Auto-launched sibling dtm-daemon in background");
                        tokio::time::sleep(Duration::from_millis(650)).await;
                        continue;
                    }
                }
                warn!(error = %err, "Failed to connect to dtm-daemon; retrying");
                connected.store(false, Ordering::SeqCst);
                // Fail any immediately queued requests so UI doesn't hang
                while let Ok(req) = out_rx.try_recv() {
                    let _ = req.resp_tx.send(Err(err.clone()));
                }
                let _ = app.emit(
                    "daemon-status",
                    DaemonStatusPayload {
                        connected: false,
                        daemon_version: None,
                        error: Some(err),
                    },
                );
            }
        }

        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
}

/// Automatically launches the sibling `dtm-daemon` binary silently in the background
/// so double-clicking `DevTunnelManager.exe` / `dtm-gui.exe` works standalone.
fn try_spawn_sibling_daemon() -> bool {
    let exe_name = if cfg!(windows) {
        "dtm-daemon.exe"
    } else {
        "dtm-daemon"
    };
    let Ok(cur_exe) = std::env::current_exe() else {
        return false;
    };
    let Some(exe_dir) = cur_exe.parent() else {
        return false;
    };
    let daemon_path = exe_dir.join(exe_name);
    if !daemon_path.exists() {
        return false;
    }

    let mut cmd = std::process::Command::new(&daemon_path);
    cmd.current_dir(exe_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    cmd.spawn().is_ok()
}

async fn connect_and_handshake(
) -> Result<(interprocess::local_socket::tokio::Stream, String), String> {
    let paths = AppPaths::resolve();
    let auth_token = std::fs::read_to_string(&paths.ipc_token_file)
        .map_err(|_| "未检测到运行中的 dtm-daemon（请先启动后台守护进程）".to_string())?
        .trim()
        .to_string();

    let name = IPC_PIPE_NAME
        .to_ns_name::<GenericNamespaced>()
        .map_err(|e| format!("无效 IPC 通道名: {e}"))?;

    let mut stream = interprocess::local_socket::tokio::Stream::connect(name)
        .await
        .map_err(|e| format!("连接 dtm-daemon 失败: {e}"))?;

    write_frame(
        &mut stream,
        &WireMessage::Request {
            id: 1,
            payload: IpcRequest::Hello {
                protocol_version: IPC_PROTOCOL_VERSION,
                client_kind: ClientKind::Gui,
                auth_token,
            },
        },
    )
    .await
    .map_err(|e| format!("发送握手请求失败: {e}"))?;

    match read_frame(&mut stream)
        .await
        .map_err(|e| format!("读取握手响应失败: {e}"))?
    {
        Some(WireMessage::Response {
            payload: IpcResponse::Welcome { daemon_version, .. },
            ..
        }) => Ok((stream, daemon_version)),
        Some(WireMessage::Response {
            payload: IpcResponse::Error { message },
            ..
        }) => Err(message),
        _ => Err("守护进程握手响应异常".to_string()),
    }
}

#[tauri::command]
async fn ipc_request(state: State<'_, IpcBridge>, req: IpcRequest) -> Result<IpcResponse, String> {
    state.send(req).await
}

#[tauri::command]
fn terminal_write_fast(state: State<'_, IpcBridge>, session_id: String, data_b64: String) {
    state.send_fire_and_forget(IpcRequest::TerminalInput {
        session_id,
        data_b64,
    });
}

#[tauri::command]
async fn get_daemon_status(state: State<'_, IpcBridge>) -> Result<DaemonStatusPayload, String> {
    Ok(DaemonStatusPayload {
        connected: state.connected.load(Ordering::SeqCst),
        daemon_version: state.daemon_version.lock().await.clone(),
        error: None,
    })
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    tauri::Builder::default()
        .setup(|app| {
            let bridge = IpcBridge::spawn(app.handle().clone());
            app.manage(bridge);
            // Explicitly set the runtime window/taskbar icon from our 128x128 RGBA PNG
            // so Windows taskbar immediately displays the crisp full-color icon (bypassing icon cache).
            if let Some(win) = app.get_webview_window("main") {
                if let Ok(img) = tauri::image::Image::from_bytes(include_bytes!("../icons/128x128.png")) {
                    let _ = win.set_icon(img);
                }
                #[cfg(windows)]
                {
                    #[link(name = "dwmapi")]
                    extern "system" {
                        fn DwmSetWindowAttribute(
                            hwnd: *mut std::ffi::c_void,
                            dw_attribute: u32,
                            pv_attribute: *const std::ffi::c_void,
                            cb_attribute: u32,
                        ) -> i32;
                    }
                    if let Ok(hwnd) = win.hwnd() {
                        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
                        const DWMWCP_ROUND: u32 = 2;
                        unsafe {
                            let _ = DwmSetWindowAttribute(
                                hwnd.0 as *mut std::ffi::c_void,
                                DWMWA_WINDOW_CORNER_PREFERENCE,
                                &DWMWCP_ROUND as *const u32 as *const std::ffi::c_void,
                                std::mem::size_of::<u32>() as u32,
                            );
                        }
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc_request,
            terminal_write_fast,
            get_daemon_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running DevTunnelManager desktop UI");
}
