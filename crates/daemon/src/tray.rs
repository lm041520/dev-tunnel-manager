use std::process::Command;

use anyhow::Result;
use crossbeam_channel::Receiver;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

pub enum TrayAction {
    StopAllTunnels,
    SystemWake,
    Shutdown,
}

/// Runs the native OS system tray event loop on the main thread (Windows).
/// Spawns sibling `dtm-gui` on demand without blocking the Tokio background runtime.
#[cfg(windows)]
pub fn run_tray_loop(
    shutdown: CancellationToken,
    tooltip_rx: Receiver<String>,
    action_tx: tokio::sync::mpsc::UnboundedSender<TrayAction>,
) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    let menu = Menu::new();
    let item_open = MenuItem::new("打开 DevTunnelManager", true, None);
    let item_stop_all = MenuItem::new("一键断开全部隧道", true, None);
    let item_quit = MenuItem::new("退出守护进程", true, None);

    menu.append(&item_open)?;
    menu.append(&item_stop_all)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&item_quit)?;

    let icon = build_default_icon()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("DevTunnelManager · 后台运行中")
        .with_icon(icon)
        .build()?;

    let menu_rx = MenuEvent::receiver();
    let tray_rx = TrayIconEvent::receiver();
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut last_wall = std::time::SystemTime::now();

    info!("System tray icon initialized");

    while !shutdown.is_cancelled() {
        // Detect OS sleep/hibernation resume via wall-clock jump (> 10s across a 50ms tick).
        let now_wall = std::time::SystemTime::now();
        if let Ok(delta) = now_wall.duration_since(last_wall) {
            if delta.as_secs() >= 10 {
                info!(jump_secs = delta.as_secs(), "Detected OS wake from sleep");
                let _ = action_tx.send(TrayAction::SystemWake);
            }
        }
        last_wall = now_wall;
        unsafe {
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        while let Ok(new_tip) = tooltip_rx.try_recv() {
            let _ = tray.set_tooltip(Some(new_tip));
        }

        while let Ok(ev) = menu_rx.try_recv() {
            if ev.id == item_open.id() {
                spawn_gui_process();
            } else if ev.id == item_stop_all.id() {
                let _ = action_tx.send(TrayAction::StopAllTunnels);
            } else if ev.id == item_quit.id() {
                let _ = action_tx.send(TrayAction::Shutdown);
                shutdown.cancel();
            }
        }

        while let Ok(ev) = tray_rx.try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                spawn_gui_process();
            }
        }

        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    drop(tray);
    Ok(())
}

#[cfg(not(windows))]
pub fn run_tray_loop(
    shutdown: CancellationToken,
    _tooltip_rx: Receiver<String>,
    _action_tx: tokio::sync::mpsc::UnboundedSender<TrayAction>,
) -> Result<()> {
    while !shutdown.is_cancelled() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Ok(())
}

/// Launches sibling `dtm-gui` executable located in the same directory as `dtm-daemon`.
pub fn spawn_gui_process() {
    let gui_name = if cfg!(windows) {
        "dtm-gui.exe"
    } else {
        "dtm-gui"
    };

    let gui_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(gui_name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| gui_name.into());

    match Command::new(&gui_path).spawn() {
        Ok(_) => info!(path = %gui_path.display(), "Launched dtm-gui"),
        Err(err) => warn!(path = %gui_path.display(), error = %err, "Failed to launch dtm-gui"),
    }
}

/// Generates a crisp 32x32 RGBA rounded indigo badge icon programmatically.
fn build_default_icon() -> Result<Icon> {
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let center = (SIZE as f32 - 1.0) / 2.0;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * SIZE + x) * 4;

            if dist <= 14.5 {
                // Inner white tunnel ring glyph
                if (5.0..=8.2).contains(&dist) {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                } else {
                    // Indigo accent (#5E81F4)
                    rgba[idx] = 94;
                    rgba[idx + 1] = 129;
                    rgba[idx + 2] = 244;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    Ok(Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)?)
}
