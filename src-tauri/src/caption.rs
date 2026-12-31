//! What Agent Desk says while it works, in a small caption beside its own
//! pointer, and the way to talk back to it in the middle of a task.
//!
//! Two parts:
//!
//! - **What the user says meanwhile** (`say`): typed in the caption, or spoken.
//!   It does not wait for the task to end. It is handed to the AI with the
//!   result of the step in progress, marked with a key only the AI's
//!   instructions name (`Engine::user_key`), so no web page can pose as the
//!   user. If no step follows, it becomes the next request.
//! - **The caption window**: click-through except over its own buttons, and it
//!   follows the pointer. It never takes the keyboard unless the user presses
//!   Reply; the steps wait meanwhile, so the user's words and the AI's typing
//!   can never land in each other's place.

use crate::{platform, pointer, App};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

/// Logical size of the window; the page draws a pill of any size inside it.
const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 168.0;
/// Longest text shown. The whole answer is in the notch.
const LONGEST: usize = 110;
/// A reply box left without a key press for this long is closed, so the task
/// is not held up for ever.
const TYPING_IDLE: Duration = Duration::from_secs(20);

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn install(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/* ---------- what the user says meanwhile ---------- */

static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Steps put aside because the user said something first.
static REST: Mutex<Option<Rest>> = Mutex::new(None);

struct Rest {
    turn: u64,
    steps: Vec<Value>,
    /// Which reading of the screen their numbers refer to.
    screen: Option<Instant>,
}

/// The user said something. In the middle of an AI task it goes along with
/// the next step's result; otherwise it is an ordinary request.
pub fn say(app: &AppHandle, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let state = app.state::<App>();
    // "Stop" is never something for the AI to think about.
    if state.engine.is_busy()
        && matches!(
            crate::handsfree::classify(text),
            crate::handsfree::Heard::Stop
        )
    {
        crate::stop_from_keyboard(app);
        return;
    }
    show_said(app, text);
    let queued = {
        let mut heard = HEARD.lock().unwrap();
        let busy = state.engine.is_busy();
        if busy {
            heard.push(text.to_string());
        }
        busy
    };
    crate::dev_log(&format!("said (mid-task: {queued}): {text}"));
    let app = app.clone();
    let text = text.to_string();
    std::thread::spawn(move || {
        if queued {
            ask_if_left(&app);
        } else {
            ask(&app, &text);
        }
    });
}

/// Whatever the task ended without hearing becomes the next request. The
/// pause lets a request that is being sent again (`answer_lost`) start first.
fn ask_if_left(app: &AppHandle) {
    let state = app.state::<App>();
    let mut quiet = 0;
    while quiet < 7 {
        std::thread::sleep(Duration::from_millis(100));
        if HEARD.lock().unwrap().is_empty() {
            return;
        }
        let busy = state.engine.is_busy()
            || !state.pending.lock().unwrap().is_empty()
            || state.local_pick.lock().unwrap().is_some();
        quiet = if busy { 0 } else { quiet + 1 };
    }
    let left = std::mem::take(&mut *HEARD.lock().unwrap());
    if !left.is_empty() {
        ask(app, &crate::handsfree::join(&left));
    }
}

/// As an ordinary request, about the app the user is in: not before the reply
/// box has given the keyboard back to it.
fn ask(app: &AppHandle, text: &str) {
    with(|n| n.delivered = true);
    for _ in 0..50 {
        if !typing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(80));
    crate::ask_now(app, text);
}

/// The user said something the AI has not been given yet.
pub fn heard_something() -> bool {
    !HEARD.lock().unwrap().is_empty()
}

/// What the user said, for the end of a step's result.
pub fn take_heard(key: &str) -> Option<String> {
    let said = std::mem::take(&mut *HEARD.lock().unwrap());
    if !said.is_empty() {
        with(|n| n.delivered = true);
    }
    (!said.is_empty()).then(|| from_user(key, &crate::handsfree::join(&said)))
}

fn from_user(key: &str, text: &str) -> String {
    format!(
        "[user {key}] {text}\n(Answer in a few words, in the same message as your next call, and carry on. If the job is finished, just answer.)"
    )
}

/// Stop, or a new conversation: nothing said before counts any more.
pub fn forget() {
    HEARD.lock().unwrap().clear();
    REST.lock().unwrap().take();
}

pub fn keep_rest(turn: u64, steps: Vec<Value>, screen: Option<Instant>) {
    *REST.lock().unwrap() = Some(Rest {
        turn,
        steps,
        screen,
    });
}

/// The steps that were put aside, if they still make sense.
pub fn take_rest(turn: u64, screen: Option<Instant>) -> Result<Vec<Value>, &'static str> {
    match REST.lock().unwrap().take() {
        Some(rest) if rest.turn == turn && rest.screen == screen => Ok(rest.steps),
        Some(_) => Err("The screen was read again since, so the numbers in those steps are out of date. Send the remaining steps again."),
        None => Err("No steps are waiting. Send the steps you want."),
    }
}

