// Agent Desk: a small always-available AI overlay for the desktop.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod actlog;
mod audio;
mod backend;
mod caption;
mod dock;
mod draw;
mod files;
mod handsfree;
mod hotkey;
mod local;
mod loops;
mod mcp;
mod passthrough;
mod phone;
mod platform;
mod pointer;
mod quick;
mod recovery;
mod remote;
mod schedule;
mod settings;
mod setup;
mod stt;
mod tasks;
mod uia;
mod update;

use backend::{AiEvent, Ask, Engine};
use dock::Rect;
use hotkey::Gesture;
use serde::Serialize;
use settings::Settings;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow,
    WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Shortcut, ShortcutState};

/// Height of the notch in logical pixels: the part that stays put on a side
/// edge while the answer panel grows below it.
const NOTCH_HEIGHT: f64 = 58.0;
const MAX_WIDTH: f64 = 640.0;
const MAX_HEIGHT: f64 = 640.0;
/// Long edge of the screenshot sent to the model.
pub(crate) const SHOT_MAX_EDGE: u32 = 1568;
/// Holding the wake keys for less than this is a tap (open to type);
/// longer is speech.
const TAP_MS: u64 = 280;
/// A hold this short with no speech in it was a slow tap, not talking.
const SLOW_TAP_MS: u64 = 900;
/// Pastes the latest answer into the app in front, without touching the overlay.
const INSERT_SHORTCUT: &str = "Ctrl+Alt+Enter";

/// How a screenshot the AI saw maps back to the screen, so it can click
/// at x/y in that picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ShotGeom {
    left: i32,
    top: i32,
    /// Size of the picture the AI got.
    width: u32,
    height: u32,
    /// Screen pixels per picture pixel.
    scale: f64,
}

impl ShotGeom {
    fn new(origin: (i32, i32), w: u32, h: u32) -> Self {
        let long = w.max(h).max(1);
        let scale = if long > SHOT_MAX_EDGE {
            long as f64 / SHOT_MAX_EDGE as f64
        } else {
            1.0
        };
        Self {
            left: origin.0,
            top: origin.1,
            width: (w as f64 / scale) as u32,
            height: (h as f64 / scale) as u32,
            scale,
        }
    }
    fn to_screen(self, x: i32, y: i32) -> (i32, i32) {
        (
            self.left + (x as f64 * self.scale).round() as i32,
            self.top + (y as f64 * self.scale).round() as i32,
        )
    }
}

/// What was on screen when the assistant was called.
#[derive(Default)]
struct Snapshot {
    foreground: platform::Foreground,
    screen_available: bool,
    /// Taken at wake, while the user is still speaking, so sending does not
    /// wait for it. Dropped unused when the request is handled on the device.
    shot: Option<platform::RawImage>,
}

/// A push-to-talk recording in progress.
struct Talk {
    id: u64,
    recording: audio::Recording,
    /// Whether "Listening" has been shown for it yet.
    shown: Arc<AtomicBool>,
}

/// "Work with me" live mode while it is running.
struct LiveSession {
    stop: Arc<AtomicBool>,
    _listeners: Vec<audio::Listener>,
}

/// Hands-free while it is running: the microphone listener, and the way
/// into its loop (sentences, or text from the development script).
struct HandsFree {
    stop: Arc<AtomicBool>,
    input: std::sync::mpsc::Sender<Spoken>,
    _listener: Option<audio::Listener>,
}

enum Spoken {
    Audio(Vec<f32>),
    /// Already words (development builds only).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    Text(String),
}

/// The screen the overlay is on: its usable area, full bounds and scale.
#[derive(Clone, Copy)]
struct Screen {
    work: Rect,
    full: Rect,
    scale: f64,
}

struct App {
    dir: PathBuf,
    /// The request being answered, kept on disk until it finishes.
    task: Mutex<Option<recovery::Pending>>,
    /// Agent Desk is acting on the computer in the current answer.
    acting: AtomicBool,
    /// Highest turn whose answer has finished.
    finished_turn: AtomicU64,
    /// A request left unfinished when the app last closed, not yet offered.
    recovered: Mutex<Option<recovery::Pending>>,
    /// Actions waiting for the user's OK, by action id.
    pending: Mutex<HashMap<u64, std::sync::mpsc::Sender<tasks::Decision>>>,
    desktop: Mutex<()>,
    /// An open or switch waiting for the user to pick which app or window.
    local_pick: Mutex<Option<local::PendingPick>>,
    /// Last on-device open: recognition, dispatch, and window-ready, apart.
    last_local_timing: Mutex<Option<local::LocalTiming>>,
    /// Last on-device transcription, in microseconds.
    last_voice_us: AtomicU64,
    verified_draft: Mutex<Option<(u64, isize, String, String)>>,
    preview_turn: AtomicU64,
    last_teams_send: AtomicU64,
    /// A Teams send that was started and not confirmed finished.
    send_notice: Mutex<Option<recovery::PendingSend>>,
    action_ids: AtomicU64,
    /// The user's files or clipboard were read in this conversation, so
    /// links ask first (they could carry the data off).
    private_data: AtomicBool,
    /// Files, folders or the clipboard (not just the screen) were read in
    /// this conversation, so typing and filling ask too.
    local_data: AtomicBool,
    /// Steps of the current request, to notice the AI going in circles.
    loop_guard: Mutex<loops::Guard>,
    /// The turn a schedule or a phone started; in careful mode, and always
    /// for a phone, every step in it asks first.
    scheduled_turn: AtomicU64,
    /// Where typing and key presses go; 0 means "the window in front".
    target: Mutex<isize>,
    schedules: Mutex<Vec<schedule::Schedule>>,
    /// The last list from find_on_screen, and when it was made.
    elements: Mutex<(Vec<uia::Element>, Option<Instant>, isize)>,
    /// Where the last screenshot the AI saw sits on screen.
    shot: Mutex<Option<(ShotGeom, isize)>>,
    settings: Mutex<Settings>,
    engine: Engine,
    speech: stt::Transcriber,
    /// The phone link (off unless turned on in Settings).
    phone: phone::Phone,
    /// Only one model download at a time.
    model_download: Mutex<()>,
    /// Set while someone is waiting on the model download and wants to see
    /// its progress. The download may have been started quietly (while the
    /// user was still holding the keys), so the downloader checks this on
    /// every tick instead of deciding once at the start.
    show_download: AtomicBool,
    /// Last download percentage, so a waiter can show it straight away.
    download_pct: AtomicU8,
    /// The speech model the setup screen asked to download, while it runs.
    downloading: Mutex<Option<String>>,
    snapshot: Mutex<Snapshot>,
    insert_target: Mutex<platform::Foreground>,
    talk: Mutex<Option<Talk>>,
    talk_ids: AtomicU64,
    shortcut_down: Mutex<Option<Instant>>,
    screen: Mutex<Option<Screen>>,
    /// Overlay size last requested by the interface, in logical pixels.
    size: Mutex<(f64, f64)>,
    /// Where the overlay was last put by the app itself, to tell the app's
    /// own moves from the user dragging it.
    placed: Mutex<(i32, i32)>,
    moves: AtomicU64,
    shown_at: Mutex<Instant>,
    capture_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    live: Mutex<Option<LiveSession>>,
    live_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    hands_free: Mutex<Option<HandsFree>>,
    hands_free_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    updates: update::Updates,
    update_item: Mutex<Option<MenuItem<tauri::Wry>>>,
}

#[derive(Serialize, Clone)]
struct WakeInfo {
    title: String,
    process: String,
    has_screen: bool,
    /// True when the overlay has keyboard focus (opened to type).
    typing: bool,
}

#[derive(Serialize, Clone)]
struct Phase {
    /// "listening" | "transcribing" | "preparing" | "cancelled" | "error"
    phase: &'static str,
    text: String,
}

#[derive(Serialize, Clone)]
struct Asked {
    turn: u64,
    text: String,
    /// A live-mode check-in: show the answer only if there is one.
    quiet: bool,
    /// A scheduled task: it starts a fresh conversation.
    scheduled: bool,
}

#[derive(Serialize, Clone)]
struct Heard {
    who: &'static str,
    text: String,
}

fn is_live(app: &AppHandle) -> bool {
    app.state::<App>().live.lock().unwrap().is_some()
}

fn is_hands_free(app: &AppHandle) -> bool {
    app.state::<App>().hands_free.lock().unwrap().is_some()
}

fn overlay(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn own_hwnd(_win: &WebviewWindow) -> isize {
    #[cfg(windows)]
    {
        _win.hwnd().map(|h| h.0 as isize).unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        0
    }
}

fn phase(app: &AppHandle, phase: &'static str, text: impl Into<String>) {
    let _ = app.emit_to(
        "main",
        "phase",
        Phase {
            phase,
            text: text.into(),
        },
    );
}

/* ---------- placing the overlay ---------- */

fn screen_under_cursor(app: &AppHandle, win: &WebviewWindow) -> Option<Screen> {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| win.primary_monitor().ok().flatten())?;
    Some(to_screen(&monitor))
}

fn to_screen(m: &tauri::Monitor) -> Screen {
    let area = m.work_area();
    Screen {
        work: Rect {
            x: area.position.x,
            y: area.position.y,
            w: area.size.width as i32,
            h: area.size.height as i32,
        },
        full: Rect {
            x: m.position().x,
            y: m.position().y,
            w: m.size().width as i32,
            h: m.size().height as i32,
        },
        scale: m.scale_factor(),
    }
}

