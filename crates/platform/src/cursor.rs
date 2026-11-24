//! The mouse position in screen pixels, for when the windowing layer has none.
//!
//! While files are dragged in from the OS file manager, winit delivers no cursor events on Windows
//! or macOS (it only reports hovered and dropped files), so the UI cannot learn where a drop landed.
//!
//! This is the one non-media OS call in this crate: `crates/platform` is the only crate allowed
//! `unsafe` (AGENTS.md rule 13, `unsafe`, ADR 0001), so the single `GetCursorPos` call lives here rather than
//! in the UI. macOS needs no `unsafe`: the `objc2-core-graphics` `CGEvent` calls are safe wrappers.
//! Both are read-only, have a safe `Option`-returning API, and every other platform (and a failed
//! call) falls back to the last pointer position egui saw. Drop this once winit reports the
//! pointer position during an OS drag-and-drop.
//!
//! Units: the result is in the physical pixels winit gives the window's inner position in, so the
//! UI divides it by its pixels per point and subtracts the window's origin in points.
//! - Windows: `GetCursorPos` is already in virtual-screen physical pixels. With monitors of mixed
//!   DPI the cursor and the window's origin can be in different pixel scales, so the point can be off
//!   when the window spans two such monitors.
//! - macOS: Core Graphics reports global display points (origin at the top left of the main display,
//!   y down), the space winit places the window in before scaling it by the window's backing scale
//!   factor. Scaling the cursor by that same factor keeps the two in one space, so the point is exact
//!   on Retina and on mixed-scale monitor setups alike, wherever the window and the cursor are.

/// The cursor's position on the virtual screen in physical pixels, or `None` where the OS cannot
/// say or this platform's windowing layer already reports it during a drag.
///
/// `window_scale` is the window's native pixels per point (winit's scale factor, egui's
/// `native_pixels_per_point`, not its zoomed `pixels_per_point`). Windows reports physical pixels
/// already and ignores it; macOS reports points and scales them by it.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn cursor_screen_position(_window_scale: f32) -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a valid, writable POINT for the duration of the call.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// The cursor's position on the virtual screen in physical pixels, or `None` where the OS cannot
/// say or this platform's windowing layer already reports it during a drag.
///
/// `window_scale` is the window's native pixels per point (winit's scale factor, egui's
/// `native_pixels_per_point`, not its zoomed `pixels_per_point`). Windows reports physical pixels
/// already and ignores it; macOS reports points and scales them by it.
#[cfg(target_os = "macos")]
pub fn cursor_screen_position(window_scale: f32) -> Option<(i32, i32)> {
    use objc2_core_graphics::CGEvent;
    // An event made without a source carries the current cursor location, also while another
    // app (Finder) runs a drag session. No permission is needed to read it.
    let event = CGEvent::new(None)?;
    let p = CGEvent::location(Some(&event));
    points_to_physical_px((p.x, p.y), f64::from(window_scale))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn cursor_screen_position(_window_scale: f32) -> Option<(i32, i32)> {
    None
}

/// A point in global display points as physical pixels at `scale` pixels per point, rounded to the
/// nearest pixel. `None` for a scale that is not a finite positive number, or a point that is not
/// finite or does not fit in `i32` pixels.
pub fn points_to_physical_px(points: (f64, f64), scale: f64) -> Option<(i32, i32)> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let px = |v: f64| {
        let p = (v * scale).round();
        (p.is_finite() && p >= f64::from(i32::MIN) && p <= f64::from(i32::MAX)).then_some(p as i32)
    };
    Some((px(points.0)?, px(points.1)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_points_become_twice_as_many_pixels() {
        assert_eq!(points_to_physical_px((640.0, 400.0), 2.0), Some((1280, 800)));
        // Core Graphics reports fractional points on Retina; they round to the nearest pixel.
        assert_eq!(points_to_physical_px((640.5, 400.25), 2.0), Some((1281, 801)));
        assert_eq!(points_to_physical_px((640.0, 400.0), 1.0), Some((640, 400)));
        assert_eq!(points_to_physical_px((100.0, 10.0), 1.5), Some((150, 15)));
    }

    #[test]
    fn displays_left_of_or_above_the_main_display_give_negative_pixels() {
        // A second display to the left of / above the main one has negative global points.
        assert_eq!(points_to_physical_px((-1440.0, -200.5), 2.0), Some((-2880, -401)));
    }

    #[test]
    fn hostile_scales_and_points_give_none_instead_of_garbage() {
        for scale in [0.0, -2.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(points_to_physical_px((10.0, 20.0), scale), None, "scale {scale}");
        }
        for p in [(f64::NAN, 0.0), (0.0, f64::INFINITY), (f64::MAX, 0.0), (0.0, -3.0e9)] {
            assert_eq!(points_to_physical_px(p, 2.0), None, "point {p:?}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_the_cursor_without_panicking_and_rejects_a_hostile_scale() {
        // Whether a position comes back depends on a window server session (none on some CI
        // runners), so only the hostile scale has a fixed answer.
        let _ = cursor_screen_position(2.0);
        assert_eq!(cursor_screen_position(f32::NAN), None);
        assert_eq!(cursor_screen_position(0.0), None);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    #[test]
    fn other_platforms_leave_it_to_the_windowing_layer() {
        assert_eq!(cursor_screen_position(1.0), None);
    }
}
