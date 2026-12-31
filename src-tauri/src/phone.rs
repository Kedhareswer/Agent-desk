//! Connects the phone link (remote.rs, the protocol) to the app: the relay
//! listener, the notch, and tasks that arrive from a phone.
//!
//! Off unless the user turns on "Phone link" in Settings. While off there
//! is no listener and no network traffic at all.

use crate::{
    remote::{self, Core, Effect},
    tasks, App, Asked,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    process::Child,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Listener, Manager};

/// (relay, topic, parts) waiting to be published, in order.
type Outbox = mpsc::Sender<(String, String, Vec<String>)>;

pub struct Phone {
    pub core: Mutex<Core>,
    /// Bumped to retire the listener thread (its curl is killed too).
    generation: AtomicU64,
    child: Mutex<Option<Child>>,
    /// The task from a phone that is running now.
    task: Mutex<Option<PhoneTask>>,
    outbox: Mutex<Option<Outbox>>,
}

#[derive(Clone)]
struct PhoneTask {
    device: String,
    turn: u64,
    /// Questions that phone may answer.
    asks: Vec<u64>,
    answer: String,
    /// Where the words since the last step begin, and whether they are only
    /// a few said along with it, which the next words replace.
    mark: usize,
    passing: bool,
}

impl Phone {
    pub fn new(dir: &std::path::Path) -> Self {
        Phone {
            core: Mutex::new(Core::new(remote::load(dir))),
            generation: AtomicU64::new(0),
            child: Mutex::new(None),
            task: Mutex::new(None),
            outbox: Mutex::new(None),
        }
    }
}

fn relay(app: &AppHandle) -> Option<String> {
    let s = app.state::<App>().settings.lock().unwrap().clone();
    remote::check_relay(&s.phone_relay).ok()
}

fn persist(app: &AppHandle) {
    let state = app.state::<App>();
    let link = state.phone.core.lock().unwrap().link.clone();
    let _ = remote::save(&state.dir, &link);
}

/// Start or stop listening to match the settings and the link: on only
/// when the user turned it on and a phone is linked or being linked.
pub fn apply(app: &AppHandle) {
    let state = app.state::<App>();
    let on = state.settings.lock().unwrap().phone_link;
    let (topic, wanted) = {
        let core = state.phone.core.lock().unwrap();
        let wanted = on && (!core.link.devices.is_empty() || core.pairing.is_some());
        (core.link.up.clone(), wanted && !core.link.up.is_empty())
    };
    let generation = state.phone.generation.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(mut child) = state.phone.child.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if !on {
        let mut core = state.phone.core.lock().unwrap();
        core.pairing = None;
    }
    let Some(relay) = relay(app).filter(|_| wanted) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || listen_loop(app, relay, topic, generation));
}

fn listen_loop(app: AppHandle, relay: String, topic: String, generation: u64) {
    let state = app.state::<App>();
    let current = || state.phone.generation.load(Ordering::SeqCst) == generation;
    let mut since = remote::now_secs().to_string();
    let mut wait = Duration::from_secs(2);
    while current() {
        let mut heard = false;
        let from = since.clone();
        let _ = remote::listen(
            &relay,
            &topic,
            &from,
            |child| {
                if current() {
                    *state.phone.child.lock().unwrap() = Some(child);
                } else {
                    let mut child = child;
                    let _ = child.kill();
                }
            },
            |line| {
                if !current() {
                    return false;
                }
                heard = true;
                // Resume after the last message on reconnect. "open" and
                // "keepalive" events have ids too, but not message ids.
                if let Some(id) = serde_json::from_str::<Value>(line).ok().and_then(|v| {
                    (v.get("event").and_then(Value::as_str) == Some("message"))
                        .then(|| v.get("id").and_then(Value::as_str).map(String::from))
                        .flatten()
                }) {
                    since = id;
                }
                let effect = state
                    .phone
                    .core
                    .lock()
                    .unwrap()
                    .incoming(line, Instant::now());
                if let Some(effect) = effect {
                    persist(&app); // the counter moved on
                    handle(&app, effect);
                }
                true
            },
        );
        if !current() {
            return;
        }
        wait = if heard {
            Duration::from_secs(2)
        } else {
            (wait * 2).min(Duration::from_secs(60))
        };
        std::thread::sleep(wait);
    }
}

