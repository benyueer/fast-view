use std::mem::size_of;
use std::ptr::NonNull;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, IDC_ARROW,
    IDI_APPLICATION, LoadCursorW, LoadIconW, MF_BYPOSITION, MF_STRING, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_RBUTTONUP,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

use crate::app_events::AppEvent;

const CLASS_NAME: PCWSTR = w!("FastViewTrayWindow");
const TRAY_UID: u32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const CMD_EXIT: usize = 1;

pub struct TrayManager {
    hwnd: HWND,
    sender_ptr: NonNull<Sender<AppEvent>>,
}

impl TrayManager {
    pub fn new(sender: Sender<AppEvent>) -> Result<Self> {
        unsafe {
            register_tray_window_class()?;
            let boxed = Box::new(sender);
            let sender_ptr = NonNull::new(Box::into_raw(boxed)).unwrap();
            let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS_NAME,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND(0),
                None,
                hinstance,
                Some(sender_ptr.as_ptr() as *const _),
            );
            if hwnd.0 == 0 {
                let _ = Box::from_raw(sender_ptr.as_ptr());
                return Err(Error::from_win32());
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, sender_ptr.as_ptr() as isize);
            add_tray_icon(hwnd)?;
            Ok(Self { hwnd, sender_ptr })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        unsafe {
            remove_tray_icon(self.hwnd);
            if self.hwnd.0 != 0 {
                DestroyWindow(self.hwnd);
            }
            let _ = Box::from_raw(self.sender_ptr.as_ptr());
        }
    }
}

unsafe fn register_tray_window_class() -> Result<()> {
    let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
    let cls = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinstance.into(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: CLASS_NAME.into(),
        ..Default::default()
    };
    let atom = RegisterClassW(&cls);
    if atom == 0 {
        let err = Error::from_win32();
        // ERROR_CLASS_ALREADY_EXISTS is fine
        if err.code().0 != windows::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS.0 as i32 {
            return Err(err);
        }
    }
    Ok(())
}

unsafe fn add_tray_icon(hwnd: HWND) -> Result<()> {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    
    let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
    let icon = LoadIconW(hinstance, PCWSTR(1 as _)).unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
    nid.hIcon = icon;

    let tip = w!("Fast View");
    nid.szTip[..tip.as_wide().len()].copy_from_slice(tip.as_wide());
    Shell_NotifyIconW(NIM_ADD, &nid).ok()?;
    Ok(())
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let createstruct = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, createstruct.lpCreateParams as isize);
            LRESULT(0)
        }
        WM_TRAYICON => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => {
                    show_context_menu(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if (wparam.0 as usize) == CMD_EXIT {
                if let Some(sender) = sender_from_hwnd(hwnd) {
                    let _ = sender.send(AppEvent::Shutdown);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    unsafe {
        if let Ok(menu) = CreatePopupMenu() {
            let _ = AppendMenuW(menu, MF_BYPOSITION | MF_STRING, CMD_EXIT, w!("Exit")).ok();
            let _ = SetForegroundWindow(hwnd).ok();
            let mut pos = POINT::default();
            let _ = GetCursorPos(&mut pos);
            let _ = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pos.x,
                pos.y,
                0,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

fn sender_from_hwnd(hwnd: HWND) -> Option<&'static Sender<AppEvent>> {
    let ptr =
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
            as *const Sender<AppEvent>;
    unsafe { ptr.as_ref() }
}
