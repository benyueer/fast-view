use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, FrameRect, InvalidateRect,
    PAINTSTRUCT, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    GWL_USERDATA, GetClientRect, GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW, LWA_ALPHA,
    LoadCursorW, RegisterClassW, SM_CXSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::app_events::AppEvent;
use crate::window_manager::WindowEntry;

const CLASS_NAME: PCWSTR = w!("FastViewOverlay");
const BASE_OPACITY: u8 = 245;
const ROW_MARGIN: i32 = 16;
const TILE_MARGIN: i32 = 12;
const TARGET_HEIGHT: f32 = 180.0;
const MIN_HEIGHT: i32 = 160;
const MAX_HEIGHT: i32 = 260;
const BACKGROUND_COLOR: COLORREF = COLORREF(0x1c1f2c);
const TILE_COLOR: COLORREF = COLORREF(0x2c3143);
const TILE_HOVER_COLOR: COLORREF = COLORREF(0x4d7dff);
const TILE_BORDER_COLOR: COLORREF = COLORREF(0x3c4154);
const TILE_HOVER_BORDER_COLOR: COLORREF = COLORREF(0xbfd3ff);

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
            Ok(Self { hwnd, state: state_ptr })
        }
    }

    pub fn show(&self, windows: Vec<WindowEntry>) {
        if windows.is_empty() {
            return;
        }
        unsafe {
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let height = clamp((TARGET_HEIGHT + (ROW_MARGIN * 2) as f32) as i32, MIN_HEIGHT, MAX_HEIGHT);
            SetWindowPos(
                self.hwnd,
                HWND(0),
                0,
                0,
                screen_w,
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
        unsafe { self.state.as_ref().map(|s| s.borrow().visible).unwrap_or(false) }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if let Some(state) = self.state.as_ref() {
                let mut guard = state.borrow_mut();
                guard.unregister_thumbnails();
            }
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
                                | DWM_TNP_SOURCECLIENTAREAONLY
                                | DWM_TNP_OPACITY,
                            fVisible: BOOL(1),
                            rcDestination: *dest,
                            fSourceClientAreaOnly: BOOL(1),
                            opacity: 255,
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
            .find(|(_, rect)| pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom)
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
            fill_rect_color(hdc, &client, BACKGROUND_COLOR);

            for (idx, rect) in self.layout.iter().enumerate() {
                let hovered = self.hovered == Some(idx);
                let fill = if hovered { TILE_HOVER_COLOR } else { TILE_COLOR };
                let border = if hovered { TILE_HOVER_BORDER_COLOR } else { TILE_BORDER_COLOR };
                fill_rect_color(hdc, rect, fill);
                frame_rect_color(hdc, rect, border);
            }

            EndPaint(hwnd, &ps);
        }
    }
}

fn clamp(value: i32, min_value: i32, max_value: i32) -> i32 {
    value.max(min_value).min(max_value)
}

fn compute_layout(host: HWND, windows: &[WindowEntry]) -> Vec<RECT> {
    if windows.is_empty() {
        return Vec::new();
    }

    unsafe {
        let mut client = RECT::default();
        GetClientRect(host, &mut client);
        let available_width = (client.right - client.left).max(1) as f32;
        let available_height = clamp(client.bottom - client.top - ROW_MARGIN * 2, MIN_HEIGHT, MAX_HEIGHT);

        let mut aspect_ratios = Vec::with_capacity(windows.len());
        for entry in windows {
            let w = (entry.rect.right - entry.rect.left).max(1) as f32;
            let h = (entry.rect.bottom - entry.rect.top).max(1) as f32;
            aspect_ratios.push(w / h);
        }

        let mut total_width = TILE_MARGIN as f32;
        for &ar in &aspect_ratios {
            total_width += TARGET_HEIGHT * ar + TILE_MARGIN as f32;
        }

        let scale = if total_width > available_width {
            available_width / total_width
        } else {
            1.0
        };
        let tile_height = clamp((TARGET_HEIGHT * scale) as i32, MIN_HEIGHT - ROW_MARGIN * 2, available_height);
        let margin = (TILE_MARGIN as f32 * scale).round() as i32;

        let mut rects = Vec::with_capacity(windows.len());
        let mut row_width = margin;
        for &ar in &aspect_ratios {
            let width = (tile_height as f32 * ar).max(100.0).round() as i32;
            row_width += width + margin;
        }
        row_width = row_width.min(client.right - client.left);
        let mut cursor_x = ((client.right - client.left - row_width) / 2).max(0) + margin;
        let top = ROW_MARGIN;

        for &ar in &aspect_ratios {
            let width = (tile_height as f32 * ar).max(100.0).round() as i32;
            let rect = RECT {
                left: cursor_x,
                top,
                right: cursor_x + width,
                bottom: top + tile_height,
            };
            rects.push(rect);
            cursor_x += width + margin;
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
            let createstruct = &*(lparam.0 as *const CREATESTRUCTW);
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
                if state.borrow_mut().hovered.take().is_some() {
                    InvalidateRect(hwnd, None, BOOL(0));
                }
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
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWL_USERDATA) } as *const RefCell<OverlayState>;
    unsafe { raw.as_ref() }
}

fn fill_rect_color(hdc: windows::Win32::Graphics::Gdi::HDC, rect: &RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, rect, brush);
        DeleteObject(brush);
    }
}

fn frame_rect_color(hdc: windows::Win32::Graphics::Gdi::HDC, rect: &RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FrameRect(hdc, rect, brush);
        DeleteObject(brush);
    }
}