/// Parts go out one at a time, in order, from one thread.
fn send_parts(app: &AppHandle, parts: Vec<String>) {
    let state = app.state::<App>();
    let Some(relay) = relay(app) else { return };
    let topic = state.phone.core.lock().unwrap().link.down.clone();
    if topic.is_empty() || parts.is_empty() {
        return;
    }
    let mut outbox = state.phone.outbox.lock().unwrap();
    if outbox.is_none() {
        let (tx, rx) = mpsc::channel::<(String, String, Vec<String>)>();
        std::thread::spawn(move || {
            for (relay, topic, parts) in rx {
                for part in parts {
                    for attempt in 0..3 {
                        if remote::publish(&relay, &topic, &part).is_ok() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(500 * (attempt + 1)));
                    }
                }
            }
        });
        *outbox = Some(tx);
    }
    if let Some(tx) = outbox.as_ref() {
        let _ = tx.send((relay, topic, parts));
    }
}

fn tell(app: &AppHandle, device: &str, msg: Value) {
    let parts = app
        .state::<App>()
        .phone
        .core
        .lock()
        .unwrap()
        .seal_for(device, msg);
    if let Ok(parts) = parts {
        persist(app);
        send_parts(app, parts);
    }
}

fn device_name(app: &AppHandle, device: &str) -> String {
    app.state::<App>()
        .phone
        .core
        .lock()
        .unwrap()
        .link
        .devices
        .iter()
        .find(|d| d.id == device)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "your phone".into())
}

fn handle(app: &AppHandle, effect: Effect) {
    let state = app.state::<App>();
    match effect {
        Effect::PairRequest { name } => {
            // Make sure the question is on screen, even if Settings was closed.
            crate::show_overlay(app, false, None);
            let _ = app.emit_to("main", "phone-pair", json!({ "name": name }));
        }
        Effect::Task { device, text } => {
            let app = app.clone();
            std::thread::spawn(move || run_task(&app, &device, &text));
        }
        Effect::Answer { device, id, allow } => {
            let ok = state
                .phone
                .task
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|t| t.device == device && t.asks.contains(&id));
            if ok {
                if let Some(tx) = state.pending.lock().unwrap().get(&id) {
                    let _ = tx.send(if allow {
                        tasks::Decision::Allow
                    } else {
                        tasks::Decision::Deny
                    });
                }
            }
        }
        Effect::Stop { device } => {
            let mine = state
                .phone
                .task
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|t| t.device == device);
            if mine {
                state.phone.task.lock().unwrap().take();
                crate::halt(app);
                tell(app, &device, json!({"t": "error", "text": "Stopped."}));
            }
        }
        Effect::Ping { device } => {
            let busy = state.engine.is_busy();
            let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Computer".into());
            tell(
                app,
                &device,
                json!({"t": "status", "busy": busy, "computer": computer,
                       "version": app.package_info().version.to_string()}),
            );
        }
    }
}