/// Size the overlay to what the interface asked for and dock it.
fn place_overlay(app: &AppHandle) {
    let Some(win) = overlay(app) else { return };
    let state = app.state::<App>();
    let Some(screen) = *state.screen.lock().unwrap() else {
        return;
    };
    let (w, h) = *state.size.lock().unwrap();
    let (edge, along) = {
        let s = state.settings.lock().unwrap();
        (s.dock_edge, s.dock_along)
    };
    let size = (
        (w * screen.scale).round() as i32,
        (h * screen.scale).round() as i32,
    );
    let grip = (NOTCH_HEIGHT * screen.scale) as i32;
    let (x, y) = dock::place(edge, along, size, screen.work, grip);
    *state.placed.lock().unwrap() = (x, y);
    let _ = win.set_size(LogicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

/// The user let go of the overlay after dragging it: snap to the nearest edge.
fn finish_drag(app: &AppHandle) {
    let Some(win) = overlay(app) else { return };
    // Minimizing or hiding also moves the window (far off screen); that is
    // not the user choosing a new place for it.
    if win.is_minimized().unwrap_or(false) || !win.is_visible().unwrap_or(false) {
        return;
    }
    let state = app.state::<App>();
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return;
    };
    let screen = win.current_monitor().ok().flatten().map(|m| to_screen(&m));
    // Off every monitor: not a drop the user made.
    let Some(screen) = screen else { return };
    *state.screen.lock().unwrap() = Some(screen);
    let grip = (NOTCH_HEIGHT * screen.scale) as i32;
    let dropped = Rect {
        x: pos.x,
        y: pos.y,
        w: size.width as i32,
        h: size.height as i32,
    };
    let (edge, along) = dock::snap(dropped, screen.work, grip);
    let updated = {
        let mut s = state.settings.lock().unwrap();
        s.dock_edge = edge;
        s.dock_along = along;
        s.clone()
    };
    let _ = updated.save(&state.dir);
    place_overlay(app);
    let _ = app.emit("settings-changed", updated);
}

/* ---------- showing and hiding ---------- */

/// Ask WebView2 to give back memory while a window is hidden, and to use
/// its normal amount again when it is shown. The notch is idle most of the
/// time, so this keeps the tray app light.
fn webview_memory(_win: &WebviewWindow, _low: bool) {
    #[cfg(windows)]
    {
        let low = _low;
        let _ = _win.with_webview(move |view| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            };
            // webview2-com is built on its own windows-core, so its
            // interfaces cast with that crate's trait, not ours.
            use webview2_core::Interface;
            if let Ok(core) = view.controller().CoreWebView2() {
                if let Ok(v19) = core.cast::<ICoreWebView2_19>() {
                    let _ = v19.SetMemoryUsageTargetLevel(if low {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                    } else {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                    });
                }
            }
        });
    }
}

fn hide_overlay(app: &AppHandle) {
    live_stop(app);
    if let Some(win) = overlay(app) {
        let _ = win.hide();
        webview_memory(&win, true);
    }
    if let Ok(sc) = INSERT_SHORTCUT.parse::<Shortcut>() {
        let _ = app.global_shortcut().unregister(sc);
    }
    glow(app, false);
}

/// Remember what the user is looking at, before the overlay appears.
/// Returns None when the overlay itself is in front (nothing new to see).
fn capture_context(app: &AppHandle) -> Option<WakeInfo> {
    let win = overlay(app)?;
    let state = app.state::<App>();
    let include_screen = state.settings.lock().unwrap().include_screen;
    let foreground = platform::foreground();
    if platform::is_own(foreground.hwnd) {
        return None;
    }
    if let Some(screen) = screen_under_cursor(app, &win) {
        *state.screen.lock().unwrap() = Some(screen);
    }
    let screen_available = include_screen && foreground.hwnd != 0;
    let shot = if screen_available {
        platform::capture_monitor(foreground.hwnd)
    } else {
        None
    };
    let info = WakeInfo {
        title: foreground.title.clone(),
        process: foreground.process.clone(),
        has_screen: screen_available,
        typing: false,
    };
    *state.snapshot.lock().unwrap() = Snapshot {
        foreground,
        screen_available,
        shot,
    };
    Some(info)
}

/// Show the overlay. With `typing` it takes keyboard focus; without, it
/// appears without disturbing the app the user is in.
fn show_overlay(app: &AppHandle, typing: bool, info: Option<WakeInfo>) {
    let Some(win) = overlay(app) else { return };
    let state = app.state::<App>();
    if state.screen.lock().unwrap().is_none() {
        *state.screen.lock().unwrap() = screen_under_cursor(app, &win);
    }
    let _ = win.set_focusable(typing);
    // "Show desktop" (Win + D) minimizes every window, the notch included.
    // It has no taskbar button, so nothing else would ever bring it back.
    if win.is_minimized().unwrap_or(false) {
        let _ = win.unminimize();
    }
    place_overlay(app);
    *state.shown_at.lock().unwrap() = Instant::now();
    webview_memory(&win, false);
    let _ = win.show();
    if typing {
        let _ = win.set_focus();
        platform::force_foreground(own_hwnd(&win));
    }
    if let Ok(sc) = INSERT_SHORTCUT.parse::<Shortcut>() {
        let shortcuts = app.global_shortcut();
        if !shortcuts.is_registered(sc) {
            let _ = shortcuts.register(sc);
        }
    }
    match info {
        Some(mut info) => {
            info.typing = typing;
            let _ = app.emit_to("main", "wake", info);
        }
        None => {
            let _ = app.emit_to("main", "refocus", typing);
        }
    }

    // Start the AI process now, while the user is still speaking or typing.
    // A request handled on the device simply leaves it warm for the next one.
    let app2 = app.clone();
    std::thread::spawn(move || prewarm(&app2));
}

fn prewarm(app: &AppHandle) {
    let state = app.state::<App>();
    let live = is_live(app);
    let s = state.settings.lock().unwrap().clone();
    state.engine.prewarm(
        &s.provider,
        &s.claude_model,
        &s.claude_path,
        live,
        s.actions_enabled && !live,
    );
}

/// A tap of the wake keys: open to type, or hide if already typing.
fn toggle_overlay(app: &AppHandle) {
    let Some(win) = overlay(app) else { return };
    let visible = win.is_visible().unwrap_or(false);
    let focused = win.is_focused().unwrap_or(false);
    // In the middle of a task: say something about it.
    if app.state::<App>().engine.is_busy() && caption::can_reply() {
        caption::caption_open(app.clone());
        return;
    }
    if visible && focused {
        hide_overlay(app);
    } else {
        let info = capture_context(app);
        show_overlay(app, true, info);
    }
}

/// The soft light around the screen edge while listening.
fn glow(app: &AppHandle, on: bool) {
    glow_mode(app, on.then_some("listening"));
}

/// Agent Desk is acting on the computer (true), or has finished (false):
/// the screen edge glows in the working colour meanwhile, and its pointer
/// goes away at the end.
pub fn working(app: &AppHandle, on: bool) {
    let state = app.state::<App>();
    if state.acting.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if on {
        glow_mode(app, Some("acting"));
    } else {
        // The pointer stays while its last words are read, or while it was
        // left to show the user something.
        if !caption::finish(app) {
            pointer::release(app);
        }
        glow_mode(app, None);
    }
}

/// The screen-edge glow: "listening", "acting" or off.
fn glow_mode(app: &AppHandle, mode: Option<&'static str>) {
    let Some(win) = app.get_webview_window("glow") else {
        return;
    };
    let state = app.state::<App>();
    if let Some(mode) = mode {
        if !state.settings.lock().unwrap().edge_glow {
            return;
        }
        if let Some(screen) = *state.screen.lock().unwrap() {
            let _ = win.set_position(PhysicalPosition::new(screen.full.x, screen.full.y));
            let _ = win.set_size(PhysicalSize::new(
                screen.full.w as u32,
                screen.full.h as u32,
            ));
        }
        let _ = win.set_ignore_cursor_events(true);
        webview_memory(&win, false);
        let _ = win.show();
        let _ = app.emit_to("glow", "glow", mode);
    } else if win.is_visible().unwrap_or(false) {
        let _ = app.emit_to("glow", "glow", false);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(450));
            let _ = win.hide();
            webview_memory(&win, true);
        });
    }
}

/* ---------- asking ---------- */

/// Send a request the user made. It is remembered until its answer has
/// finished, so it can be continued if the app or the AI process dies
/// part-way (see recovery.rs).
fn send_question(app: &AppHandle, prompt: &str, with_screen: bool) -> Result<u64, String> {
    let state = app.state::<App>();
    *state.insert_target.lock().unwrap() = state.snapshot.lock().unwrap().foreground.clone();
    // An explicit open, launch or switch is carried out here. Anything else,
    // including "how do I open…" and "open X and explain…", falls through.
    // The screenshot is taken only on that fall-through, inside send_raw.
    if !is_live(app) {
        let started = Instant::now();
        let saved: Vec<String> = {
            let s = state.settings.lock().unwrap();
            s.commands.iter().map(|c| c.name.clone()).collect()
        };
        if let Some(quick) = quick::parse(prompt, &saved) {
            state.snapshot.lock().unwrap().shot = None;
            return tasks::run_quick(app, quick, false);
        }
        // Never for an app that must ask first: this path cannot ask.
        if let Some(plan) = local::parse(prompt).filter(|p| local::may_run_here(p)) {
            state.snapshot.lock().unwrap().shot = None;
            return local::run(app, plan, started.elapsed());
        }
    }
    send_tracked(app, prompt, prompt, with_screen, false)
}