/* ---------- a step in hand, or the user typing: never both ---------- */

/// The reply box is open; the time of the last key press in it.
static TYPING: Mutex<Option<Instant>> = Mutex::new(None);
static STEP: AtomicBool = AtomicBool::new(false);

pub struct InHand(());

impl Drop for InHand {
    fn drop(&mut self) {
        STEP.store(false, Ordering::SeqCst);
    }
}

fn typing() -> bool {
    TYPING.lock().unwrap().is_some()
}

/// Wait while the user types a reply, then hold the screen for one step.
/// `active`: the request is still wanted.
pub fn step_in_hand(app: &AppHandle, active: &dyn Fn() -> bool) -> InHand {
    loop {
        STEP.store(true, Ordering::SeqCst);
        let hand = InHand(());
        // Checked after claiming: `caption_open` does it the other way round,
        // so one of the two always sees the other.
        if !typing() || !active() {
            return hand;
        }
        drop(hand);
        std::thread::sleep(Duration::from_millis(80));
        let idle = TYPING
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() > TYPING_IDLE);
        if idle {
            close_box(app, true);
        }
    }
}

/* ---------- the mouse goes through ---------- */

/// How many real mouse movements of Agent Desk's own are under way. The
/// caption lets everything through meanwhile, whatever is under the cursor.
static HANDS: AtomicU32 = AtomicU32::new(0);
static SOLID: AtomicBool = AtomicBool::new(false);

pub struct Hands(());

