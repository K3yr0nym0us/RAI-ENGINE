//! Monitor work area (screen minus taskbar) and content-driven window sizing.

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::Window;

use super::kinds::MIN_INNER_HEIGHT;

/// Work area of the monitor showing `window`, in physical pixels. Where the
/// platform does not report one, the whole monitor minus a safety margin.
pub(super) fn work_area(window: &Window) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    let monitor = window.current_monitor()?;
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
        use winit::platform::windows::MonitorHandleExtWindows;

        let handle = HMONITOR(monitor.hmonitor() as *mut core::ffi::c_void);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a live, correctly sized `MONITORINFO`; a stale
        // monitor handle only makes the call fail.
        if unsafe { GetMonitorInfoW(handle, &raw mut info) }.as_bool() {
            let rect = info.rcWork;
            return Some((
                PhysicalPosition::new(rect.left, rect.top),
                PhysicalSize::new(
                    u32::try_from(rect.right - rect.left).unwrap_or(0),
                    u32::try_from(rect.bottom - rect.top).unwrap_or(0),
                ),
            ));
        }
    }
    let size = monitor.size();
    Some((
        monitor.position(),
        PhysicalSize::new(size.width / 100 * 96, size.height / 100 * 90),
    ))
}

/// Inner size (logical px) that fits `content` inside the largest inner size
/// the screen allows. The content scrolls when it is capped.
pub(super) fn content_window_size(content: (f64, f64), max_inner: (f64, f64)) -> (f64, f64) {
    let width = content.0.ceil().min(max_inner.0.floor());
    let height = content
        .1
        .ceil()
        .max(MIN_INNER_HEIGHT)
        .min(max_inner.1.floor());
    (width, height)
}

/// Width (logical px) the content proved to need: when it spilled `overflow`
/// past the width it was laid out in, the window has to be that much wider than
/// it is now. Never shrinks, so the size does not oscillate once it fits.
pub(super) fn measured_width_floor(floor: f64, inner_width: f64, overflow: f64) -> f64 {
    if overflow > 0.5 {
        floor.max(inner_width + overflow)
    } else {
        floor
    }
}

/// Keeps a window of `size` inside the area that starts at `origin`.
pub(super) fn keep_inside(
    position: (i32, i32),
    size: (i32, i32),
    origin: (i32, i32),
    area: (i32, i32),
) -> (i32, i32) {
    let clamp = |value: i32, size: i32, start: i32, length: i32| {
        value.min(start + length - size).max(start)
    };
    (
        clamp(position.0, size.0, origin.0, area.0),
        clamp(position.1, size.1, origin.1, area.1),
    )
}