/// Send a request that was not typed in the notch, and show it there.
pub fn ask_now(app: &AppHandle, text: &str) {
    let info = capture_context(app);
    show_overlay(app, false, info);
    match send_question(app, text, true) {
        Ok(turn) => {
            let _ = app.emit_to(
                "main",
                "asked",
                Asked {
                    turn,
                    text: text.to_string(),
                    quiet: false,
                    scheduled: false,
                },
            );
        }
        Err(e) => {
            dev_log(&format!("could not ask: {e}"));
            phase(app, "error", e);
        }
    }
}

/// `request` is what the user asked; `sent` is what goes to the AI (the same,
/// or with a note that this is another attempt).
fn send_tracked(
    app: &AppHandle,
    request: &str,
    sent: &str,
    with_screen: bool,
    retried: bool,
) -> Result<u64, String> {
    let state = app.state::<App>();
    // Live mode is a running conversation, not one task to come back to.
    if is_live(app) {
        return send_raw(app, sent, with_screen);
    }
    let mut pending = recovery::Pending {
        turn: 0,
        prompt: request.to_string(),
        at: recovery::now(),
        retried,
        check_before_retry: false,
    };
    {
        let mut task = state.task.lock().unwrap();
        recovery::save(&state.dir, &pending);
        *task = Some(pending.clone());
    }
    let result = send_raw(app, sent, with_screen);
    let mut task = state.task.lock().unwrap();
    match &result {
        // Still working on it: remember which answer to wait for.
        Ok(turn) if state.finished_turn.load(Ordering::SeqCst) < *turn => {
            pending.check_before_retry |= task.as_ref().is_some_and(|t| t.check_before_retry);
            pending.turn = *turn;
            recovery::save(&state.dir, &pending);
            *task = Some(pending);
        }
        // Already finished, or never sent.
        _ => {
            recovery::clear(&state.dir);
            *task = None;
        }
    }
    result
}

/// An answer has finished (done, error or stopped): nothing to recover.
/// `u64::MAX` means whatever is in progress.
fn task_finished(app: &AppHandle, turn: u64) {
    let state = app.state::<App>();
    let mut task = state.task.lock().unwrap();
    if turn != u64::MAX {
        state.finished_turn.fetch_max(turn, Ordering::SeqCst);
    }
    if task
        .as_ref()
        .is_some_and(|p| p.turn == turn || turn == u64::MAX)
    {
        recovery::clear(&state.dir);
        *task = None;
    }
}

/// The AI process died in the middle of an answer. Send the request once
/// more to a fresh process; if that was already the second try, say so.
fn answer_lost(app: &AppHandle, event: AiEvent) {
    let state = app.state::<App>();
    let uncertain = state
        .task
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|p| p.turn == event.turn && p.check_before_retry);
    let again = state
        .task
        .lock()
        .unwrap()
        .as_ref()
        .filter(|p| p.turn == event.turn && !p.retried && !p.check_before_retry)
        // A scheduled or phone task is never resent unattended: the resend
        // would be a new turn without the every-step-asks rule.
        .filter(|_| state.scheduled_turn.load(Ordering::SeqCst) != event.turn)
        .cloned();
    let Some(pending) = again else {
        task_finished(app, event.turn);
        let _ = app.emit_to(
            "main",
            "ai",
            AiEvent {
                kind: if uncertain { "uncertain" } else { "error" },
                text: if uncertain {
                    "A desktop step may already have happened. Check the destination before starting another request.".into()
                } else {
                    event.text.clone()
                },
                ..event
            },
        );
        return;
    };
    recovery::log("the AI process stopped during an answer; sending the request again");
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        if app.state::<App>().engine.current_turn() != event.turn {
            return;
        }
        let sent = recovery::retry_prompt(&pending.prompt);
        match send_tracked(&app, &pending.prompt, &sent, false, true) {
            Ok(turn) => {
                let _ = app.emit_to(
                    "main",
                    "asked",
                    Asked {
                        turn,
                        text: pending.prompt.clone(),
                        quiet: false,
                        scheduled: false,
                    },
                );
            }
            Err(message) => {
                let _ = app.emit_to(
                    "main",
                    "ai",
                    AiEvent {
                        turn: event.turn,
                        kind: "error",
                        text: message,
                    },
                );
            }
        }
    });
}

fn send_raw(app: &AppHandle, prompt: &str, with_screen: bool) -> Result<u64, String> {
    let state = app.state::<App>();
    let s = state.settings.lock().unwrap().clone();
    let (title, process, shot, early, shot_window) = {
        let mut snap = state.snapshot.lock().unwrap();
        // The screenshot is sent once; follow-up questions rely on the
        // conversation already containing it.
        (
            snap.foreground.title.clone(),
            snap.foreground.process.clone(),
            std::mem::take(&mut snap.screen_available),
            snap.shot.take(),
            snap.foreground.hwnd,
        )
    };
    let front = platform::foreground().hwnd;
    *state.shot.lock().unwrap() = None;
    let jpeg = if with_screen
        && s.include_screen
        && shot
        && (front == shot_window || platform::is_own(front))
    {
        early
            .or_else(|| platform::capture_monitor(shot_window))
            .and_then(|img| {
                let geom =
                    ShotGeom::new(platform::monitor_origin(shot_window), img.width, img.height);
                let jpeg = platform::to_jpeg(img, SHOT_MAX_EDGE)?;
                // The AI may click at x/y in this picture.
                *state.shot.lock().unwrap() = Some((geom, shot_window));
                Some(jpeg)
            })
    } else {
        None
    };

    let live = is_live(app);
    let tools = s.actions_enabled && !live;
    // A new request may act on the window the user came from.
    *state.target.lock().unwrap() = shot_window;
    let mut text = String::new();
    if !title.is_empty() || !process.is_empty() {
        text.push_str(&format!("[Active window: {title} ({process})]\n"));
    }
    if tools {
        // Needed to schedule "at 5" or "tomorrow" correctly.
        text.push_str(&format!(
            "[Local time: {}]\n",
            schedule::format_stamp(platform::local_stamp())
        ));
    }
    if jpeg.is_some() {
        state.private_data.store(true, Ordering::SeqCst);
        text.push_str("[A screenshot of my screen is attached.]\n");
    }
    let request = prompt.trim();
    text.push_str(if request.is_empty() {
        "Help me with what is on my screen."
    } else {
        request
    });

    state.engine.ask(Ask {
        prompt: text,
        jpeg,
        provider: s.provider,
        claude_model: s.claude_model,
        claude_path: s.claude_path,
        codex_model: s.codex_model,
        codex_path: s.codex_path,
        live,
        tools,
    })
}

/* ---------- push to talk ---------- */

/// Make sure the speech model is downloaded and in memory.
fn prepare_speech(app: &AppHandle, announce: bool) -> Result<(), String> {
    let state = app.state::<App>();
    let model = state.settings.lock().unwrap().voice_model.clone();
    if !stt::model_ready(&state.dir, &model) {
        if announce {
            state.show_download.store(true, Ordering::SeqCst);
            let pct = state.download_pct.load(Ordering::SeqCst);
            phase(app, "preparing", format!("Downloading speech model {pct}%"));
        }
        let result = (|| {
            let _one_at_a_time = state
                .model_download
                .lock()
                .map_err(|_| "download lock poisoned")?;
            let app2 = app.clone();
            stt::ensure_model(&state.dir, &model, &move |pct| {
                let state = app2.state::<App>();
                state.download_pct.store(pct, Ordering::SeqCst);
                if state.show_download.load(Ordering::SeqCst) {
                    phase(
                        &app2,
                        "preparing",
                        format!("Downloading speech model {pct}%"),
                    );
                }
            })
        })();
        if announce {
            state.show_download.store(false, Ordering::SeqCst);
        }
        result?;
    }
    state.speech.load(&state.dir, &model)
}

/// The wake keys went down: start recording straight away.
fn talk_start(app: &AppHandle) {
    let state = app.state::<App>();
    // Hands-free already hears everything; a second recording would send
    // the same words twice.
    if is_hands_free(app) {
        return;
    }
    let id = {
        let mut slot = state.talk.lock().unwrap();
        if slot.is_some() {
            return;
        }
        let id = state.talk_ids.fetch_add(1, Ordering::SeqCst) + 1;
        let (level_app, last) = (app.clone(), AtomicU64::new(0));
        let started = Instant::now();
        let recording = audio::Recording::start(move |level| {
            // About 25 updates a second is plenty for the meter.
            let now = started.elapsed().as_millis() as u64;
            if now.saturating_sub(last.load(Ordering::Relaxed)) >= 40 {
                last.store(now, Ordering::Relaxed);
                let _ = level_app.emit_to("main", "level", level);
            }
        });
        let shown = Arc::new(AtomicBool::new(false));
        *slot = Some(Talk {
            id,
            recording,
            shown: shown.clone(),
        });
        (id, shown)
    };
    let (id, shown) = id;
    // In the middle of a task the words are about that task, and the window
    // it works in must not be forgotten for whatever is in front now.
    let info = if state.engine.is_busy() {
        None
    } else {
        capture_context(app)
    };

    // Only show "Listening" once it is clearly a hold and not a tap.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(TAP_MS - 60));
        let state = app.state::<App>();
        if state.talk.lock().unwrap().as_ref().map(|t| t.id) != Some(id) {
            return;
        }
        shown.store(true, Ordering::SeqCst);
        show_overlay(&app, false, info);
        phase(&app, "listening", "");
        glow(&app, true);
        // Load the speech model while the user is still talking.
        let _ = prepare_speech(&app, false);
    });
}

