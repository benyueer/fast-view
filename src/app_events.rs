use windows::Win32::Foundation::HWND;

#[derive(Debug, Clone)]
pub enum AppEvent {
    EdgeActivated,
    EdgeCleared,
    OverlayHidden,
    WindowChosen(HWND),
    Shutdown,
}
