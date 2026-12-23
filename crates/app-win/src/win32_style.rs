use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tracing::debug;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use winit::window::{ResizeDirection, Window};

/// Query exact cursor position in client physical pixels (works even during Win32 OLE file drag!).
pub fn cursor_client_pos(window: &Window) -> Option<(f32, f32)> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() {
            return Some((pt.x as f32, pt.y as f32));
        }
    }
    None
}

/// Apply Windows 11 native dark mode + rounded corners + subtle dark border to the borderless window.
pub fn apply_win11_style(window: &Window, rounded: bool) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);

    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        let corner = if rounded {
            DWMWCP_ROUND.0
        } else {
            DWMWCP_DONOTROUND.0
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        // Subtle dark slate border (0x00BBGGRR) so borderless OLED black window blends cleanly on desktop
        let border_color: u32 = 0x002A2420;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_color as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
    debug!("Applied Win11 DWM borderless style (rounded={rounded})");
}

/// Detect whether the cursor is near a borderless window edge for native Windows resize.
pub fn border_resize_direction(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    border_px: f32,
) -> Option<ResizeDirection> {
    let left = x < border_px;
    let right = x > width - border_px;
    let top = y < border_px;
    let bottom = y > height - border_px;

    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}
