#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_events;
mod edge_trigger;
mod overlay;
mod tray;
mod window_manager;

use std::sync::mpsc::{self, Receiver};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use app_events::AppEvent;
use edge_trigger::EdgeTrigger;
use overlay::Overlay;
use tray::TrayManager;
use window_manager::WindowManager;

fn main() -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let (event_tx, event_rx) = mpsc::channel();
    let window_manager = WindowManager::new();
    let overlay = Overlay::new(event_tx.clone())?;
    let edge_trigger = EdgeTrigger::start(event_tx.clone());
    let tray = TrayManager::new(event_tx.clone())?;

    run_message_loop(event_rx, overlay, window_manager)?;

    edge_trigger.stop();
    unsafe {
        CoUninitialize();
    }
    drop(tray);
    Ok(())
}

fn run_message_loop(
    event_rx: Receiver<AppEvent>,
    overlay: Overlay,
    window_manager: WindowManager,
) -> windows::core::Result<()> {
    unsafe {
        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        loop {
            while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                &mut msg,
                None,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
            )
            .into()
            {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    return Ok(());
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }

            match event_rx.recv_timeout(std::time::Duration::from_millis(15)) {
                Ok(AppEvent::EdgeActivated) => {
                    if !overlay.is_visible() {
                        if let Ok(windows) = window_manager.refresh() {
                            overlay.show(windows);
                        }
                    }
                }
                Ok(AppEvent::EdgeCleared) => {
                    overlay.hide();
                }
                Ok(AppEvent::WindowChosen(hwnd)) => {
                    let _ = window_manager.focus_window(hwnd);
                    overlay.hide();
                }
                Ok(AppEvent::OverlayHidden) => {}
                Ok(AppEvent::Shutdown) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
    Ok(())
}