/// The wake keys were released after `held_ms`.
/// The keys were let go. Takes the recording at once (so the next press
/// starts a new one), then does the slow part on its own thread.
fn talk_end(app: &AppHandle, held_ms: u64) {
    let state = app.state::<App>();
    let Some(talk) = state.talk.lock().unwrap().take() else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || finish_talk(&app, talk, held_ms));
}

fn finish_talk(app: &AppHandle, talk: Talk, held_ms: u64) {
    let state = app.state::<App>();
    if held_ms < TAP_MS {
        talk.recording.cancel();
        toggle_overlay(app);
        return;
    }
    glow(app, false);
    phase(app, "transcribing", "");
    let mid_task = state.engine.is_busy() && !is_live(app);
    if mid_task && state.acting.load(Ordering::SeqCst) {
        glow_mode(app, Some("acting"));
    }
    let result = (|| -> Result<u64, String> {
        let samples = talk.recording.finish()?;
        if !audio::has_speech(&samples) {
            // A slow tap rather than speech: open the notch for typing
            // instead of complaining that nothing was heard.
            if held_ms < SLOW_TAP_MS {
                phase(app, "cancelled", "");
                if let Some(win) = overlay(app) {
                    if !win.is_focused().unwrap_or(false) {
                        show_overlay(app, true, None);
                    }
                }
                return Ok(0);
            }
            return Err("I didn't hear anything. Hold the keys while you speak.".into());
        }
        prepare_speech(app, true)?;
        phase(app, "transcribing", "");
        let heard = Instant::now();
        let text = state.speech.transcribe(&samples)?;
        state
            .last_voice_us
            .store(heard.elapsed().as_micros() as u64, Ordering::SeqCst);
        if text.is_empty() {
            return Err(
                "I couldn't make out any words. Try again a little closer to the microphone."
                    .into(),
            );
        }
        // Said in the middle of a task: it goes to the AI that is at work.
        if mid_task {
            phase(app, "cancelled", "");
            caption::say(app, &text);
            return Ok(0);
        }
        let turn = send_question(app, &text, true)?;
        let _ = app.emit_to(
            "main",
            "asked",
            Asked {
                turn,
                text,
                quiet: false,
                scheduled: false,
            },
        );
        Ok(turn)
    })();
    match result {
        // The task goes on; only the words were lost.
        Err(message) if mid_task => {
            phase(app, "cancelled", "");
            let _ = app.emit_to("main", "notice", message);
        }
        Err(message) => phase(app, "error", message),
        Ok(_) => {}
    }
}

/// Queue a talk gesture for the worker thread (see `setup`).
static GESTURES: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<Gesture>>> =
    std::sync::OnceLock::new();

fn send_gesture(gesture: Gesture) {
    if let Some(tx) = GESTURES.get() {
        let _ = tx.lock().unwrap().send(gesture);
    }
}

fn talk_cancel(app: &AppHandle) {
    let state = app.state::<App>();
    let talk = state.talk.lock().unwrap().take();
    if let Some(talk) = talk {
        talk.recording.cancel();
        glow(app, false);
        // Nothing to undo on screen if "Listening" never appeared.
        if talk.shown.load(Ordering::SeqCst) {
            phase(app, "cancelled", "");
        }
    }
}

/* ---------- live mode ("work with me") ---------- */

/// How often a fresh screenshot goes along with what was heard.
const LIVE_SHOT_EVERY: Duration = Duration::from_secs(15);

fn set_live_item(app: &AppHandle, on: bool) {
    if let Some(item) = app.state::<App>().live_item.lock().unwrap().as_ref() {
        let _ = item.set_checked(on);
    }
}

fn live_toggle(app: &AppHandle) {
    if is_live(app) {
        live_stop(app);
    } else {
        live_start(app);
    }
}

fn live_stop(app: &AppHandle) {
    let session = app.state::<App>().live.lock().unwrap().take();
    if let Some(session) = session {
        session.stop.store(true, Ordering::SeqCst);
        set_live_item(app, false);
        let _ = app.emit_to("main", "live", false);
    }
}

/// Start following along: listen to the microphone (and, if enabled, the
/// computer's own audio), transcribe each thing that is said, and pass it
/// to the AI together with an occasional screenshot.
fn live_start(app: &AppHandle) {
    hands_free_stop(app);
    let state = app.state::<App>();
    let system_audio = state.settings.lock().unwrap().live_system_audio;
    let info = capture_context(app);

    let (heard, hearing) = std::sync::mpsc::channel::<(&'static str, Vec<f32>)>();
    let mut listeners = Vec::new();
    let mut note = None;

    let listen = |who: &'static str, source: audio::Source, with_meter: bool| {
        let tx = heard.clone();
        let segmenter = Mutex::new(audio::Segmenter::default());
        let (level_app, started, last) = (app.clone(), Instant::now(), AtomicU64::new(0));
        audio::Listener::start(source, move |chunk| {
            if with_meter {
                let now = started.elapsed().as_millis() as u64;
                if now.saturating_sub(last.load(Ordering::Relaxed)) >= 60 {
                    last.store(now, Ordering::Relaxed);
                    let _ = level_app.emit_to("main", "level", audio::loudness(chunk));
                }
            }
            if let Ok(mut seg) = segmenter.lock() {
                for utterance in seg.push(chunk) {
                    let _ = tx.send((who, utterance));
                }
            }
        })
    };
    match listen("Me", audio::Source::Microphone, true) {
        Ok(l) => listeners.push(l),
        Err(e) => {
            show_overlay(app, false, info);
            phase(app, "error", e);
            return;
        }
    }
    if system_audio {
        match listen("Them", audio::Source::System, false) {
            Ok(l) => listeners.push(l),
            Err(e) => note = Some(format!("Only your microphone is being heard. {e}")),
        }
    }

    let stop = Arc::new(AtomicBool::new(false));
    *state.live.lock().unwrap() = Some(LiveSession {
        stop: stop.clone(),
        _listeners: listeners,
    });
    set_live_item(app, true);
    show_overlay(app, false, info);
    let _ = app.emit_to("main", "live", true);
    if let Some(note) = note {
        let _ = app.emit_to("main", "live-note", note);
    }

    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<App>();
        if let Err(e) = prepare_speech(&app, true) {
            phase(&app, "error", e);
            live_stop(&app);
            return;
        }
        let _ = app.emit_to("main", "live", true);
        let mut pending: Vec<String> = Vec::new();
        let mut last_shot: Option<Instant> = None;
        while !stop.load(Ordering::SeqCst) {
            if let Ok((who, samples)) = hearing.recv_timeout(Duration::from_millis(300)) {
                // Speech recognition is slower than speech when several
                // people talk at once; anything said meanwhile waits in the
                // channel and is handled next time round.
                if let Ok(text) = state.speech.transcribe(&samples) {
                    if text.split_whitespace().count() >= 2 {
                        let _ = app.emit_to(
                            "main",
                            "live-heard",
                            Heard {
                                who,
                                text: text.clone(),
                            },
                        );
                        pending.push(format!("{who}: {text}"));
                    }
                }
            }
            // One question at a time: what is heard during an answer goes
            // along with the next one.
            if pending.is_empty() || state.engine.is_busy() || stop.load(Ordering::SeqCst) {
                continue;
            }
            let with_shot = last_shot.is_none_or(|t| t.elapsed() >= LIVE_SHOT_EVERY);
            let shown = pending.last().cloned().unwrap_or_default();
            match send_live(&app, &pending, with_shot) {
                Ok(turn) => {
                    if with_shot {
                        last_shot = Some(Instant::now());
                    }
                    pending.clear();
                    let _ = app.emit_to(
                        "main",
                        "asked",
                        Asked {
                            turn,
                            text: shown,
                            quiet: true,
                            scheduled: false,
                        },
                    );
                }
                Err(e) => {
                    phase(&app, "error", e);
                    live_stop(&app);
                    return;
                }
            }
        }
    });
}

/* ---------- hands-free ("talk, it acts") ---------- */

fn set_hands_free_item(app: &AppHandle, on: bool) {
    if let Some(item) = app.state::<App>().hands_free_item.lock().unwrap().as_ref() {
        let _ = item.set_checked(on);
    }
}

fn hands_free_toggle(app: &AppHandle) {
    if is_hands_free(app) {
        hands_free_stop(app);
    } else {
        hands_free_start(app);
    }
}

fn hands_free_stop(app: &AppHandle) {
    let session = app.state::<App>().hands_free.lock().unwrap().take();
    if let Some(session) = session {
        session.stop.store(true, Ordering::SeqCst);
        set_hands_free_item(app, false);
        let _ = app.emit_to("main", "hands-free", false);
    }
}

