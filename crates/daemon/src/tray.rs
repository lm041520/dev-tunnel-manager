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

/// Launches sibling `dtm-gui` executable, or focuses the existing window if already open.
pub fn spawn_gui_process() {
    use std::sync::Mutex;
    use std::time::Instant;
    static LAST_SPAWN: Mutex<Option<Instant>> = Mutex::new(None);

    #[cfg(windows)]
    {
        if focus_existing_gui_window() {
            info!("Focused existing DevTunnelManager GUI window");
            return;
        }
    }

    // Debounce rapid clicks / double-clicks so two windows are never spawned concurrently.
    if let Ok(mut guard) = LAST_SPAWN.lock() {
        if let Some(last) = *guard {
            if last.elapsed() < std::time::Duration::from_millis(1200) {
                return;
            }
        }
        *guard = Some(Instant::now());
    }

    let candidates: &[&str] = if cfg!(windows) {
        &["DevTunnelManager.exe", "dtm-gui.exe"]
    } else {
        &["DevTunnelManager", "dtm-gui"]
    };

    let gui_path = std::env::current_exe()
        .ok()
        .and_then(|p| {
            let dir = p.parent()?;
            candidates
                .iter()
                .map(|name| dir.join(name))
                .find(|cand| cand.exists())
        })
        .unwrap_or_else(|| candidates[0].into());

    match Command::new(&gui_path).spawn() {
        Ok(_) => info!(path = %gui_path.display(), "Launched dtm-gui"),
        Err(err) => warn!(path = %gui_path.display(), error = %err, "Failed to launch dtm-gui"),
    }
}

#[cfg(windows)]
fn focus_existing_gui_window() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(h_wnd: isize) -> i32;
        fn IsIconic(h_wnd: isize) -> i32;
    }
    const SW_RESTORE: i32 = 9;
    const SW_SHOW: i32 = 5;

    let title: Vec<u16> = "DevTunnelManager\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

/// Generates a crisp 32x32 RGBA rounded squircle icon matching the desktop app emblem.
fn build_default_icon() -> Result<Icon> {
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let s = SIZE as f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let idx = (y * SIZE + x) * 4;

            // Rounded squircle SDF (pad=2, r=7)
            let qx = (fx - s * 0.5).abs() - (s * 0.5 - 2.0 - 7.0);
            let qy = (fy - s * 0.5).abs() - (s * 0.5 - 2.0 - 7.0);
            let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 7.0;
            if dist > 0.5 {
                continue;
            }

            // Indigo (#3A5CF8) -> Violet (#7C3AED) diagonal gradient
            let t = ((fx + fy) / (2.0 * s)).clamp(0.0, 1.0);
            let mut r = (58.0 + (124.0 - 58.0) * t) as u8;
            let mut g = (92.0 + (58.0 - 92.0) * t) as u8;
            let mut b = (248.0 + (237.0 - 248.0) * t) as u8;

            // Left white node (8, 18) & Right emerald node (24, 18)
            let d_left = (fx - 8.0).hypot(fy - 18.0);
            let d_right = (fx - 24.0).hypot(fy - 18.0);
            // Upper tunnel arch centered at (16, 17) radius 8
            let d_arch = ((fx - 16.0).hypot(fy - 17.5) - 8.0).abs();

            if d_left <= 3.1 || (fy <= 17.5 && d_arch <= 1.55) {
                r = 255;
                g = 255;
                b = 255;
            } else if d_right <= 3.1 {
                r = 52;
                g = 211;
                b = 153;
            } else if fy > 20.0 && ((fx - 16.0).hypot(fy - 17.5) - 7.2).abs() <= 1.15 && (fx - 16.0).abs() <= 6.2 {
                r = 103;
                g = 232;
                b = 249;
            }

            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }

    Ok(Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)?)
}
