use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GW_HWNDPREV, GWL_EXSTYLE, GetAncestor, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WINDOW_EX_STYLE, WS_EX_TOOLWINDOW,
};
use windows::core::Result;

#[derive(Clone, Debug)]
pub struct WindowEntry {
    pub hwnd: HWND,
    pub title: String,
    pub rect: RECT,
    pub is_minimized: bool,
    pub thread_id: u32,
}

pub struct WindowManager;

impl WindowManager {
    pub fn new() -> Self {
        Self
    }

    pub fn refresh(&self) -> Result<Vec<WindowEntry>> {
        let mut ctx = EnumContext::default();
        unsafe {
            EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        }
        let mut ordered = Vec::with_capacity(ctx.entries.len());
        let mut seen = HashSet::new();
        let mut current = unsafe { GetForegroundWindow() };
        while current.0 != 0 {
            if ctx.entries.contains_key(&current.0) && seen.insert(current.0) {
                ordered.push(current);
            }
            unsafe {
                current = GetWindow(current, GW_HWNDPREV);
            }
        }
        for hwnd in ctx.entries.keys() {
            if seen.insert(*hwnd) {
                ordered.push(HWND(*hwnd));
            }
        }
        let mut result = Vec::with_capacity(ordered.len());
        for hwnd in ordered {
            if let Some(entry) = ctx.entries.remove(&hwnd.0) {
                result.push(entry);
            }
        }
        Ok(result)
    }

    pub fn focus_window(&self, hwnd: HWND) -> Result<()> {
        if hwnd.0 == 0 {
            return Ok(());
        }
        unsafe {
            if IsIconic(hwnd).as_bool() {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd).ok()?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct EnumContext {
    entries: HashMap<isize, WindowEntry>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if let Some(ctx) = (lparam.0 as *mut EnumContext).as_mut() {
        if let Some(entry) = build_entry(hwnd) {
            ctx.entries.insert(hwnd.0, entry);
        }
    }
    BOOL(1)
}

fn build_entry(hwnd: HWND) -> Option<WindowEntry> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        if GetAncestor(hwnd, GA_ROOT) != hwnd {
            return None;
        }
        let ex_style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        if ex_style.contains(WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0)) {
            return None;
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(DWMWA_CLOAKED.0),
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of_val(&cloaked) as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return None;
        }
        let length = GetWindowTextLengthW(hwnd);
        if length == 0 {
            return None;
        }
        let mut buffer = vec![0u16; length as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buffer);
        if copied == 0 {
            return None;
        }
        let title = String::from_utf16_lossy(&buffer[..copied as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let mut thread_id = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut thread_id));
        Some(WindowEntry {
            hwnd,
            title,
            rect,
            is_minimized: IsIconic(hwnd).as_bool(),
            thread_id,
        })
    }
}