/// Listen to the microphone only, and treat each sentence as a request
/// (`handsfree.rs`). Never the computer's audio: other voices must not be
/// able to drive the desktop. Actions, confirmations and every other rule
/// are those of push to talk, because each sentence goes the same way.
fn hands_free_start(app: &AppHandle) {
    live_stop(app);
    let state = app.state::<App>();
    let info = capture_context(app);
    let (input, spoken) = std::sync::mpsc::channel::<Spoken>();
    let tx = input.clone();
    let segmenter = Mutex::new(audio::Segmenter::default());
    SPEAKING.store(false, Ordering::SeqCst);
    let listener = match audio::Listener::start(audio::Source::Microphone, move |chunk| {
        if let Ok(mut seg) = segmenter.lock() {
            if SPEAKING.load(Ordering::SeqCst) {
                *seg = audio::Segmenter::default();
                return;
            }
            for utterance in seg.push(chunk) {
                let _ = tx.send(Spoken::Audio(utterance));
            }
        }
    }) {
        Ok(l) => Some(l),
        // Development builds can still be driven by the script without a
        // microphone.
        Err(e) if cfg!(debug_assertions) && std::env::var("AGENT_DESK_SCRIPT").is_ok() => {
            dev_log(&format!("no microphone: {e}"));
            None
        }
        Err(e) => {
            show_overlay(app, false, info);
            phase(app, "error", e);
            return;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    *state.hands_free.lock().unwrap() = Some(HandsFree {
        stop: stop.clone(),
        input,
        _listener: listener,
    });
    set_hands_free_item(app, true);
    show_overlay(app, false, info);
    let _ = app.emit_to("main", "hands-free", true);
    // The AI is started now, so the first answer is as quick as usual.
    prewarm(app);

    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<App>();
        if let Err(e) = prepare_speech(&app, true) {
            phase(&app, "error", e);
            hands_free_stop(&app);
            return;
        }
        let _ = app.emit_to("main", "hands-free", true);
        let mut waiting: Vec<String> = Vec::new();
        while !stop.load(Ordering::SeqCst) {
            let heard = match spoken.recv_timeout(Duration::from_millis(300)) {
                Ok(Spoken::Audio(samples)) => state.speech.transcribe(&samples).ok(),
                Ok(Spoken::Text(text)) => Some(text),
                Err(_) => None,
            };
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let busy = || {
                state.engine.is_busy()
                    || !state.pending.lock().unwrap().is_empty()
                    || state.local_pick.lock().unwrap().is_some()
                    || state.acting.load(Ordering::SeqCst)
            };
            if let Some(text) = heard {
                match handsfree::classify(&text) {
                    handsfree::Heard::Ignore => {}
                    handsfree::Heard::Stop => {
                        waiting.clear();
                        if busy() {
                            halt(&app);
                            let _ = app.emit_to("main", "stop-request", ());
                        }
                    }
                    handsfree::Heard::Off => {
                        hands_free_stop(&app);
                        break;
                    }
                    handsfree::Heard::Ask(text) => {
                        let _ = app.emit_to("main", "hands-free-heard", &text);
                        // The AI at work hears it now; it does not wait
                        // for the end of the task.
                        if state.engine.is_busy() {
                            caption::say(&app, &text);
                        } else {
                            waiting.push(text);
                        }
                    }
                }
            }
            // One request at a time.
            if waiting.is_empty() || busy() {
                if !waiting.is_empty() {
                    dev_log(&format!(
                        "hands-free waits: busy {} pending {} pick {} acting {}",
                        state.engine.is_busy(),
                        !state.pending.lock().unwrap().is_empty(),
                        state.local_pick.lock().unwrap().is_some(),
                        state.acting.load(Ordering::SeqCst)
                    ));
                    std::thread::sleep(Duration::from_millis(700));
                }
                continue;
            }
            let text = handsfree::join(&waiting);
            waiting.clear();
            dev_log(&format!("hands-free asks: {text}"));
            let info = capture_context(&app);
            show_overlay(&app, false, info);
            match send_question(&app, &text, true) {
                Ok(turn) => {
                    let _ = app.emit_to(
                        "main",
                        "asked",
                        Asked {
                            turn,
                            text,
                            quiet: false,
                            scheduled: false,
                        },
                    );
                }
                Err(e) => {
                    dev_log(&format!("hands-free could not ask: {e}"));
                    phase(&app, "error", e);
                }
            }
        }
    });
}

/// Pass what was just heard to the AI, with the screen as it is now.
fn send_live(app: &AppHandle, lines: &[String], with_shot: bool) -> Result<u64, String> {
    let state = app.state::<App>();
    let s = state.settings.lock().unwrap().clone();
    let foreground = platform::foreground();
    let jpeg = if with_shot && s.include_screen && !platform::is_own(foreground.hwnd) {
        platform::capture_monitor(foreground.hwnd)
            .and_then(|img| platform::to_jpeg(img, SHOT_MAX_EDGE))
    } else {
        None
    };
    let mut text = String::new();
    if !foreground.title.is_empty() {
        text.push_str(&format!(
            "[Active window: {} ({})]\n",
            foreground.title, foreground.process
        ));
    }
    if jpeg.is_some() {
        text.push_str("[A screenshot of my screen right now is attached.]\n");
    }
    text.push_str(&lines.join("\n"));
    state.engine.ask(Ask {
        prompt: text,
        jpeg,
        provider: s.provider,
        claude_model: s.claude_model,
        claude_path: s.claude_path,
        codex_model: s.codex_model,
        codex_path: s.codex_path,
        live: true,
        tools: false,
    })
}

/* ---------- settings ---------- */

/// Apply everything in the settings that has an effect outside the UI.
/// Returns a message when something could not be applied.
fn apply_settings(app: &AppHandle, s: &Settings) -> Option<String> {
    let mut problem = None;

    for label in ["main", "glow", "pointer", "ring", "caption"] {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.set_content_protected(s.hide_from_capture);
        }
    }
    if let Some(item) = app.state::<App>().capture_item.lock().unwrap().as_ref() {
        let _ = item.set_checked(s.hide_from_capture);
    }
    if !s.caption {
        caption::hide(app);
    }

    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    if !s.shortcut.trim().is_empty() {
        match s.shortcut.trim().parse::<Shortcut>() {
            Ok(sc) => {
                if let Err(e) = shortcuts.register(sc) {
                    problem = Some(format!(
                        "Could not register {}: {e}. Another app may be using it.",
                        s.shortcut
                    ));
                }
            }
            Err(e) => problem = Some(format!("{} is not a valid shortcut: {e}", s.shortcut)),
        }
    }
    for extra in [&s.live_shortcut, &s.hands_free_shortcut] {
        if extra.trim().is_empty() {
            continue;
        }
        match extra.trim().parse::<Shortcut>() {
            Ok(sc) => {
                if let Err(e) = shortcuts.register(sc) {
                    problem.get_or_insert(format!(
                        "Could not register {extra}: {e}. Another app may be using it."
                    ));
                }
            }
            Err(e) => {
                problem.get_or_insert(format!("{extra} is not a valid shortcut: {e}"));
            }
        }
    }
    hotkey::set_mode(hotkey::Mode::parse(&s.wake_mode));
    app.state::<App>()
        .engine
        .set_accounts(&s.claude_config_dir, &s.codex_home);
    app.state::<App>().engine.set_independent(s.independent);

    let auto = app.autolaunch();
    if auto.is_enabled().unwrap_or(false) != s.autostart {
        let result = if s.autostart {
            auto.enable()
        } else {
            auto.disable()
        };
        if let Err(e) = result {
            problem.get_or_insert(format!("Could not change start-with-Windows: {e}"));
        }
    }
    place_overlay(app);
    problem
}

