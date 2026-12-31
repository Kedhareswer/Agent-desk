//! Agent Desk's own pointer.
//!
//! Windows has one mouse cursor, and it belongs to the user. When Agent Desk
//! acts, a separate arrow labelled "Agent Desk" glides to the spot instead,
//! so it is always clear who is doing what. The click itself is done through
//! UI Automation where possible (no cursor involved); otherwise the real
//! cursor jumps there for a moment and straight back (see `uia::at_point`).
//!
//! The pointer is the click-through "pointer" window. Its arrow tip is the
//! window's top-left corner, placed one pixel past the target, so the target
//! itself is never covered by our own window.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition};

static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The generation a "show me where" pointer is being held at (0: none).
static HELD: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Where the pointer last went, for actions without a target (scrolling).
pub fn last() -> Option<(i32, i32)> {
    *LAST.lock().unwrap()
}

/// Glide the pointer to a screen point (physical pixels) and wait until it
/// is there, so the user sees where the next step happens before it does.
pub fn glide(app: &AppHandle, x: i32, y: i32) {
    *LAST.lock().unwrap() = Some((x, y));
    GENERATION.fetch_add(1, Ordering::SeqCst);
    unring(app);
    let Some(win) = window(app, "pointer") else {
        return;
    };
    let to = (x + 1, y + 1);
    let from = if win.is_visible().unwrap_or(false) {
        win.outer_position().map(|p| (p.x, p.y)).unwrap_or(to)
    } else {
        // It comes off the user's own cursor, then goes its own way.
        let (cx, cy) = crate::uia::cursor_pos();
        let _ = win.set_position(PhysicalPosition::new(cx + 1, cy + 1));
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
        (cx + 1, cy + 1)
    };
    let pace = Pace::parse(
        &app.state::<crate::App>()
            .settings
            .lock()
            .unwrap()
            .pointer_speed,
    );
    let steps = path(from, to, pace);
    // What it says goes along beside it.
    let caption = crate::caption::follow(app, to);
    for (px, py) in steps {
        let _ = win.set_position(PhysicalPosition::new(px, py));
        if let Some(caption) = &caption {
            caption.at((px, py));
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

/// The pointer stays where it last worked for as long as Agent Desk is
/// working (it is hidden when the answer ends, see `crate::working`), so
/// the user can see who is busy. This only hides it if a step leaves it
/// standing much longer than that.
pub fn hide_soon(app: &AppHandle) {
    let generation = GENERATION.load(Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        if GENERATION.load(Ordering::SeqCst) == generation {
            hide(&app);
        }
    });
}

/// Most requests need no pointer and no highlight, so their webviews are
/// made the first time they are used.
pub fn window(app: &AppHandle, label: &str) -> Option<tauri::WebviewWindow> {
    app.get_webview_window(label).or_else(|| {
        let config = app.config().app.windows.iter().find(|w| w.label == label)?;
        let protected = app
            .state::<crate::App>()
            .settings
            .lock()
            .ok()?
            .hide_from_capture;
        tauri::WebviewWindowBuilder::from_config(app, config)
            .ok()?
            .content_protected(protected)
            .build()
            .ok()
    })
}

/// How far the highlight's window reaches past the control on each side.
const RING_MARGIN: i32 = 8;

/// The highlight's window for a control centred on `centre` (physical
/// pixels): position and size. A bare point gets a small square, and a
/// very large control (a whole pane) is not outlined edge to edge.
pub fn ring_rect(centre: (i32, i32), size: (i32, i32)) -> (i32, i32, u32, u32) {
    let w = size.0.clamp(40, 900) + 2 * RING_MARGIN;
    let h = size.1.clamp(40, 500) + 2 * RING_MARGIN;
    (centre.0 - w / 2, centre.1 - h / 2, w as u32, h as u32)
}

/// Outline the control the pointer is showing. Click-through, and taken
/// away with the pointer (`hide`) or as soon as anything else happens
/// (`unring`), so it never sits over something Agent Desk reads or clicks.
pub fn ring(app: &AppHandle, centre: (i32, i32), size: (i32, i32)) {
    let Some(win) = window(app, "ring") else {
        return;
    };
    let (x, y, w, h) = ring_rect(centre, size);
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.set_size(tauri::PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    let _ = win.show();
}

pub fn unring(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("ring") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        }
    }
}

/// Keep the pointer where it is after the answer ends, for a step that
/// only shows the user where something is. It goes away on the next glide,
/// on Stop, or after 20 seconds.
pub fn hold(app: &AppHandle) {
    HELD.store(GENERATION.load(Ordering::SeqCst), Ordering::SeqCst);
    hide_soon(app);
}

/// The work has ended: hide the pointer unless it is being held to show
/// the user something.
pub fn release(app: &AppHandle) {
    let held = HELD.load(Ordering::SeqCst);
    if held != 0 && held == GENERATION.load(Ordering::SeqCst) {
        return;
    }
    hide(app);
}

pub fn hide(app: &AppHandle) {
    HELD.store(0, Ordering::SeqCst);
    GENERATION.fetch_add(1, Ordering::SeqCst);
    *LAST.lock().unwrap() = None;
    if let Some(win) = app.get_webview_window("pointer") {
        let _ = win.hide();
    }
    unring(app);
}

/// How fast the pointer glides, from the "Pointer speed" setting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pace {
    Slow,
    Normal,
    Fast,
}

