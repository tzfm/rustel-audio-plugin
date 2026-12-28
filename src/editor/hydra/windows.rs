use nice_plug_egui::baseview::WindowContext;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetCursorPos, GetWindowLongW, HWND_NOTOPMOST,
        HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowLongW, SetWindowPos, WS_CAPTION, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_SIZEBOX, WS_SYSMENU,
    },
};

fn handle(window: &WindowContext) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

pub(super) fn configure(window: &WindowContext, pinned: bool) -> bool {
    let Some(hwnd) = handle(window) else {
        return false;
    };
    let layer = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let frame = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SIZEBOX;
    let mut client = RECT::default();
    let mut flags = SWP_NOMOVE | SWP_NOACTIVATE;
    // SAFETY: the live popup owns this HWND. Preserve the client size when removing its frame.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if style & frame != 0 && GetClientRect(hwnd, &mut client) != 0 {
            SetWindowLongW(hwnd, GWL_STYLE, (style & !frame) as i32);
            flags |= SWP_FRAMECHANGED;
        } else {
            flags |= SWP_NOSIZE;
        }
        SetWindowPos(hwnd, layer, 0, 0, client.right, client.bottom, flags);
        GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
    }
}

pub(super) fn drag(window: &WindowContext, offset: egui::Vec2) {
    let Some(hwnd) = handle(window) else { return };
    let mut cursor = POINT::default();
    // SAFETY: only the current popup moves, while baseview retains the pointer capture.
    unsafe {
        if GetCursorPos(&mut cursor) != 0 {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                cursor.x - offset.x.round() as i32,
                cursor.y - offset.y.round() as i32,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
}