#[tauri::command]
fn get_settings(state: State<App>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[derive(Serialize)]
struct SaveResult {
    settings: Settings,
    warning: Option<String>,
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<App>,
    mut settings: Settings,
) -> Result<SaveResult, String> {
    settings.opacity = settings.opacity.clamp(0.3, 1.0);
    settings.dock_along = settings.dock_along.clamp(0.0, 1.0);
    settings.save(&state.dir)?;
    *state.settings.lock().unwrap() = settings.clone();
    let warning = apply_settings(&app, &settings);
    phone::apply(&app);
    // Applying settings re-registers shortcuts, which drops the insert key.
    if overlay(&app).is_some_and(|w| w.is_visible().unwrap_or(false)) {
        if let Ok(sc) = INSERT_SHORTCUT.parse::<Shortcut>() {
            let _ = app.global_shortcut().register(sc);
        }
    }
    Ok(SaveResult { settings, warning })
}

#[derive(Serialize)]
struct Status {
    provider: String,
    cli_found: bool,
    detail: String,
    hook_supported: bool,
    voice_model_ready: bool,
}

/// Whether the chosen CLI is installed, for the hint in the overlay.
#[tauri::command(async)]
fn status(state: State<App>) -> Status {
    let s = state.settings.lock().unwrap().clone();
    let found = if s.provider == "codex" {
        backend::resolve_cli("codex", &s.codex_path)
    } else {
        backend::resolve_cli("claude", &s.claude_path)
    };
    Status {
        provider: s.provider,
        cli_found: found.is_ok(),
        detail: match found {
            Ok(p) => p.display().to_string(),
            Err(e) => e,
        },
        hook_supported: cfg!(windows),
        voice_model_ready: stt::model_ready(&state.dir, &s.voice_model),
    }
}

#[derive(Serialize)]
struct SetupInfo {
    provider: String,
    claude: setup::CliInfo,
    codex: setup::CliInfo,
    speech: Vec<setup::SpeechModel>,
    /// The speech model being downloaded right now, if any.
    downloading: Option<String>,
    download_pct: u8,
    hook_supported: bool,
}

/// Everything the setup screen shows. Both CLIs are checked at once.
#[tauri::command(async)]
fn setup_info(state: State<App>) -> SetupInfo {
    let s = state.settings.lock().unwrap().clone();
    let (cp, cd) = (s.claude_path.clone(), s.claude_config_dir.clone());
    let claude = std::thread::spawn(move || setup::cli_info("claude", &cp, &cd));
    let codex = setup::cli_info("codex", &s.codex_path, &s.codex_home);
    SetupInfo {
        provider: s.provider.clone(),
        claude: claude.join().unwrap_or_default(),
        codex,
        speech: setup::speech_models(&state.dir),
        downloading: state.downloading.lock().unwrap().clone(),
        download_pct: state.download_pct.load(Ordering::SeqCst),
        hook_supported: cfg!(windows),
    }
}

/// The models a provider's CLI offers, for the model list.
#[tauri::command(async)]
fn list_models(state: State<App>, provider: String) -> Vec<setup::ModelChoice> {
    let s = state.settings.lock().unwrap().clone();
    if provider == "codex" {
        setup::codex_models(&s.codex_path, &s.codex_home)
    } else {
        setup::claude_models(&s.claude_model, &state.engine.resolved_model())
    }
}

#[derive(Serialize, Clone)]
struct SpeechProgress {
    model: String,
    pct: u8,
    done: bool,
    error: String,
}

/// Download a speech model in the background, reporting progress.
#[tauri::command]
fn download_speech(app: AppHandle, model: String) -> Result<(), String> {
    if !stt::MODELS.iter().any(|m| m.0 == model) {
        return Err("Unknown speech model.".into());
    }
    let state = app.state::<App>();
    if state.downloading.lock().unwrap().is_some() {
        return Err("A speech model is already downloading.".into());
    }
    *state.downloading.lock().unwrap() = Some(model.clone());
    std::thread::spawn(move || {
        let state = app.state::<App>();
        let report = |pct: u8, done: bool, error: String| {
            let _ = app.emit_to(
                "main",
                "speech-progress",
                SpeechProgress {
                    model: model.clone(),
                    pct,
                    done,
                    error,
                },
            );
        };
        let result = (|| {
            let _one_at_a_time = state
                .model_download
                .lock()
                .map_err(|_| "download lock poisoned".to_string())?;
            let progress_app = app.clone();
            let m = model.clone();
            stt::ensure_model(&state.dir, &model, &move |pct| {
                progress_app
                    .state::<App>()
                    .download_pct
                    .store(pct, Ordering::SeqCst);
                let _ = progress_app.emit_to(
                    "main",
                    "speech-progress",
                    SpeechProgress {
                        model: m.clone(),
                        pct,
                        done: false,
                        error: String::new(),
                    },
                );
            })
            .map(|_| ())
        })();
        *state.downloading.lock().unwrap() = None;
        match result {
            Ok(()) => report(100, true, String::new()),
            Err(e) => report(0, true, e),
        }
    });
    Ok(())
}

#[tauri::command(async)]
fn ask(app: AppHandle, prompt: String, with_screen: bool) -> Result<u64, String> {
    send_question(&app, &prompt, with_screen)
}

#[tauri::command(async)]
fn stop(app: AppHandle) {
    halt(&app);
}

/// Development builds only, never a release: drive the real app from a
/// text file, so a feature can be tried and filmed end to end without a
/// microphone or a hand on the notch. Start with
/// `AGENT_DESK_SCRIPT=<file> npm run dev`, then append lines to the file:
///
///   ask <request>    as if typed into the notch
///   type <request>   the same with the keyboard focus in the notch
///   say <words>      as if said or written in the middle of a task
///   reply            press Reply in the caption
///   allow | deny     answer the step that is waiting
///   stop | new       the Stop and New buttons
///   handsfree        turn hands-free on or off
///   hear <words>     as if <words> were just said in hands-free
///
/// Lines already in the file at start are ignored. What happened to each
/// line is appended to `<file>.log`.
#[cfg(not(debug_assertions))]
pub fn dev_log(_line: &str) {}

#[cfg(debug_assertions)]
pub fn dev_log(line: &str) {
    use std::io::Write;
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let Ok(path) = std::env::var("AGENT_DESK_SCRIPT") else {
        return;
    };
    let ms = START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("{path}.log"))
    {
        let _ = writeln!(f, "{ms:>7} {line}");
    }
}

#[cfg(debug_assertions)]
fn watch_dev_script(app: AppHandle) {
    let Ok(path) = std::env::var("AGENT_DESK_SCRIPT") else {
        return;
    };
    let log = |line: String| dev_log(&line);
    // Answers that end, so a script can see how a request went.
    use tauri::Listener;
    app.listen_any("ai", |event| {
        let payload = event.payload();
        if !payload.contains("\"delta\"") {
            dev_log(&format!(
                "ai {}",
                payload.chars().take(300).collect::<String>()
            ));
        }
    });
    std::thread::spawn(move || {
        let count = |p: &str| std::fs::read_to_string(p).map(|s| s.lines().count());
        let mut seen = count(&path).unwrap_or(0);
        log("ready".into());
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // A line counts once it ends in a new line (fully written).
            let done = text.matches('\n').count();
            let lines: Vec<&str> = text.lines().take(done).skip(seen).collect();
            seen = seen.max(done);
            for line in lines {
                let line = line.trim();
                let state = app.state::<App>();
                match line.split_once(' ').unwrap_or((line, "")) {
                    (how @ ("ask" | "type"), request) => {
                        let info = capture_context(&app);
                        show_overlay(&app, how == "type", info);
                        match send_question(&app, request, true) {
                            Ok(turn) => {
                                let _ = app.emit_to(
                                    "main",
                                    "asked",
                                    Asked {
                                        turn,
                                        text: request.to_string(),
                                        quiet: false,
                                        scheduled: false,
                                    },
                                );
                                log(format!("asked turn {turn}: {request}"));
                            }
                            Err(e) => log(format!("could not ask: {e}")),
                        }
                    }
                    ("say", words) => caption::say(&app, words),
                    ("reply", _) => caption::caption_open(app.clone()),
                    ("allow", _) => {
                        tasks::answer_waiting(&state, true);
                        log("allowed".into());
                    }
                    ("deny", _) => {
                        tasks::answer_waiting(&state, false);
                        log("denied".into());
                    }
                    ("stop", _) => {
                        halt(&app);
                        log("stopped".into());
                    }
                    ("handsfree", _) => {
                        hands_free_toggle(&app);
                        log(format!("hands-free {}", is_hands_free(&app)));
                    }
                    // As if these words had just been said in hands-free.
                    ("hear", words) => {
                        let input = state
                            .hands_free
                            .lock()
                            .unwrap()
                            .as_ref()
                            .map(|h| h.input.clone());
                        match input {
                            Some(tx) => {
                                let _ = tx.send(Spoken::Text(words.to_string()));
                                log(format!("heard: {words}"));
                            }
                            None => log("hands-free is off".into()),
                        }
                    }
                    ("new", _) => {
                        halt(&app);
                        state.engine.new_chat();
                        tasks::forget_conversation(&state);
                        log("new conversation".into());
                    }
                    ("", _) => {}
                    (other, _) => log(format!("unknown line: {other}")),
                }
            }
        }
    });
}

/// Escape twice: stop, but only when there is something to stop, so two
/// Escapes in another app are otherwise none of our business.
fn stop_from_keyboard(app: &AppHandle) {
    let state = app.state::<App>();
    let waiting = !state.pending.lock().unwrap().is_empty();
    if !(state.engine.is_busy() || waiting || state.acting.load(Ordering::SeqCst)) {
        return;
    }
    halt(app);
    // The notch tidies itself up the same way as for its own Stop button.
    let _ = app.emit_to("main", "stop-request", ());
}

/// Stop whatever is running: the answer, any question waiting for an OK,
/// and the glow and pointer. Also used when a phone says Stop.
fn halt(app: &AppHandle) {
    let state = app.state::<App>();
    tasks::deny_all(&state);
    local::cancel(&state);
    caption::forget();
    state.engine.stop();
    task_finished(app, u64::MAX);
    working(app, false);
    // Stop also takes away a pointer that was left to show something.
    caption::hide(app);
    pointer::hide(app);
    phone::stopped_here(app);
}

/// A request left unfinished when the app last closed, offered once.
#[derive(Serialize)]
struct Recovered {
    prompt: String,
    check_before_retry: bool,
    seconds_ago: u64,
    send_check: bool,
    recipient: String,
}

#[tauri::command]
fn take_recovery(state: State<App>) -> Option<Recovered> {
    if let Some(send) = state.send_notice.lock().unwrap().clone() {
        return Some(Recovered {
            prompt: format!("Message to {}", send.recipient),
            check_before_retry: true,
            seconds_ago: recovery::now().saturating_sub(send.at),
            send_check: true,
            recipient: send.recipient,
        });
    }
    let pending = state.recovered.lock().unwrap().clone()?;
    Some(Recovered {
        check_before_retry: pending.check_before_retry,
        seconds_ago: recovery::now().saturating_sub(pending.at),
        prompt: pending.prompt,
        send_check: false,
        recipient: String::new(),
    })
}

/// Continue the request that was interrupted, with a fresh look at the screen.
#[tauri::command(async)]
fn resume_task(app: AppHandle) -> Result<u64, String> {
    let state = app.state::<App>();
    let pending = state
        .recovered
        .lock()
        .unwrap()
        .take()
        .ok_or("There is nothing to continue.")?;
    if pending.check_before_retry {
        return Err("A desktop step may already have happened. Check the destination before starting a new request.".into());
    }
    capture_context(&app);
    let sent = recovery::resume_prompt(&pending.prompt);
    send_tracked(&app, &pending.prompt, &sent, true, false)
}