impl Pace {
    /// Anything unknown (an older settings file) is the normal pace.
    pub fn parse(setting: &str) -> Pace {
        match setting.trim() {
            "slow" => Pace::Slow,
            "fast" => Pace::Fast,
            _ => Pace::Normal,
        }
    }

    /// The fewest and most 12 ms steps one glide takes.
    fn steps(self) -> (f64, f64) {
        match self {
            Pace::Slow => (40.0, 80.0),
            Pace::Normal => (18.0, 40.0),
            Pace::Fast => (7.0, 14.0),
        }
    }
}

/// Positions for an eased glide: quick start, gentle stop. At the normal
/// pace 18 to 40 steps of 12 ms, so it takes about a fifth to half a
/// second: slow enough to follow with the eye, quick enough not to hold the
/// task up. Slow takes about twice as long (0.5 to 1 s), fast about a third
/// (0.08 to 0.17 s).
pub fn path(from: (i32, i32), to: (i32, i32), pace: Pace) -> Vec<(i32, i32)> {
    let (dx, dy) = ((to.0 - from.0) as f64, (to.1 - from.1) as f64);
    let distance = (dx * dx + dy * dy).sqrt();
    if distance < 1.0 {
        return vec![to];
    }
    let (fewest, most) = pace.steps();
    let steps = (distance / 25.0).clamp(fewest, most) as i32;
    (1..=steps)
        .map(|s| {
            let t = s as f64 / steps as f64;
            let t = 1.0 - (1.0 - t).powi(3);
            (
                from.0 + (dx * t).round() as i32,
                from.1 + (dy * t).round() as i32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{path, ring_rect, Pace};

    #[test]
    fn the_pointer_speed_setting_changes_only_how_long_the_glide_takes() {
        let len = |pace| path((0, 0), (2000, 900), pace).len();
        assert!(len(Pace::Fast) < len(Pace::Normal) && len(Pace::Normal) < len(Pace::Slow));
        assert!(
            len(Pace::Fast) * 12 <= 170,
            "fast is under a fifth of a second"
        );
        for pace in [Pace::Slow, Pace::Normal, Pace::Fast] {
            assert_eq!(*path((3, 4), (640, 480), pace).last().unwrap(), (640, 480));
        }
        assert_eq!(Pace::parse("fast"), Pace::Fast);
        assert_eq!(Pace::parse("slow"), Pace::Slow);
        assert_eq!(Pace::parse(""), Pace::Normal);
        assert_eq!(Pace::parse("warp"), Pace::Normal);
    }

    #[test]
    fn the_glide_ends_on_the_target_and_eases_out() {
        let p = path((0, 0), (800, 0), Pace::Normal);
        assert_eq!(*p.last().unwrap(), (800, 0));
        assert!(p.len() >= 18 && p.len() <= 40);
        // Bigger steps first, smaller at the end.
        assert!(p[0].0 > p[p.len() - 1].0 - p[p.len() - 2].0);
        assert!(p.windows(2).all(|w| w[1].0 >= w[0].0));
        assert_eq!(path((5, 5), (5, 5), Pace::Normal), vec![(5, 5)]);
    }

    #[test]
    fn the_highlight_surrounds_the_control_with_a_margin() {
        // A 100 x 30 button centred on (500, 300).
        assert_eq!(ring_rect((500, 300), (100, 30)), (442, 272, 116, 56));
        // A bare point gets a small square around it.
        assert_eq!(ring_rect((500, 300), (0, 0)), (472, 272, 56, 56));
        // A whole pane is not outlined edge to edge.
        let (_, _, w, h) = ring_rect((960, 540), (1900, 1000));
        assert_eq!((w, h), (916, 516));
    }
}