impl Hands {
    pub fn new() -> Self {
        HANDS.fetch_add(1, Ordering::SeqCst);
        if SOLID.load(Ordering::SeqCst) {
            if let Some(win) = APP.get().and_then(existing) {
                solid(&win, false);
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        Hands(())
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        HANDS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn solid(win: &WebviewWindow, on: bool) {
    if SOLID.swap(on, Ordering::SeqCst) != on {
        let _ = win.set_ignore_cursor_events(!on);
    }
}

/* ---------- the caption ---------- */

/// What the page draws.
#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct View {
    pub text: String,
    /// What the user last said, above the reply to it.
    pub you: String,
    /// "working" | "asking" | "done"
    pub state: &'static str,
    /// The pill sits at the window's bottom / right edge, nearest the pointer.
    pub up: bool,
    pub left: bool,
}

#[derive(Default)]
struct Now {
    view: View,
    shown: bool,
    /// The AI turn being captioned.
    turn: u64,
    /// The user wrote here, so the answer is shown here even without a step.
    engaged: bool,
    /// What the AI has written since the last step, and in which turn.
    line: String,
    line_turn: u64,
    /// A step has started since: the next words begin a new line.
    closed: bool,
    /// The AI has said something of its own in this turn.
    spoke: bool,
    /// The AI has been given what `you` says.
    delivered: bool,
    /// `you` has been answered; the next line drops it.
    answered: bool,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Controls and pill, in the page's CSS pixels.
static LAYOUT: Mutex<Layout> = Mutex::new(Layout {
    pill: [0.0; 4],
    controls: Vec::new(),
});

#[derive(Deserialize, Clone, Debug)]
pub struct Layout {
    pill: [f64; 4],
    controls: Vec<[f64; 4]>,
}

fn with<R>(f: impl FnOnce(&mut Now) -> R) -> R {
    f(NOW.lock().unwrap().get_or_insert_with(Now::default))
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<App>().settings.lock().unwrap().caption
}

fn existing(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("caption")
}

/// The first line of what the AI wrote, short enough to read at a glance and
/// without Markdown signs.
pub fn shorten(text: &str) -> String {
    let line = text
        .trim()
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let plain: String = line
        .trim_start_matches(['#', '>', '-', ' '])
        .chars()
        .filter(|c| !matches!(c, '*' | '`'))
        .collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= LONGEST {
        return plain;
    }
    let cut: String = plain.chars().take(LONGEST).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

/// How long the last caption stays: time to read it.
fn reading(text: &str) -> Duration {
    let words = text.split_whitespace().count() as u64;
    Duration::from_millis((2500 + 300 * words).clamp(4000, 12000))
}

/// Where the window goes for a pointer tip, and which corner the pill hugs:
/// below right of the pointer, or on the other side where the screen ends.
/// All in physical pixels; `area` is x, y, width, height.
pub fn place(
    tip: (i32, i32),
    size: (i32, i32),
    scale: f64,
    area: (i32, i32, i32, i32),
) -> (i32, i32, bool, bool) {
    let px = |v: f64| (v * scale).round() as i32;
    let (ax, ay, aw, ah) = area;
    let left = tip.0 + px(14.0) + size.0 > ax + aw;
    let up = tip.1 + px(36.0) + size.1 > ay + ah;
    let x = if left {
        tip.0 - size.0 + px(4.0)
    } else {
        tip.0 + px(14.0)
    };
    let y = if up {
        tip.1 - size.1 - px(6.0)
    } else {
        tip.1 + px(36.0)
    };
    (
        x.clamp(ax, (ax + aw - size.0).max(ax)),
        y.clamp(ay, (ay + ah - size.1).max(ay)),
        up,
        left,
    )
}

/// Usable area and scale of the screen a point is on.
fn screen_at(app: &AppHandle, at: (i32, i32)) -> Option<((i32, i32, i32, i32), f64)> {
    let m = app
        .monitor_from_point(f64::from(at.0), f64::from(at.1))
        .ok()
        .flatten()?;
    let a = m.work_area();
    Some((
        (
            a.position.x,
            a.position.y,
            a.size.width as i32,
            a.size.height as i32,
        ),
        m.scale_factor(),
    ))
}

/// Placement for a pointer about to glide to `to`; none while the caption is
/// not shown, or is held still under the user's cursor.
pub struct Follow {
    win: WebviewWindow,
    offset: (i32, i32),
    area: (i32, i32, i32, i32),
    size: (i32, i32),
}

pub fn follow(app: &AppHandle, to: (i32, i32)) -> Option<Follow> {
    if !with(|n| n.shown) || HELD_STILL.load(Ordering::SeqCst) || typing() {
        return None;
    }
    let win = existing(app)?;
    let (area, scale) = screen_at(app, to)?;
    let size = window_size(scale);
    let (x, y, up, left) = place(to, size, scale, area);
    let turned = with(|n| {
        let turned = (n.view.up, n.view.left) != (up, left);
        (n.view.up, n.view.left) = (up, left);
        turned
    });
    if turned {
        push(app);
    }
    Some(Follow {
        win,
        offset: (x - to.0, y - to.1),
        area,
        size,
    })
}

impl Follow {
    pub fn at(&self, tip: (i32, i32)) {
        let (ax, ay, aw, ah) = self.area;
        let x = (tip.0 + self.offset.0).clamp(ax, (ax + aw - self.size.0).max(ax));
        let y = (tip.1 + self.offset.1).clamp(ay, (ay + ah - self.size.1).max(ay));
        let _ = self.win.set_position(PhysicalPosition::new(x, y));
    }
}

fn window_size(scale: f64) -> (i32, i32) {
    ((WIDTH * scale) as i32, (HEIGHT * scale) as i32)
}

/// Bottom right of the screen being worked on: where the caption is while
/// there is no pointer (an app is opening, a drawing is being made).
pub fn park(app: &AppHandle) {
    if HELD_STILL.load(Ordering::SeqCst) || typing() {
        return;
    }
    let Some(win) = existing(app) else { return };
    let screen = *app.state::<App>().screen.lock().unwrap();
    let Some(s) = screen else { return };
    let (w, h) = window_size(s.scale);
    let gap = (16.0 * s.scale) as i32;
    with(|n| (n.view.up, n.view.left) = (true, true));
    push(app);
    let _ = win.set_position(PhysicalPosition::new(
        s.work.x + s.work.w - w - gap,
        s.work.y + s.work.h - h - gap,
    ));
}

fn push(app: &AppHandle) {
    let view = with(|n| n.view.clone());
    let _ = app.emit_to("caption", "caption", view);
}

fn show(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    if with(|n| std::mem::replace(&mut n.shown, true)) {
        return push(app);
    }
    let Some(win) = pointer::window(app, "caption") else {
        with(|n| n.shown = false);
        return;
    };
    SOLID.store(true, Ordering::SeqCst);
    solid(&win, false);
    match pointer::last() {
        Some(tip) => {
            if let Some(f) = follow(app, (tip.0 + 1, tip.1 + 1)) {
                f.at((tip.0 + 1, tip.1 + 1));
            }
        }
        None => park(app),
    }
    push(app);
    let _ = win.show();
    let app = app.clone();
    std::thread::spawn(move || watch(&app));
}

/// Take the caption away now.
pub fn hide(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    if typing() {
        close_box(app, true);
    }
    with(|n| *n = Now::default());
    if let Some(win) = existing(app) {
        let _ = win.hide();
    }
}

/// The user's own words, shown until they are answered.
fn show_said(app: &AppHandle, text: &str) {
    if !enabled(app) {
        return;
    }
    let shown = with(|n| {
        n.engaged = n.shown;
        n.view.you = shorten(text);
        n.delivered = false;
        n.answered = false;
        n.closed = true;
        if n.view.state == "done" {
            n.view.state = "working";
            n.view.text.clear();
        }
        n.shown
    });
    if shown {
        show(app);
    }
}

/// The AI starts acting in this turn: from now on it is captioned.
pub fn begin(turn: u64) {
    with(|n| {
        if n.turn != turn {
            n.turn = turn;
            n.spoke = n.line_turn == turn && !n.line.trim().is_empty();
            if n.spoke {
                n.view.text = shorten(&n.line);
            }
        }
    });
}

/// Words from the AI. Kept from the start of the turn: the first ones come
/// before the first step.
pub fn words(app: &AppHandle, turn: u64, text: &str) {
    let shown = with(|n| {
        let new_turn = std::mem::replace(&mut n.line_turn, turn) != turn;
        // Both, always: a flag left from before must not wipe the next words.
        let closed = std::mem::take(&mut n.closed);
        if new_turn || closed {
            n.line.clear();
            n.spoke &= !new_turn;
        }
        n.line.push_str(text);
        let line = shorten(&n.line);
        if line.is_empty() || !(n.turn == turn || n.engaged) {
            return false;
        }
        n.turn = turn;
        if !n.spoke || n.view.text != line {
            if std::mem::take(&mut n.answered) {
                n.view.you.clear();
            }
            n.view.text = line;
        }
        n.spoke = true;
        n.shown
    });
    if shown {
        push(app);
    }
}

/// A step of the AI's: `status` as in the notch.
pub fn step(app: &AppHandle, turn: u64, status: &str, summary: &str) {
    if !enabled(app) || with(|n| n.turn != turn) || crate::is_live(app) {
        return;
    }
    let change = with(|n| {
        if !n.closed && !n.line.is_empty() {
            n.closed = true;
            n.answered = n.delivered && !n.view.you.is_empty();
        }
        match status {
            "ask" => {
                n.view.state = "asking";
                true
            }
            "running" => {
                n.view.state = "working";
                if !n.spoke {
                    n.view.text = shorten(summary);
                }
                true
            }
            _ => false,
        }
    });
    if change {
        show(app);
    }
}

/// The answer ended in an error; the notch has all of it.
pub fn failed(app: &AppHandle, why: &str) {
    with(|n| n.view.text = shorten(why));
    finish(app);
}

/// The answer has ended. True if the caption stays to be read (it then takes
/// the pointer away with it).
pub fn finish(app: &AppHandle) -> bool {
    let (shown, before, text) = with(|n| {
        n.closed = true;
        n.answered = !n.view.you.is_empty();
        (
            n.shown,
            std::mem::replace(&mut n.view.state, "done"),
            n.view.text.clone(),
        )
    });
    if !shown || before == "done" {
        return shown;
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    push(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(reading(&text));
        while typing() || HELD_STILL.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(300));
        }
        if GENERATION.load(Ordering::SeqCst) == generation {
            hide(&app);
            pointer::release(&app);
        }
    });
    true
}

/// The user's cursor rests on the caption, so it does not move away.
static HELD_STILL: AtomicBool = AtomicBool::new(false);

fn inside(r: &[f64; 4], (x, y): (f64, f64)) -> bool {
    x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]
}

/// While the caption is on screen: hold it still under the user's cursor, and
/// let only its buttons take the mouse. Seen twice in a row, so Agent Desk's
/// own brief use of the real cursor never counts.
fn watch(app: &AppHandle) {
    let (mut over_pill, mut over_control) = (0, 0);
    while with(|n| n.shown) {
        std::thread::sleep(Duration::from_millis(40));
        let Some(win) = existing(app) else { return };
        if HANDS.load(Ordering::SeqCst) > 0 {
            (over_pill, over_control) = (0, 0);
            continue;
        }
        let (Ok(pos), Ok(scale)) = (win.outer_position(), win.scale_factor()) else {
            continue;
        };
        let (cx, cy) = crate::uia::cursor_pos();
        let at = (f64::from(cx - pos.x) / scale, f64::from(cy - pos.y) / scale);
        let layout = LAYOUT.lock().unwrap().clone();
        let count = |hit: bool, n: i32| if hit { (n + 1).min(2) } else { 0 };
        over_pill = count(inside(&layout.pill, at), over_pill);
        over_control = count(layout.controls.iter().any(|c| inside(c, at)), over_control);
        HELD_STILL.store(over_pill == 2, Ordering::SeqCst);
        if !crate::uia::mouse_down() && HANDS.load(Ordering::SeqCst) == 0 {
            solid(&win, typing() || over_control == 2);
        }
    }
    HELD_STILL.store(false, Ordering::SeqCst);
}

/// Something is about to be looked at or pressed at this point. If the
/// caption takes the mouse there (the user is on its buttons), give them a
/// moment, then let the step through.
pub fn clear_of(app: &AppHandle, x: i32, y: i32) {
    for _ in 0..40 {
        if !SOLID.load(Ordering::SeqCst) || typing() {
            return;
        }
        let Some(win) = existing(app) else { return };
        let (Ok(p), Ok(s)) = (win.outer_position(), win.outer_size()) else {
            return;
        };
        if x < p.x || y < p.y || x >= p.x + s.width as i32 || y >= p.y + s.height as i32 {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(Hands::new());
}

/// Keep the caption and pointer out of a picture for the AI, when the user
/// has turned off hiding from screen capture.
pub fn unseen<R>(app: &AppHandle, take: impl FnOnce() -> R) -> R {
    let hidden = app
        .state::<App>()
        .settings
        .lock()
        .unwrap()
        .hide_from_capture;
    if hidden || !with(|n| n.shown) {
        return take();
    }
    let set = |on: bool| {
        for label in ["caption", "pointer"] {
            if let Some(win) = app.get_webview_window(label) {
                let _ = win.set_content_protected(on);
            }
        }
    };
    set(true);
    std::thread::sleep(Duration::from_millis(50));
    let out = take();
    set(false);
    out
}

/* ---------- replying ---------- */

/// The window the user was in, to go back to after a reply.
static CAME_FROM: Mutex<isize> = Mutex::new(0);

fn close_box(app: &AppHandle, go_back: bool) {
    if TYPING.lock().unwrap().take().is_none() {
        return;
    }
    let _ = app.emit_to("caption", "caption-close", ());
    let Some(win) = existing(app) else { return };
    let ours = platform::is_own(platform::foreground().hwnd);
    let _ = win.set_focusable(false);
    solid(&win, false);
    let back = std::mem::take(&mut *CAME_FROM.lock().unwrap());
    if go_back && ours && back != 0 {
        platform::focus_window(back);
    }
}

/// Whether there is a caption to reply in.
pub fn can_reply() -> bool {
    with(|n| n.shown)
}

/// Open the reply box: the steps pause at the next one, then it gets the
/// keyboard.
#[tauri::command(async)]
pub fn caption_open(app: AppHandle) {
    let Some(win) = existing(&app).filter(|_| can_reply()) else {
        return;
    };
    *TYPING.lock().unwrap() = Some(Instant::now());
    let _ = app.emit_to("caption", "caption-reply", ());
    let since = Instant::now();
    while STEP.load(Ordering::SeqCst) && since.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !typing() {
        return;
    }
    let front = platform::foreground().hwnd;
    if !platform::is_own(front) {
        *CAME_FROM.lock().unwrap() = front;
    }
    let _ = win.set_focusable(true);
    solid(&win, true);
    let _ = win.set_focus();
    platform::force_foreground(crate::own_hwnd(&win));
    *TYPING.lock().unwrap() = Some(Instant::now());
}

/// A key was pressed in the reply box.
#[tauri::command]
pub fn caption_typing() {
    if let Some(at) = TYPING.lock().unwrap().as_mut() {
        *at = Instant::now();
    }
}

/// Close the box; with text, say it. `back`: return to the app the user was
/// in (not when they clicked elsewhere themselves).
#[tauri::command(async)]
pub fn caption_reply(app: AppHandle, text: String, back: bool) {
    let text: String = text.chars().take(1000).collect();
    // Said before the steps go on, so the next one already waits for it.
    say(&app, &text);
    close_box(&app, back);
}

#[tauri::command(async)]
pub fn caption_stop(app: AppHandle) {
    crate::stop_from_keyboard(&app);
    hide(&app);
}

#[tauri::command]
pub fn caption_layout(layout: Layout) {
    *LAYOUT.lock().unwrap() = layout;
}

/// For a page that has just loaded and missed the first event.
#[tauri::command]
pub fn caption_view() -> View {
    with(|n| n.view.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caption_stays_on_the_screen_beside_the_pointer() {
        let area = (0, 0, 1920, 1040);
        let size = (380, 168);
        assert_eq!(
            place((400, 300), size, 1.0, area),
            (414, 336, false, false),
            "below right"
        );
        let (x, y, up, left) = place((1800, 1000), size, 1.0, area);
        assert!(up && left);
        assert!(x + 380 <= 1800 + 4 && y + 168 < 1000, "clear of the target");
        // Every corner of every screen, also one left of the main one.
        for area in [(0, 0, 1366, 728), (-2560, -200, 2560, 1400)] {
            for (tx, ty) in [(0, 0), (1, 1), (0, 1), (1, 0)] {
                let tip = (area.0 + tx * (area.2 - 1), area.1 + ty * (area.3 - 1));
                for scale in [1.0, 1.25, 2.0] {
                    let size = window_size(scale);
                    let (x, y, ..) = place(tip, size, scale, area);
                    assert!(x >= area.0 && x + size.0 <= area.0 + area.2, "{tip:?}");
                    assert!(y >= area.1 && y + size.1 <= area.1 + area.3, "{tip:?}");
                }
            }
        }
    }

    #[test]
    fn a_caption_is_one_short_plain_line() {
        assert_eq!(
            shorten("\n\n**On it**, opening `Paint`\nmore"),
            "On it, opening Paint"
        );
        assert_eq!(shorten("  "), "");
        let long = shorten(&"word ".repeat(60));
        assert!(long.ends_with('…') && long.chars().count() <= LONGEST + 1);
        assert!(
            shorten(&"नमस्ते ".repeat(60)).ends_with('…'),
            "cut on characters"
        );
    }

    #[test]
    fn what_the_user_says_is_handed_over_once_and_marked() {
        // One test for the shared queue, so none runs beside another.
        forget();
        assert!(take_heard("k").is_none());
        HEARD.lock().unwrap().push("make the roof blue".into());
        assert!(heard_something());
        let text = take_heard("abc123").unwrap();
        assert!(text.starts_with("[user abc123] make the roof blue"));
        assert!(take_heard("abc123").is_none());

        let at = Some(Instant::now());
        keep_rest(4, vec![serde_json::json!({"name":"wait"})], at);
        assert!(take_rest(4, None).is_err(), "the screen was read again");
        keep_rest(4, vec![serde_json::json!({"name":"wait"})], at);
        assert!(take_rest(5, at).is_err(), "another request");
        keep_rest(4, vec![serde_json::json!({"name":"wait"})], at);
        assert_eq!(take_rest(4, at).unwrap().len(), 1);
        assert!(take_rest(4, at).is_err(), "only once");
        HEARD.lock().unwrap().push("x".into());
        forget();
        assert!(!heard_something());
    }
}