#[tauri::command]
fn dismiss_recovery(state: State<App>) {
    state.recovered.lock().unwrap().take();
    if state.send_notice.lock().unwrap().take().is_some() {
        recovery::clear_send(&state.dir);
    }
}

#[tauri::command(async)]
fn new_chat(app: AppHandle, state: State<App>) {
    local::cancel(&state);
    task_finished(&app, u64::MAX);
    state.verified_draft.lock().unwrap().take();
    caption::forget();
    caption::hide(&app);
    tasks::deny_all(&state);
    tasks::forget_conversation(&state);
    state.engine.new_chat();
    phone::stopped_here(&app);
    prewarm(&app);
}

#[tauri::command]
fn hide(app: AppHandle) {
    hide_overlay(&app);
}

/// The interface asks for the window to match its content.
#[tauri::command]
fn resize(app: AppHandle, state: State<App>, width: f64, height: f64) {
    *state.size.lock().unwrap() = (
        width.clamp(120.0, MAX_WIDTH),
        height.clamp(40.0, MAX_HEIGHT),
    );
    place_overlay(&app);
}

/// The user clicked into the overlay to type.
#[tauri::command]
fn focus(app: AppHandle) {
    if let Some(win) = overlay(&app) {
        let _ = win.set_focusable(true);
        let _ = win.set_focus();
        platform::force_foreground(own_hwnd(&win));
    }
}

/// Set while the notch reads an answer aloud, so hands-free does not take
/// Agent Desk's own voice for a request.
static SPEAKING: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn speaking(on: bool) {
    SPEAKING.store(on, Ordering::SeqCst);
}

/// Open the action log in the user's text editor.
#[tauri::command]
fn open_action_log(state: State<App>) -> Result<(), String> {
    let file = actlog::path(&state.dir);
    if !file.exists() {
        return Err("Nothing has been done on this computer yet, so the log is empty.".into());
    }
    platform::shell_open(&file.display().to_string(), None)
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| e.to_string())
}

/// Paste the answer into the app the user came from.
#[tauri::command(async)]
fn insert_text(app: AppHandle, state: State<App>, text: String) -> Result<(), String> {
    let _desktop = state
        .desktop
        .try_lock()
        .map_err(|_| "A desktop action is in progress.")?;
    let expected = state.insert_target.lock().unwrap().clone();
    let target = expected.hwnd;
    if target != 0
        && !platform::list_windows()
            .iter()
            .any(|(h, t, p)| *h == target && t == &expected.title && p == &expected.process)
    {
        return Err("The original destination changed. Your draft is available to copy.".into());
    }
    let front = platform::foreground().hwnd;
    if !platform::is_own(front) && front != target {
        return Err("You switched windows. Your draft is still here.".into());
    }
    copy_text(text)?;
    if target == 0 {
        return Err(
            "Copied to the clipboard. Pasting into other apps works on Windows only.".into(),
        );
    }
    if !platform::paste_into(target) {
        return Err("Could not confirm keyboard focus. Your draft is on the clipboard.".into());
    }
    hide_overlay(&app);
    Ok(())
}

/* ---------- updates ---------- */

/// Open the notch and show a short message in it.
fn tell(app: &AppHandle, text: impl Into<String>) {
    let info = capture_context(app);
    show_overlay(app, true, info);
    let _ = app.emit_to("main", "notice", text.into());
}

/// Show in the tray that a downloaded update is waiting.
fn mark_update_ready(app: &AppHandle, version: &str) {
    if let Some(item) = app.state::<App>().update_item.lock().unwrap().as_ref() {
        let _ = item.set_text(format!("Restart to update to {version}"));
    }
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(format!("Agent Desk – version {version} is ready")));
    }
}

/// The tray's update item: install what is waiting, or check now.
fn update_clicked(app: &AppHandle) {
    let state = app.state::<App>();
    let channel = update::channel();
    if channel == update::Channel::Scoop {
        // Scoop cannot update a running app: close, let Scoop update, and
        // come back as the new version.
        tell(
            app,
            "Updating with Scoop. Agent Desk will close and open again in a moment.",
        );
        std::thread::sleep(Duration::from_millis(1500));
        match update::update_with_scoop() {
            Ok(()) => quit_app(app),
            Err(e) => tell(app, format!("{e} {}", update::manual_hint(channel))),
        }
        return;
    }
    if channel != update::Channel::Installer {
        tell(app, update::manual_hint(channel));
        return;
    }
    if update::ready_version(&state.updates).is_none() {
        tell(app, "Checking for updates…");
        match update::check(app, &state.updates) {
            Ok(None) => {
                let current = app.package_info().version.to_string();
                tell(app, format!("Agent Desk {current} is the latest version."));
                return;
            }
            Ok(Some(version)) => mark_update_ready(app, &version),
            Err(e) => {
                tell(app, e);
                return;
            }
        }
    }
    // Close the AI process cleanly; the installer closes the app and opens
    // the new version when it is done.
    state.engine.stop();
    if let Err(e) = update::install(&state.updates) {
        tell(app, e);
    }
}

/// Close cleanly: no step left waiting, the AI process stopped, the action
/// server's key file removed.
fn quit_app(app: &AppHandle) {
    tasks::deny_all(&app.state::<App>());
    app.state::<App>().engine.stop();
    app.state::<App>().engine.forget_tool_config();
    app.exit(0);
}

/// Check for updates now and then, if the user allows it.
fn watch_for_updates(app: AppHandle) {
    if update::channel() != update::Channel::Installer {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(update::FIRST_CHECK);
        loop {
            let state = app.state::<App>();
            let allowed = state.settings.lock().unwrap().auto_update;
            if allowed {
                if let Ok(Some(version)) = update::check(&app, &state.updates) {
                    mark_update_ready(&app, &version);
                }
            }
            std::thread::sleep(update::EVERY);
        }
    });
}

