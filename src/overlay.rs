use std::cell::RefCell;
use std::cmp::max;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY,
    DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, InvalidateRect, PAINTSTRUCT,
    SetBkMode, SetTextColor, UpdateWindow, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, GWL_USERDATA,
    GetClientRect, IDC_ARROW, LWA_ALPHA, LoadCursorW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::app_events::AppEvent;
use crate::window_manager::WindowEntry;

const CLASS_NAME: PCWSTR = w!("FastViewOverlay");
const TILE_MARGIN: i32 = 12;
const BASE_OPACITY: u8 = 235;

pub struct Overlay {
    hwnd: HWND,
    state: *mut RefCell<OverlayState>,
}

unsafe impl Send for Overlay {}
unsafe impl Sync for Overlay {}

impl Overlay {
    pub fn new(sender: Sender<AppEvent>) -> Result<Self> {
        unsafe {
            register_overlay_class()?;
            let state_box = Box::new(RefCell::new(OverlayState::new(sender.clone())));
            let state_ptr = Box::into_raw(state_box);
            let hinstance = GetModuleHandleW(None)?;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS_NAME,
                w!("FastView"),
                WS_POPUP,
                0,
                0,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                HWND(0),
                None,
                hinstance,
                Some(state_ptr as *const c_void),
            );
            if hwnd.0 == 0 {
                let _ = Box::from_raw(state_ptr);
                return Err(Error::from_win32());
            }
            SetWindowLongPtrW(hwnd, GWL_USERDATA, state_ptr as isize);
            SetLayeredWindowAttributes(hwnd, COLORREF(0), BASE_OPACITY, LWA_ALPHA);
            Ok(Self {
                hwnd,
                state: state_ptr,
            })
        }
    }

    pub fn show(&self, windows: Vec<WindowEntry>) {
        if windows.is_empty() {
            return;
        }
        unsafe {
            let width = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(SM_CXSCREEN);
            let height = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(SM_CYSCREEN) / 3;
            SetWindowPos(
                self.hwnd,
                HWND(0),
                0,
                0,
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
        unsafe {
            if let Some(state) = self.state.as_ref() {
                let mut guard = state.borrow_mut();
                guard.set_windows(self.hwnd, windows);
            }
        }
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        unsafe {
            if let Some(state) = self.state.as_ref() {
                let mut guard = state.borrow_mut();
                if !guard.visible {
                    return;
                }
                guard.visible = false;
                guard.unregister_thumbnails();
                let _ = guard.sender.send(AppEvent::OverlayHidden);
            }
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe {
            self.state
                .as_ref()
                .map(|s| s.borrow().visible)
                .unwrap_or(false)
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if !self.state.is_null() {
                let _ = Box::from_raw(self.state);
                self.state = null_mut();
            }
            if self.hwnd.0 != 0 {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

struct OverlayState {
    sender: Sender<AppEvent>,
    windows: Vec<WindowEntry>,
    layout: Vec<RECT>,
    thumbnails: HashMap<isize, isize>,
    hovered: Option<usize>,
    visible: bool,
}

impl OverlayState {
    fn new(sender: Sender<AppEvent>) -> Self {
        Self {
            sender,
            windows: Vec::new(),
            layout: Vec::new(),
            thumbnails: HashMap::new(),
            hovered: None,
            visible: false,
        }
    }

    fn set_windows(&mut self, host: HWND, windows: Vec<WindowEntry>) {
        self.unregister_thumbnails();
        self.windows = windows;
        self.layout = compute_layout(host, &self.windows);
        self.hovered = None;
        self.visible = true;
        self.register_thumbnails(host);
    }

    fn register_thumbnails(&mut self, host: HWND) {
        for (idx, entry) in self.windows.iter().enumerate() {
            if let Some(dest) = self.layout.get(idx) {
                unsafe {
                    if let Ok(thumbnail) = DwmRegisterThumbnail(host, entry.hwnd) {
                        let props = DWM_THUMBNAIL_PROPERTIES {
                            dwFlags: DWM_TNP_VISIBLE
                                | DWM_TNP_RECTDESTINATION
                                | DWM_TNP_SOURCECLIENTAREAONLY,
                            fVisible: BOOL(1),
                            rcDestination: *dest,
                            fSourceClientAreaOnly: BOOL(1),
                            ..Default::default()
                        };
                        let _ = DwmUpdateThumbnailProperties(thumbnail, &props);
                        self.thumbnails.insert(entry.hwnd.0, thumbnail);
                    }
                }
            }
        }
    }

    fn unregister_thumbnails(&mut self) {
        for handle in self.thumbnails.values() {
            unsafe {
                let _ = DwmUnregisterThumbnail(*handle);
            }
        }
        self.thumbnails.clear();
    }

    fn hit_test(&self, pt: POINT) -> Option<usize> {
        self.layout
            .iter()
            .enumerate()
            .find(|(_, rect)| {
                pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom
            })
            .map(|(idx, _)| idx)
    }

    fn update_hover(&mut self, pt: POINT) -> bool {
        let new_hover = self.hit_test(pt);
        if new_hover != self.hovered {
            self.hovered = new_hover;
            return true;
        }
        false
    }

    fn paint(&self, hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if hdc.0 == 0 {
                return;
            }
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let background = CreateSolidBrush(COLORREF(0x202020));
            FillRect(hdc, &client, background);
            DeleteObject(background);

            let tile_brush = CreateSolidBrush(COLORREF(0x303030));
            for (idx, rect) in self.layout.iter().enumerate() {
                FillRect(hdc, rect, tile_brush);
                if self.hovered == Some(idx) {
                    let highlight = CreateSolidBrush(COLORREF(0x6060ff));
                    FrameRect(hdc, rect, highlight);
                    DeleteObject(highlight);
                }
                if let Some(entry) = self.windows.get(idx) {
                    let mut text = widestring(&entry.title);
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, COLORREF(0xffffff));
                    DrawTextW(
                        hdc,
                        &mut text,
                        rect as *const RECT as *mut RECT,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
            }
            DeleteObject(tile_brush);
            EndPaint(hwnd, &ps);
        }
    }
}

fn compute_layout(hwnd: HWND, windows: &[WindowEntry]) -> Vec<RECT> {
    if windows.is_empty() {
        return Vec::new();
    }
    unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let client_w = (client.right - client.left).max(1) as f32;
        let client_h = (client.bottom - client.top).max(1) as f32;

        let target_h = 160.0f32; // Small size for thumbnails
        let mut aspect_ratios = Vec::with_capacity(windows.len());
        
        for entry in windows {
            let mut w_rect = RECT::default();
            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(entry.hwnd, &mut w_rect);
            let w = (w_rect.right - w_rect.left).max(1) as f32;
            let h = (w_rect.bottom - w_rect.top).max(1) as f32;
            aspect_ratios.push(w / h);
        }

        let margin = TILE_MARGIN as f32;
        let mut total_w = margin;
        for &ar in &aspect_ratios {
            total_w += target_h * ar + margin;
        }

        let scale = if total_w > client_w {
            client_w / total_w
        } else {
            1.0
        };

        let final_h = target_h * scale;
        let final_margin = margin * scale;
        let mut scaled_total_w = final_margin;
        let mut final_widths = Vec::with_capacity(windows.len());
        for &ar in &aspect_ratios {
            let fw = target_h * ar * scale;
            final_widths.push(fw);
            scaled_total_w += fw + final_margin;
        }

        let mut start_x = (client_w - scaled_total_w) / 2.0;
        let start_y = (client_h - final_h) / 2.0;

        let mut rects = Vec::with_capacity(windows.len());
        for &w in &final_widths {
            let left = start_x.round() as i32 + client.left;
            let top = start_y.round() as i32 + client.top;
            let right = left + w.round() as i32;
            let bottom = top + final_h.round() as i32;
            rects.push(RECT { left, top, right, bottom });
            start_x += w + final_margin;
        }
        rects
    }
}

unsafe fn register_overlay_class() -> Result<()> {
    let hinstance = GetModuleHandleW(None)?;
    let class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: CLASS_NAME.into(),
        ..Default::default()
    };
    let atom = RegisterClassW(&class);
    if atom == 0 {
        let err = Error::from_win32();
        if err.code().0 != ERROR_CLASS_ALREADY_EXISTS.0 as i32 {
            return Err(err);
        }
    }
    Ok(())
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let createstruct =
                &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWL_USERDATA, createstruct.lpCreateParams as isize);
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some(state) = state_ptr(hwnd) {
                state.borrow().paint(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(state) = state_ptr(hwnd) {
                let point = POINT {
                    x: (lparam.0 & 0xffff) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
                };
                if state.borrow_mut().update_hover(point) {
                    InvalidateRect(hwnd, None, BOOL(0));
                }
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(state) = state_ptr(hwnd) {
                state.borrow_mut().hovered = None;
                InvalidateRect(hwnd, None, BOOL(0));
                let _ = state.borrow().sender.send(AppEvent::EdgeCleared);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(state) = state_ptr(hwnd) {
                let point = POINT {
                    x: (lparam.0 & 0xffff) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
                };
                if let Some(idx) = state.borrow().hit_test(point) {
                    if let Some(entry) = state.borrow().windows.get(idx) {
                        let _ = state
                            .borrow()
                            .sender
                            .send(AppEvent::WindowChosen(entry.hwnd));
                    }
                }
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn state_ptr(hwnd: HWND) -> Option<&'static RefCell<OverlayState>> {
    let raw =
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWL_USERDATA) }
            as *const RefCell<OverlayState>;
    unsafe { raw.as_ref() }
}

fn widestring(value: &str) -> Vec<u16> {
    let mut data: Vec<u16> = value.encode_utf16().collect();
    data.push(0);
    data
}