/// A task from a phone: like a scheduled task, a fresh conversation in
/// which every step asks first.
fn run_task(app: &AppHandle, device: &str, text: &str) {
    let state = app.state::<App>();
    if !state.settings.lock().unwrap().phone_link {
        return;
    }
    // A task whose turn ended without an answer (an error the notch showed,
    // a crash) must not block the link for good.
    {
        let mut slot = state.phone.task.lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|t| t.turn != state.engine.current_turn() || !state.engine.is_busy())
        {
            slot.take();
        }
    }
    let busy = state.engine.is_busy()
        || crate::is_live(app)
        || crate::is_hands_free(app)
        || state.talk.lock().unwrap().is_some()
        || !state.pending.lock().unwrap().is_empty()
        || state.local_pick.lock().unwrap().is_some()
        || state.phone.task.lock().unwrap().is_some();
    if busy {
        tell(
            app,
            device,
            json!({"t": "error", "text": "Agent Desk is busy with something else on the computer. Try again in a moment."}),
        );
        return;
    }
    let name = device_name(app, device);
    state.engine.new_chat();
    tasks::forget_conversation(&state);
    let info = crate::capture_context(app);
    crate::show_overlay(app, false, info);

    // Events can arrive before the turn is known, so expect the next one.
    let expected = state.engine.current_turn() + 1;
    state.scheduled_turn.store(expected, Ordering::SeqCst);
    *state.phone.task.lock().unwrap() = Some(PhoneTask {
        device: device.to_string(),
        turn: expected,
        asks: Vec::new(),
        answer: String::new(),
        mark: 0,
        passing: false,
    });
    tell(app, device, json!({"t": "started", "text": text}));
    let saved: Vec<String> = {
        let s = state.settings.lock().unwrap();
        s.commands.iter().map(|c| c.name.clone()).collect()
    };
    let result = match crate::quick::parse(text, &saved) {
        Some(quick) => tasks::run_quick(app, quick, true),
        None => {
            let prompt = format!(
                "[Task sent from the user's linked phone \"{name}\". The user is away from the computer and sees your reply on the phone; keep it short.]\n{text}"
            );
            crate::send_tracked(app, &prompt, &prompt, true, false)
        }
    };
    match result {
        Ok(turn) => {
            state.scheduled_turn.store(turn, Ordering::SeqCst);
            if let Some(task) = state.phone.task.lock().unwrap().as_mut() {
                task.turn = turn;
            }
            let _ = app.emit_to(
                "main",
                "asked",
                Asked {
                    turn,
                    text: format!("From {name}: {text}"),
                    quiet: false,
                    scheduled: true,
                },
            );
        }
        Err(e) => {
            state.phone.task.lock().unwrap().take();
            tell(app, device, json!({"t": "error", "text": e}));
        }
    }
}

/// Watch the answer and the steps of a phone's task, and pass them on.
pub fn install(app: &AppHandle) {
    let a = app.clone();
    app.listen_any("ai", move |event| {
        let Ok(v) = serde_json::from_str::<Value>(event.payload()) else {
            return;
        };
        let turn = v.get("turn").and_then(Value::as_u64).unwrap_or(0);
        let kind = v.get("kind").and_then(Value::as_str).unwrap_or("");
        let text = v.get("text").and_then(Value::as_str).unwrap_or("");
        let state = a.state::<App>();
        let finished = {
            let mut slot = state.phone.task.lock().unwrap();
            let Some(task) = slot.as_mut().filter(|t| t.turn == turn) else {
                return;
            };
            match kind {
                "delta" | "local" => {
                    if !task.answer.is_empty() && kind == "local" {
                        task.answer.push('\n');
                    }
                    if std::mem::take(&mut task.passing) {
                        let mark = task.mark;
                        task.answer.truncate(mark);
                    }
                    task.answer.push_str(text);
                    None
                }
                "done" => {
                    let task = slot.take().unwrap();
                    let mut answer = task.answer.trim().to_string();
                    if answer.len() > remote::MAX_ANSWER {
                        let mut cut = remote::MAX_ANSWER;
                        while !answer.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        answer.truncate(cut);
                        answer.push_str("\n\n(The rest is on the computer.)");
                    }
                    Some((task.device, json!({"t": "done", "text": answer})))
                }
                "error" | "uncertain" => {
                    let task = slot.take().unwrap();
                    Some((task.device, json!({"t": "error", "text": text})))
                }
                _ => None,
            }
        };
        if let Some((device, msg)) = finished {
            tell(&a, &device, msg);
        }
    });
    let a = app.clone();
    app.listen_any("action", move |event| {
        let Ok(v) = serde_json::from_str::<Value>(event.payload()) else {
            return;
        };
        let turn = v.get("turn").and_then(Value::as_u64).unwrap_or(0);
        let state = a.state::<App>();
        let device = {
            let mut slot = state.phone.task.lock().unwrap();
            let Some(task) = slot.as_mut().filter(|t| t.turn == turn) else {
                return;
            };
            let said = task.answer[task.mark..].trim();
            if !task.passing && !said.is_empty() {
                task.passing = said.chars().count() <= 120 && !said.contains('\n');
                if !task.passing {
                    task.mark = task.answer.len();
                }
            }
            if v.get("status").and_then(Value::as_str) == Some("ask") {
                if let Some(id) = v.get("id").and_then(Value::as_u64) {
                    task.asks.push(id);
                }
            }
            task.device.clone()
        };
        // ntfy.sh allows about 250 messages a day, so "running" is not
        // sent; the phone hears questions and outcomes.
        if v.get("status").and_then(Value::as_str) == Some("running") {
            return;
        }
        let pick = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
        tell(
            &a,
            &device,
            json!({"t": "step", "id": pick("id"), "status": pick("status"),
                   "summary": pick("summary"), "detail": pick("detail"), "result": pick("result")}),
        );
    });
    apply(app);
}