fn build_tray(app: &AppHandle, hide_from_capture: bool) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Agent Desk", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let setup_item = MenuItem::with_id(app, "setup", "Setup and guide…", true, None::<&str>)?;
    let live = CheckMenuItem::with_id(
        app,
        "live",
        "Work with me (live)",
        true,
        false,
        None::<&str>,
    )?;
    let hands_free = CheckMenuItem::with_id(
        app,
        "hands-free",
        "Hands-free (talk, it acts)",
        true,
        false,
        None::<&str>,
    )?;
    let capture = CheckMenuItem::with_id(
        app,
        "capture",
        "Hide from screen sharing",
        true,
        hide_from_capture,
        None::<&str>,
    )?;
    let update_label = if update::channel() == update::Channel::Scoop {
        "Update with Scoop"
    } else {
        "Check for updates…"
    };
    let update_item = MenuItem::with_id(app, "update", update_label, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &hands_free,
            &live,
            &settings,
            &setup_item,
            &capture,
            &PredefinedMenuItem::separator(app)?,
            &update_item,
            &quit,
        ],
    )?;
    *app.state::<App>().capture_item.lock().unwrap() = Some(capture);
    *app.state::<App>().live_item.lock().unwrap() = Some(live);
    *app.state::<App>().hands_free_item.lock().unwrap() = Some(hands_free);
    *app.state::<App>().update_item.lock().unwrap() = Some(update_item);

    let open_typing = |app: &AppHandle| {
        let info = capture_context(app);
        show_overlay(app, true, info);
    };
    let mut tray = TrayIconBuilder::with_id("tray")
        .tooltip("Agent Desk")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => open_typing(app),
            "live" => {
                let app = app.clone();
                std::thread::spawn(move || live_toggle(&app));
            }
            "hands-free" => {
                let app = app.clone();
                std::thread::spawn(move || hands_free_toggle(&app));
            }
            "settings" => {
                open_typing(app);
                let _ = app.emit_to("main", "open-settings", ());
            }
            "setup" => {
                open_typing(app);
                let _ = app.emit_to("main", "open-setup", ());
            }
            "capture" => {
                let state = app.state::<App>();
                let updated = {
                    let mut s = state.settings.lock().unwrap();
                    s.hide_from_capture = !s.hide_from_capture;
                    s.clone()
                };
                let _ = updated.save(&state.dir);
                for label in ["main", "glow", "pointer", "ring", "caption"] {
                    if let Some(win) = app.get_webview_window(label) {
                        let _ = win.set_content_protected(updated.hide_from_capture);
                    }
                }
                if let Some(item) = state.capture_item.lock().unwrap().as_ref() {
                    let _ = item.set_checked(updated.hide_from_capture);
                }
                let _ = app.emit("settings-changed", updated);
            }
            "update" => {
                let app = app.clone();
                std::thread::spawn(move || update_clicked(&app));
            }
            "quit" => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_overlay(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let info = capture_context(app);
            show_overlay(app, true, info);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let app = app.clone();
                    if INSERT_SHORTCUT
                        .parse::<Shortcut>()
                        .is_ok_and(|s| &s == shortcut)
                    {
                        if event.state() == ShortcutState::Pressed {
                            let _ = app.emit_to("main", "insert-request", ());
                        }
                        return;
                    }
                    let (live_key, hands_key) = {
                        let s = app.state::<App>().settings.lock().unwrap().clone();
                        (s.live_shortcut, s.hands_free_shortcut)
                    };
                    if hands_key
                        .trim()
                        .parse::<Shortcut>()
                        .is_ok_and(|s| &s == shortcut)
                    {
                        if event.state() == ShortcutState::Pressed {
                            std::thread::spawn(move || hands_free_toggle(&app));
                        }
                        return;
                    }
                    if live_key
                        .trim()
                        .parse::<Shortcut>()
                        .is_ok_and(|s| &s == shortcut)
                    {
                        if event.state() == ShortcutState::Pressed {
                            std::thread::spawn(move || live_toggle(&app));
                        }
                        return;
                    }
                    // The user's shortcut works like the wake keys: hold to
                    // talk, tap to type. The work happens off this thread.
                    let pressed = event.state() == ShortcutState::Pressed;
                    let state = app.state::<App>();
                    if pressed {
                        let first = {
                            let mut down = state.shortcut_down.lock().unwrap();
                            let first = down.is_none(); // ignore key repeat
                            if first {
                                *down = Some(Instant::now());
                            }
                            first
                        };
                        if first {
                            send_gesture(Gesture::Down);
                        }
                    } else {
                        let since = state.shortcut_down.lock().unwrap().take();
                        if let Some(since) = since {
                            send_gesture(Gesture::Up(since.elapsed().as_millis() as u64));
                        }
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            status,
            ask,
            stop,
            take_recovery,
            resume_task,
            dismiss_recovery,
            new_chat,
            hide,
            resize,
            focus,
            copy_text,
            insert_text,
            local::teams_draft,
            local::pick_local,
            setup_info,
            list_models,
            download_speech,
            tasks::answer_action,
            tasks::list_schedules,
            tasks::save_schedule,
            tasks::delete_schedule,
            tasks::run_schedule_now,
            tasks::save_sequence,
            tasks::run_sequence,
            phone::phone_info,
            phone::phone_pair_start,
            phone::phone_pair_answer,
            phone::phone_pair_cancel,
            phone::phone_unlink,
            open_action_log,
            speaking,
            passthrough::set_hit_regions,
            caption::caption_view,
            caption::caption_layout,
            caption::caption_open,
            caption::caption_typing,
            caption::caption_reply,
            caption::caption_stop
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let dir = app.path().app_config_dir()?;
            let first_run = !dir.join("settings.json").exists();
            let settings = Settings::load(&dir);
            recovery::install(&dir);
            passthrough::watch(handle.clone());
            caption::install(&handle);
            // A request the app was still working on when it last closed.
            let leftover = recovery::load(&dir);
            recovery::clear(&dir);
            let leftover = leftover.filter(|p| recovery::worth_offering(p, recovery::now()));
            let send_notice =
                recovery::load_send(&dir).filter(|s| recovery::send_is_recent(s, recovery::now()));

            let emitter = handle.clone();
            let emit: Arc<dyn Fn(AiEvent) + Send + Sync> = Arc::new(move |event| {
                match event.kind {
                    "lost" => return answer_lost(&emitter, event),
                    "delta" => caption::words(&emitter, event.turn, &event.text),
                    "done" | "error" => {
                        task_finished(&emitter, event.turn);
                        if event.kind == "error" {
                            caption::failed(&emitter, &event.text);
                        } else {
                            caption::finish(&emitter);
                        }
                        working(&emitter, false);
                    }
                    _ => {}
                }
                let _ = emitter.emit_to("main", "ai", event);
            });
            app.manage(App {
                pending: Mutex::new(HashMap::new()),
                desktop: Mutex::new(()),
                local_pick: Mutex::new(None),
                last_local_timing: Mutex::new(None),
                last_voice_us: AtomicU64::new(0),
                verified_draft: Mutex::new(None),
                preview_turn: AtomicU64::new(0),
                last_teams_send: AtomicU64::new(0),
                send_notice: Mutex::new(send_notice),
                action_ids: AtomicU64::new(0),
                private_data: AtomicBool::new(false),
                local_data: AtomicBool::new(false),
                loop_guard: Mutex::new(loops::Guard::default()),
                scheduled_turn: AtomicU64::new(0),
                target: Mutex::new(0),
                schedules: Mutex::new(schedule::load(&dir)),
                elements: Mutex::new((Vec::new(), None, 0)),
                shot: Mutex::new(None),
                engine: Engine::new(dir.clone(), emit),
                speech: stt::Transcriber::default(),
                phone: phone::Phone::new(&dir),
                model_download: Mutex::new(()),
                show_download: AtomicBool::new(false),
                download_pct: AtomicU8::new(0),
                downloading: Mutex::new(None),
                dir: dir.clone(),
                settings: Mutex::new(settings.clone()),
                snapshot: Mutex::new(Snapshot::default()),
                insert_target: Mutex::new(platform::Foreground::default()),
                talk: Mutex::new(None),
                talk_ids: AtomicU64::new(0),
                shortcut_down: Mutex::new(None),
                screen: Mutex::new(None),
                size: Mutex::new((360.0, NOTCH_HEIGHT)),
                placed: Mutex::new((i32::MIN, i32::MIN)),
                moves: AtomicU64::new(0),
                shown_at: Mutex::new(Instant::now()),
                capture_item: Mutex::new(None),
                live: Mutex::new(None),
                live_item: Mutex::new(None),
                hands_free: Mutex::new(None),
                hands_free_item: Mutex::new(None),
                updates: update::Updates::default(),
                update_item: Mutex::new(None),
                task: Mutex::new(None),
                acting: AtomicBool::new(false),
                finished_turn: AtomicU64::new(0),
                recovered: Mutex::new(leftover.clone()),
            });

            build_tray(&handle, settings.hide_from_capture)?;
            watch_for_updates(handle.clone());
            tasks::start_server(&handle);
            tasks::watch_schedules(handle.clone());
            #[cfg(debug_assertions)]
            watch_dev_script(handle.clone());
            phone::install(&handle);

            // Gestures arrive on the keyboard hook thread, which must return
            // at once. They are handled on one worker thread, strictly in
            // order: with a thread per gesture, a busy computer could run a
            // release before its press, leaving a recording nothing ends
            // and Ctrl + Alt seemingly dead until the next release.
            let (tx, rx) = std::sync::mpsc::channel::<Gesture>();
            let _ = GESTURES.set(Mutex::new(tx));
            let worker_app = handle.clone();
            std::thread::spawn(move || {
                for gesture in rx {
                    let app = worker_app.clone();
                    match gesture {
                        Gesture::Down => talk_start(&app),
                        Gesture::Up(held) => talk_end(&app, held),
                        Gesture::Cancel => talk_cancel(&app),
                        Gesture::Tap => {
                            std::thread::spawn(move || toggle_overlay(&app));
                        }
                        Gesture::Stop => stop_from_keyboard(&app),
                        Gesture::None => {}
                    }
                }
            });
            hotkey::init(Box::new(send_gesture));
            if let Some(warning) = apply_settings(&handle, &settings) {
                eprintln!("agent-desk: {warning}");
            }

            if let Some(win) = overlay(&handle) {
                let events_app = handle.clone();
                win.on_window_event(move |event| match event {
                    // Hide when the user clicks elsewhere (if they chose that).
                    WindowEvent::Focused(false) => {
                        let state = events_app.state::<App>();
                        let just_shown =
                            state.shown_at.lock().unwrap().elapsed() < Duration::from_millis(400);
                        // Acting moves focus to other apps; that is not the
                        // user clicking away.
                        let working = state.engine.is_busy();
                        if state.settings.lock().unwrap().hide_on_blur && !just_shown && !working {
                            hide_overlay(&events_app);
                        }
                    }
                    // A move the app did not make is the user dragging. When
                    // the window has been still for a moment, snap it.
                    WindowEvent::Moved(pos) => {
                        let state = events_app.state::<App>();
                        let (px, py) = *state.placed.lock().unwrap();
                        if (pos.x - px).abs() <= 1 && (pos.y - py).abs() <= 1 {
                            return;
                        }
                        let id = state.moves.fetch_add(1, Ordering::SeqCst) + 1;
                        let app = events_app.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(350));
                            if app.state::<App>().moves.load(Ordering::SeqCst) == id {
                                finish_drag(&app);
                            }
                        });
                    }
                    _ => {}
                });
            }

            // Free the AI process and the speech model after a while unused.
            let reaper = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(30));
                let state = reaper.state::<App>();
                let minutes = state.settings.lock().unwrap().keep_warm_minutes;
                // A quiet stretch in a meeting must not end the session.
                let listening = state.live.lock().unwrap().is_some()
                    || state.hands_free.lock().unwrap().is_some();
                if !listening {
                    state.engine.reap_idle(minutes);
                }
                if state.talk.lock().unwrap().is_none() && !listening {
                    state.speech.reap_idle(minutes);
                }
            });

            // First launch: show the overlay once so the user knows it is running.
            // Until setup has been finished once, open on the setup screen.
            if first_run {
                let _ = settings.save(&dir);
            }
            if !settings.setup_done {
                let info = capture_context(&handle);
                show_overlay(&handle, true, info);
                let _ = handle.emit_to("main", "open-setup", ());
            } else if leftover.is_some() {
                // The notch asks whether to continue (see take_recovery).
                let info = capture_context(&handle);
                show_overlay(&handle, false, info);
            }
            // The glow window starts hidden: keep its memory low until used.
            if let Some(glow) = handle.get_webview_window("glow") {
                webview_memory(&glow, true);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Agent Desk")
        .run(|_app, event| {
            // Keep running in the tray when the overlay is hidden.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