/// Stop or New at the computer: the phone's task is over, tell the phone.
pub fn stopped_here(app: &AppHandle) {
    let task = app.state::<App>().phone.task.lock().unwrap().take();
    if let Some(task) = task {
        tell(
            app,
            &task.device,
            json!({"t": "error", "text": "Stopped at the computer."}),
        );
    }
}

/* ---------- commands for the notch ---------- */

/// The turn of the phone task running now, if any.
pub fn task_turn(phone: &Phone) -> Option<u64> {
    phone.task.lock().unwrap().as_ref().map(|t| t.turn)
}

#[derive(Serialize)]
pub struct PhoneInfo {
    devices: Vec<Value>,
    pairing: bool,
}

#[tauri::command]
pub fn phone_info(app: AppHandle) -> PhoneInfo {
    let state = app.state::<App>();
    let core = state.phone.core.lock().unwrap();
    PhoneInfo {
        devices: core
            .link
            .devices
            .iter()
            .map(|d| json!({"id": d.id, "name": d.name, "added": d.added}))
            .collect(),
        pairing: core.pairing.is_some(),
    }
}

#[derive(Serialize)]
pub struct PairCode {
    svg: String,
    url: String,
    seconds: u64,
}

#[tauri::command(async)]
pub fn phone_pair_start(app: AppHandle, password: String) -> Result<PairCode, String> {
    let state = app.state::<App>();
    let s = state.settings.lock().unwrap().clone();
    if !s.phone_link {
        return Err("Turn on Phone link and save first.".into());
    }
    let relay = remote::check_relay(&s.phone_relay)?;
    let page = s.phone_page.trim().to_string();
    if !page.starts_with("https://") && !page.starts_with("http://127.0.0.1:") {
        return Err("The phone page must be an https:// address.".into());
    }
    let fragment = state
        .phone
        .core
        .lock()
        .unwrap()
        .pair_start(&password, &relay)?;
    persist(&app);
    apply(&app);
    let url = format!("{page}#{fragment}");
    let svg = remote::qr_svg(&url)?;
    Ok(PairCode {
        svg,
        url,
        seconds: remote::PAIR_SECONDS,
    })
}

#[tauri::command(async)]
pub fn phone_pair_answer(app: AppHandle, allow: bool) -> Result<(), String> {
    let state = app.state::<App>();
    let parts = {
        let mut core = state.phone.core.lock().unwrap();
        if allow {
            core.pair_accept()
        } else {
            core.pair_refuse()
        }
    }?;
    persist(&app);
    send_parts(&app, parts);
    apply(&app);
    Ok(())
}

#[tauri::command]
pub fn phone_pair_cancel(app: AppHandle) {
    app.state::<App>().phone.core.lock().unwrap().pairing = None;
    apply(&app);
}

#[tauri::command]
pub fn phone_unlink(app: AppHandle, id: String) -> PhoneInfo {
    {
        let state = app.state::<App>();
        state.phone.core.lock().unwrap().unlink(&id);
        let mut task = state.phone.task.lock().unwrap();
        if task.as_ref().is_some_and(|t| t.device == id) {
            task.take();
        }
    }
    persist(&app);
    apply(&app);
    phone_info(app)
}
