//! Commands understood without a provider or a screenshot.
use crate::{actions, backend::AiEvent, platform, tasks, uia, App};
use serde_json::json;
use std::{
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, PartialEq)]
pub enum Step {
    Open(String),
    Focus(String),
    ReviewSend(String),
    Draft { recipient: String, body: String },
}

/// Whether a plan may run on the device. Opening a console or system tool
/// (`actions::is_powerful_app`) must ask first, and this path cannot ask,
/// so such a request goes the ordinary way, through `checked_call`.
pub fn may_run_here(steps: &[Step]) -> bool {
    !steps
        .iter()
        .any(|s| matches!(s, Step::Open(name) if actions::is_powerful_app(name)))
}

fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())
        .filter(|s| s.eq_ignore_ascii_case(prefix))?;
    text.get(prefix.len()..)
}

fn draft(text: &str) -> Option<Step> {
    let (recipient, body) = if let Some(body) = after(text, "draft exactly ") {
        ("", body)
    } else {
        let rest = after(text, "draft a message to ").or_else(|| after(text, "draft to "))?;
        let i = rest.to_ascii_lowercase().find(" saying exactly ")?;
        let name = rest[..i].trim();
        if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
            return None;
        }
        (name, &rest[i + " saying exactly ".len()..])
    };
    let body = [
        ('"', '"'),
        ('\'', '\''),
        ('\u{201c}', '\u{201d}'),
        ('\u{2018}', '\u{2019}'),
    ]
    .iter()
    .find_map(|(open, close)| body.strip_prefix(*open)?.strip_suffix(*close))
    .unwrap_or(body);
    if body.trim().is_empty() || body.len() > 32000 {
        return None;
    }
    Some(Step::Draft {
        recipient: recipient.into(),
        body: actions::clean_typed_text(body).ok()?,
    })
}

pub fn parse(request: &str) -> Option<Vec<Step>> {
    let mut rest = request.trim_start();
    if let Some(name) = after(rest, "send that to ") {
        return Some(vec![Step::ReviewSend(
            name.trim().trim_end_matches('.').into(),
        )]);
    }
    let mut steps = Vec::new();
    while steps.len() < 8 {
        if let Some(step) = draft(rest) {
            steps.push(step);
            return Some(steps);
        }
        let lower = rest.to_ascii_lowercase();
        let split = lower.find(" then ").map(|i| {
            if lower[..i].ends_with(" and") {
                (i - 4, 10)
            } else {
                (i, 6)
            }
        });
        let segment = split
            .map_or(rest, |(i, _)| &rest[..i])
            .trim()
            .trim_end_matches('.');
        let (name, focus) =
            if let Some(name) = after(segment, "switch to ").or_else(|| after(segment, "focus ")) {
                (name, true)
            } else {
                (
                    after(segment, "open ").or_else(|| after(segment, "launch "))?,
                    false,
                )
            };
        let name = polish_name(name);
        if name.split_whitespace().any(|w| {
            ["and", "then", "with", "in", "at", "to", "on", "my"]
                .iter()
                .any(|s| w.eq_ignore_ascii_case(s))
        }) || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " -()".contains(c))
        {
            return None;
        }
        let name = actions::check_app_name(name).ok()?;
        steps.push(if focus {
            Step::Focus(name)
        } else {
            Step::Open(name)
        });
        let Some((i, n)) = split else {
            return Some(steps);
        };
        rest = &rest[i + n..];
    }
    None
}

/// "Open the Calculator please" is still just Calculator. A comma or an
/// extra clause stays in the name and then fails the plain-command check,
/// so the whole request goes to the model.
fn polish_name(name: &str) -> &str {
    let name = name.trim().trim_end_matches(['.', '!', '?']).trim();
    let name = strip_ascii_suffix(name, " please").unwrap_or(name).trim();
    strip_ascii_prefix(name, "the ").unwrap_or(name).trim()
}

fn strip_ascii_suffix<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    // `get`, not slicing: the cut may fall inside a non-ASCII letter.
    let cut = text.len().checked_sub(suffix.len())?;
    text.get(cut..)
        .filter(|tail| tail.eq_ignore_ascii_case(suffix))
        .and_then(|_| text.get(..cut))
}

fn strip_ascii_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &text[prefix.len()..])
}

/// One app or window a local command can act on.
#[derive(Debug, PartialEq, Clone)]
pub enum Target {
    Window { hwnd: isize, title: String },
    Launch { label: String, target: String },
}

/// What to do once the installed apps and open windows are known.
#[derive(Debug, PartialEq)]
pub enum Resolution {
    One(Target),
    Choose(Vec<Target>),
    Missing(String),
}

/// Recognition, the work before the window is checked, and the wait until
/// that check passes. Kept apart so a slow launch is not blamed on parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTiming {
    pub recognize_us: u128,
    pub dispatch_us: u128,
    pub ready_us: u128,
}

pub struct PendingPick {
    turn: u64,
    /// The name the user said, used to recognise the window after a launch.
    query: String,
    options: Vec<Target>,
    rest: Vec<Step>,
    notes: Vec<String>,
    recognize_us: u128,
    dispatch_us: u128,
}

const MAX_CHOICES: usize = 6;

#[cfg(test)]
pub fn split_phases(marks: [u128; 4]) -> LocalTiming {
    LocalTiming {
        recognize_us: marks[1].saturating_sub(marks[0]),
        dispatch_us: marks[2].saturating_sub(marks[1]),
        ready_us: marks[3].saturating_sub(marks[2]),
    }
}

/// `sorted` is ascending. `p` is 0.5 for the median and 0.95 for the 95th.
#[cfg(test)]
pub fn percentile(sorted: &[u128], p: f64) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((sorted.len() as f64) * p).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// Focus an open window when one matches. Otherwise launch, or ask when
/// several installed apps tie. `focus_only` never launches.
pub fn resolve(
    name: &str,
    focus_only: bool,
    windows: &[actions::WindowInfo],
    start_apps: &[(String, std::path::PathBuf)],
    shortcuts: &[(String, std::path::PathBuf)],
) -> Resolution {
    let found = window_targets(name, windows);
    if !found.is_empty() {
        return cap(name, true, found);
    }
    if focus_only {
        return Resolution::Missing(format!("No open window matches {name}."));
    }
    cap(name, false, launch_targets(name, start_apps, shortcuts))
}

fn cap(name: &str, windows: bool, hits: Vec<Target>) -> Resolution {
    if hits.len() > MAX_CHOICES {
        return Resolution::Missing(if windows {
            format!("Several windows match {name}. Switch to it with the window title.")
        } else {
            format!("Several apps match {name}. Use the full name from the Start menu.")
        });
    }
    match hits.len() {
        0 => Resolution::Missing(format!(
            "No installed app named {name}. Use its name from the Start menu."
        )),
        1 => Resolution::One(hits.into_iter().next().unwrap()),
        _ => Resolution::Choose(hits),
    }
}

fn window_targets(name: &str, windows: &[actions::WindowInfo]) -> Vec<Target> {
    actions::top_windows(name, windows)
        .into_iter()
        .map(|w| Target::Window {
            hwnd: w.0,
            title: w.1.clone(),
        })
        .collect()
}

fn launch_targets(
    name: &str,
    start_apps: &[(String, std::path::PathBuf)],
    shortcuts: &[(String, std::path::PathBuf)],
) -> Vec<Target> {
    let from_start = actions::top_shortcuts(name, start_apps);
    let hits = if !from_start.is_empty() {
        from_start
    } else {
        actions::top_shortcuts(name, shortcuts)
    };
    if !hits.is_empty() {
        return hits
            .into_iter()
            .map(|(label, path)| Target::Launch {
                label: label.clone(),
                target: path.to_string_lossy().into_owned(),
            })
            .collect();
    }
    actions::builtin_app(name)
        .map(|exe| Target::Launch {
            label: name.to_string(),
            target: exe.to_string(),
        })
        .into_iter()
        .collect()
}

fn choice_labels(options: &[Target]) -> Vec<String> {
    let raw: Vec<String> = options
        .iter()
        .map(|t| match t {
            Target::Window { title, .. } => title.clone(),
            Target::Launch { label, .. } => label.clone(),
        })
        .collect();
    raw.iter()
        .enumerate()
        .map(|(i, label)| {
            let dup = raw.iter().filter(|o| o.eq_ignore_ascii_case(label)).count() > 1;
            if dup {
                format!("{label} ({})", i + 1)
            } else {
                label.clone()
            }
        })
        .collect()
}

pub(crate) fn window_is_app(query: &str, title: &str, process: &str) -> bool {
    if actions::window_score(query, title, process) > 0 {
        return true;
    }
    let exe = process.to_ascii_lowercase();
    actions::builtin_app(query).is_some_and(|app| {
        app.eq_ignore_ascii_case(&exe) || app.eq_ignore_ascii_case(exe.trim_end_matches(".exe"))
    }) || (query.eq_ignore_ascii_case("teams") && exe.trim_end_matches(".exe") == "ms-teams")
}

/// List windows first. The Start menu is read only when nothing is open,
/// so a warm focus does not pay for a catalog scan.
fn decide(name: &str, focus: bool) -> (Resolution, u128) {
    let started = Instant::now();
    let windows = platform::list_windows();
    let found = window_targets(name, &windows);
    if !found.is_empty() || focus {
        let resolution = if found.is_empty() {
            Resolution::Missing(format!("No open window matches {name}."))
        } else {
            cap(name, true, found)
        };
        return (resolution, started.elapsed().as_micros());
    }
    let start = uia::start_apps();
    let shortcuts = if actions::top_shortcuts(name, &start).is_empty() {
        platform::start_menu_shortcuts()
    } else {
        Vec::new()
    };
    (
        resolve(name, false, &[], &start, &shortcuts),
        started.elapsed().as_micros(),
    )
}

/// Write an on-device open or switch to the action log, then pass it on.
fn logged(
    app: &AppHandle,
    turn: u64,
    name: &str,
    focus: bool,
    done: Result<(String, u128, u128), String>,
) -> Result<(String, u128, u128), String> {
    let verb = if focus { "Switch to" } else { "Open" };
    let outcome = done.as_ref().map(|d| d.0.clone()).map_err(Clone::clone);
    tasks::log_local(app, turn, &format!("{verb} {name} (on device)"), &outcome);
    done
}

fn perform(
    query: &str,
    target: &Target,
    current: &dyn Fn() -> bool,
) -> Result<(String, u128, u128), String> {
    if !current() {
        return Err("Stopped.".into());
    }
    let started = Instant::now();
    match target {
        Target::Window { hwnd, title } => {
            let live = platform::list_windows();
            if !live.iter().any(|(h, t, _)| h == hwnd && t == title) {
                return Err(format!("{title} is no longer that window."));
            }
            platform::focus_window(*hwnd);
            let dispatch = started.elapsed().as_micros();
            let checked = Instant::now();
            let front = platform::foreground().hwnd == *hwnd;
            let ready = checked.elapsed().as_micros();
            if front {
                Ok((format!("Switched to {title}."), dispatch, ready))
            } else {
                Err(format!("Windows could not focus {title}."))
            }
        }
        Target::Launch { label, target } => {
            // The name said may differ from what it matched ("open prompt"
            // finding Command Prompt): check what would really start.
            if actions::is_powerful_app(label) || actions::is_powerful_app(query) {
                return Err(format!(
                    "{label} can run commands, so Agent Desk asks before opening it. Ask the AI to open it, and allow it when asked."
                ));
            }
            let before: Vec<isize> = platform::list_windows().iter().map(|w| w.0).collect();
            platform::shell_open(target, None)
                .map_err(|e| format!("Could not open {label}: {e}."))?;
            let dispatch = started.elapsed().as_micros();
            let checked = Instant::now();
            let until = Instant::now() + Duration::from_secs(8);
            while current() && Instant::now() < until {
                let live = platform::list_windows();
                let appeared = live.iter().find_map(|(hwnd, title, process)| {
                    let matches = !before.contains(hwnd)
                        && (window_is_app(query, title, process)
                            || window_is_app(label, title, process));
                    matches.then(|| (*hwnd, title.clone()))
                });
                if let Some((hwnd, title)) = appeared {
                    let again = platform::list_windows();
                    if again.iter().any(|(h, t, _)| *h == hwnd && t == &title) {
                        platform::focus_window(hwnd);
                        let ready = checked.elapsed().as_micros();
                        return if platform::foreground().hwnd == hwnd {
                            Ok((format!("Opened {query}."), dispatch, ready))
                        } else {
                            Err(format!(
                                "{query} opened, but Windows did not bring \"{title}\" to the front."
                            ))
                        };
                    }
                }
                thread::sleep(Duration::from_millis(50));
            }
            if !current() {
                return Err("Stopped.".into());
            }
            Err(format!(
                "Windows accepted the launch of {query}, but its window did not appear. Check it before continuing."
            ))
        }
    }
}

fn remember(app: &AppHandle, timing: LocalTiming) {
    *app.state::<App>().last_local_timing.lock().unwrap() = Some(timing);
}

fn finish(app: &AppHandle, turn: u64, notes: &[String], timing: LocalTiming) -> Result<(), String> {
    app.state::<App>().engine.end_local(turn);
    remember(app, timing);
    if !notes.is_empty() {
        app.emit_to(
            "main",
            "ai",
            AiEvent {
                turn,
                kind: "local",
                text: notes.join("\n"),
            },
        )
        .map_err(|e| e.to_string())?;
    }
    app.emit_to(
        "main",
        "ai",
        AiEvent {
            turn,
            kind: "done",
            text: "local".into(),
        },
    )
    .map_err(|e| e.to_string())
}

fn fail(app: &AppHandle, turn: u64, text: String) -> Result<(), String> {
    app.state::<App>().engine.end_local(turn);
    app.emit_to(
        "main",
        "ai",
        AiEvent {
            turn,
            kind: "error",
            text,
        },
    )
    .map_err(|e| e.to_string())
}

/// The choice is stored before the notch shows it, and dropped if the user
/// waits two minutes, stops, or starts something else.
fn offer(
    app: &AppHandle,
    turn: u64,
    name: &str,
    options: Vec<Target>,
    rest: Vec<Step>,
    notes: Vec<String>,
    recognize_us: u128,
    dispatch_us: u128,
) -> Result<(), String> {
    let state = app.state::<App>();
    if state.engine.current_turn() != turn {
        return Err("Stopped.".into());
    }
    let summary = if options.iter().all(|t| matches!(t, Target::Window { .. })) {
        format!("Which {name} window?")
    } else {
        format!("Which {name}?")
    };
    let labels = choice_labels(&options);
    *state.local_pick.lock().unwrap() = Some(PendingPick {
        turn,
        query: name.to_string(),
        options,
        rest,
        notes,
        recognize_us,
        dispatch_us,
    });
    let id = state.action_ids.fetch_add(1, Ordering::SeqCst) + 1;
    if let Err(e) = app.emit_to(
        "main",
        "action",
        json!({
            "id": id,
            "turn": turn,
            "kind": "open_app",
            "summary": summary,
            "detail": "",
            "status": "ask",
            "result": "",
            "always": false,
            "choices": labels,
        }),
    ) {
        state.local_pick.lock().unwrap().take();
        return Err(e.to_string());
    }
    let timeout = app.clone();
    thread::spawn(move || {
        thread::sleep(tasks::ASK_TIMEOUT);
        let state = timeout.state::<App>();
        let drop_it = {
            let mut slot = state.local_pick.lock().unwrap();
            if slot.as_ref().is_some_and(|p| p.turn == turn) && state.engine.current_turn() == turn
            {
                slot.take();
                true
            } else {
                false
            }
        };
        if drop_it {
            let _ = fail(&timeout, turn, "No answer, so that was left undone.".into());
        }
    });
    Ok(())
}

enum Carry {
    Done,
    Wait,
}

fn carry(
    app: &AppHandle,
    turn: u64,
    steps: Vec<Step>,
    mut notes: Vec<String>,
    recognize_us: u128,
    mut dispatch_us: u128,
    mut ready_us: u128,
    current: &dyn Fn() -> bool,
) -> Result<Carry, String> {
    let state = app.state::<App>();
    let mut steps = steps.into_iter();
    while let Some(step) = steps.next() {
        if !current() {
            return Err("Stopped.".into());
        }
        let focus = matches!(&step, Step::Focus(_));
        match step {
            Step::ReviewSend(recipient) => {
                let mut draft = state.verified_draft.lock().unwrap();
                let Some((last, hwnd, title, body)) = draft.as_mut() else {
                    return fail(
                        app,
                        turn,
                        "There is no verified Teams draft to send.".into(),
                    )
                    .map(|()| Carry::Done);
                };
                if last.checked_add(1) != Some(turn) {
                    return fail(
                        app,
                        turn,
                        "Review the draft in Teams before sending.".into(),
                    )
                    .map(|()| Carry::Done);
                }
                let matches: Vec<_> = teams_windows(&recipient)
                    .into_iter()
                    .filter(|(h, t, _)| h == hwnd && t == title)
                    .collect();
                if matches.len() != 1 {
                    return fail(
                        app,
                        turn,
                        "The intended Teams conversation could not be verified.".into(),
                    )
                    .map(|()| Carry::Done);
                }
                *last = turn;
                app.emit_to(
                    "main",
                    "ai",
                    AiEvent {
                        turn,
                        kind: "draft",
                        text: json!({"body":body,"recipient":recipient,"windows":matches,"labels":teams_choice_labels(&matches),"verified":true})
                            .to_string(),
                    },
                )
                .map_err(|e| e.to_string())?;
                break;
            }
            Step::Draft { recipient, body } => {
                if let Err(e) = preview(app, turn, &recipient, &body) {
                    return fail(app, turn, e).map(|()| Carry::Done);
                }
                break;
            }
            Step::Open(name) | Step::Focus(name) => {
                if !state.settings.lock().unwrap().actions_enabled {
                    return fail(
                        app,
                        turn,
                        "Enable desktop actions in Settings to open or switch apps.".into(),
                    )
                    .map(|()| Carry::Done);
                }
                let (resolution, decided) = decide(&name, focus);
                dispatch_us = dispatch_us.saturating_add(decided);
                match resolution {
                    Resolution::Missing(reason) => {
                        notes.push(reason);
                        return fail(app, turn, notes.join("\n")).map(|()| Carry::Done);
                    }
                    Resolution::Choose(options) => {
                        offer(
                            app,
                            turn,
                            &name,
                            options,
                            steps.collect(),
                            notes,
                            recognize_us,
                            dispatch_us,
                        )?;
                        return Ok(Carry::Wait);
                    }
                    Resolution::One(target) => {
                        match logged(app, turn, &name, focus, perform(&name, &target, current)) {
                            Ok((note, dispatch, ready)) => {
                                dispatch_us = dispatch_us.saturating_add(dispatch);
                                ready_us = ready_us.saturating_add(ready);
                                notes.push(note);
                            }
                            Err(e) => {
                                notes.push(e);
                                return fail(app, turn, notes.join("\n")).map(|()| Carry::Done);
                            }
                        }
                    }
                }
            }
        }
    }
    finish(
        app,
        turn,
        &notes,
        LocalTiming {
            recognize_us,
            dispatch_us,
            ready_us,
        },
    )?;
    Ok(Carry::Done)
}

pub fn cancel(state: &App) {
    state.local_pick.lock().unwrap().take();
}

pub fn run(app: &AppHandle, steps: Vec<Step>, recognize: Duration) -> Result<u64, String> {
    let state = app.state::<App>();
    if state.local_pick.lock().unwrap().is_some() {
        return Err("Choose an app, or stop.".into());
    }
    let _desktop = state
        .desktop
        .try_lock()
        .map_err(|_| "A desktop action is already running.")?;
    if state.engine.is_busy() {
        return Err("Finish or stop the current request first.".into());
    }
    let turn = state.engine.begin_local();
    let current = || state.engine.current_turn() == turn && !crate::is_live(app);
    match carry(
        app,
        turn,
        steps,
        Vec::new(),
        recognize.as_micros(),
        0,
        0,
        &current,
    ) {
        Ok(Carry::Wait) => Ok(turn),
        Ok(Carry::Done) => Ok(turn),
        Err(e) => {
            state.engine.end_local(turn);
            Err(e)
        }
    }
}

#[tauri::command(async)]
pub fn pick_local(app: AppHandle, index: usize) -> Result<(), String> {
    let state = app.state::<App>();
    let _desktop = state
        .desktop
        .try_lock()
        .map_err(|_| "A desktop action is already running.")?;
    let pending = {
        let mut slot = state.local_pick.lock().unwrap();
        let pending = slot.take().ok_or("That choice is no longer available.")?;
        if pending.turn != state.engine.current_turn() {
            return Err("Stopped.".into());
        }
        pending
    };
    let turn = pending.turn;
    let Some(target) = pending.options.get(index).cloned() else {
        return fail(&app, turn, "That choice is not available.".into());
    };
    let current = || state.engine.current_turn() == turn && !crate::is_live(&app);
    let done = perform(&pending.query, &target, &current);
    match logged(&app, turn, &pending.query, false, done) {
        Ok((note, dispatch, ready)) => {
            let mut notes = pending.notes;
            notes.push(note);
            match carry(
                &app,
                turn,
                pending.rest,
                notes,
                pending.recognize_us,
                pending.dispatch_us.saturating_add(dispatch),
                ready,
                &current,
            ) {
                Ok(_) => Ok(()),
                Err(e) => {
                    state.engine.end_local(turn);
                    Err(e)
                }
            }
        }
        Err(e) => {
            let mut notes = pending.notes;
            notes.push(e);
            fail(&app, turn, notes.join("\n"))
        }
    }
}

pub fn preview(app: &AppHandle, turn: u64, recipient: &str, body: &str) -> Result<(), String> {
    if recipient.len() > 120
        || recipient.chars().any(char::is_control)
        || body.trim().is_empty()
        || body.len() > 32000
    {
        return Err("The draft or recipient is invalid.".into());
    }
    let body = actions::clean_typed_text(body)?;
    let windows =
        if recipient.is_empty() || !app.state::<App>().settings.lock().unwrap().actions_enabled {
            Vec::new()
        } else {
            teams_windows(recipient)
        };
    let labels = teams_choice_labels(&windows);
    app.emit_to(
        "main",
        "ai",
        AiEvent {
            turn,
            kind: "draft",
            text: json!({"recipient":recipient,"body":body,"windows":windows,"labels":labels})
                .to_string(),
        },
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn normalize_draft(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Work or school Teams and personal Teams are different accounts even
/// when the chat title is the same person.
pub fn teams_account(process: &str) -> &'static str {
    let name = process.rsplit(['\\', '/']).next().unwrap_or(process);
    if name.eq_ignore_ascii_case("ms-teams.exe") {
        "Work or school"
    } else if name.eq_ignore_ascii_case("teams.exe") {
        "Personal"
    } else {
        ""
    }
}

pub fn teams_choice_labels(windows: &[actions::WindowInfo]) -> Vec<String> {
    let raw: Vec<String> = windows
        .iter()
        .map(|(_, title, process)| {
            let who = title
                .split(" | ")
                .find(|part| {
                    let part = part.trim();
                    !part.eq_ignore_ascii_case("chat")
                        && !part.eq_ignore_ascii_case("microsoft teams")
                })
                .unwrap_or(title)
                .trim()
                .to_string();
            match teams_account(process) {
                "" => who,
                account => format!("{who} — {account}"),
            }
        })
        .collect();
    raw.iter()
        .enumerate()
        .map(|(i, label)| {
            let dup = raw.iter().filter(|o| *o == label).count() > 1;
            if dup {
                format!("{label} ({})", i + 1)
            } else {
                label.clone()
            }
        })
        .collect()
}

/// Insert only into a composer that still holds what we last saw. Send
/// only when that composer still holds the exact text the user approved.
pub fn composer_gate(current: &str, previous: &str, body: &str, send: bool) -> Result<(), String> {
    let current = normalize_draft(current);
    let previous = normalize_draft(previous);
    let body = normalize_draft(body);
    if send {
        if current != body {
            return Err("The conversation or draft changed. Review it in Teams.".into());
        }
        return Ok(());
    }
    if current != previous {
        return Err(
            "The destination changed or already has a draft. Your text is available to copy."
                .into(),
        );
    }
    Ok(())
}

/// The user left the conversation and is not in the notch.
pub fn switched_away(front: isize, target: isize, ours: isize) -> bool {
    front != 0 && front != target && front != ours
}

fn teams_windows(recipient: &str) -> Vec<actions::WindowInfo> {
    platform::list_windows()
        .into_iter()
        .filter(|(_, title, process)| {
            ["teams.exe", "ms-teams.exe"]
                .iter()
                .any(|p| process.eq_ignore_ascii_case(p))
                && title.split(" | ").any(|part| {
                    let part = part.trim();
                    !part.eq_ignore_ascii_case("chat")
                        && !part.eq_ignore_ascii_case("microsoft teams")
                        && part.eq_ignore_ascii_case(recipient)
                })
        })
        .collect()
}

#[tauri::command(async)]
pub fn teams_draft(
    app: AppHandle,
    turn: u64,
    recipient: String,
    window: isize,
    title: String,
    body: String,
    send: bool,
) -> Result<String, String> {
    let state = app.state::<App>();
    let _desktop = state
        .desktop
        .try_lock()
        .map_err(|_| "A desktop action is in progress.")?;
    let ours = crate::overlay(&app)
        .map(|w| crate::own_hwnd(&w))
        .unwrap_or(0);
    let guard = || -> Result<(), String> {
        if state.engine.current_turn() != turn
            || crate::is_live(&app)
            || !state.settings.lock().unwrap().actions_enabled
        {
            return Err("Stopped.".into());
        }
        if recipient.is_empty()
            || !teams_windows(&recipient)
                .iter()
                .any(|(h, t, _)| *h == window && *t == title)
        {
            return Err(
                "The Teams conversation changed. Check the destination and copy your draft if needed."
                    .into(),
            );
        }
        if switched_away(platform::foreground().hwnd, window, ours) {
            return Err("You switched windows. Your draft is still here.".into());
        }
        Ok(())
    };
    guard()?;
    if body.trim().is_empty() || body.len() > 32000 {
        return Err("Enter a draft of up to 32 KB.".into());
    }
    let body = actions::clean_typed_text(&body)?;
    let identity = (turn, window, title.clone(), body.clone());
    if send && state.verified_draft.lock().unwrap().as_ref() != Some(&identity) {
        return Err("Review and insert the exact draft before sending.".into());
    }
    if send
        && crate::recovery::load_send(&state.dir)
            .is_some_and(|saved| crate::recovery::send_blocks_replay(&saved, &recipient, &body))
    {
        return Err("Already attempted this send. Check the conversation.".into());
    }
    let previous = state.verified_draft.lock().unwrap().clone();
    let prior_body = previous
        .as_ref()
        .filter(|(t, h, title_before, _)| *t == turn && *h == window && title_before == &title)
        .map(|entry| entry.3.as_str())
        .unwrap_or("");
    let mark_app = app.clone();
    let mark_recipient = recipient.clone();
    let mark_body = body.clone();
    let result = uia::teams_composer(window, &body, send, prior_body, guard, || {
        // Record the press before the button is invoked. A crash here must
        // not send the same text again.
        let state = mark_app.state::<App>();
        crate::recovery::save_send(
            &state.dir,
            &crate::recovery::PendingSend {
                turn,
                recipient: mark_recipient.clone(),
                body: mark_body.clone(),
                at: crate::recovery::now(),
            },
        )
        .expect("send is not invoked unless its recovery marker is durable");
        state
            .last_teams_send
            .store(turn, std::sync::atomic::Ordering::SeqCst);
    })?;
    if !send {
        *state.verified_draft.lock().unwrap() = Some(identity);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consoles_and_system_tools_are_not_opened_here() {
        for request in [
            "Open Command Prompt",
            "open powershell",
            "launch Terminal",
            "open regedit",
        ] {
            let plan = parse(request).expect(request);
            assert!(!may_run_here(&plan), "{request} must go the way that asks");
        }
        let plan = parse("Open Calculator and then open cmd").unwrap();
        assert!(!may_run_here(&plan));
        assert!(may_run_here(&parse("open Paint").unwrap()));
        assert!(may_run_here(&parse("switch to Notepad").unwrap()));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens a disposable WinForms editor on an interactive desktop"]
    fn windows_desktop_round_trip() {
        use std::{
            os::windows::process::CommandExt,
            process::{Child, Command},
        };
        struct Fixture(Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let script = r#"
            Add-Type -AssemblyName System.Windows.Forms
            $form = New-Object Windows.Forms.Form
            $form.Text = "Agent Desk fixture $PID"
            $editor = New-Object Windows.Forms.TextBox
            $editor.AccessibleName = 'Type a message'
            $send = New-Object Windows.Forms.Button
            $send.Text = 'Send'
            $send.Top = 45
            $send.Add_Click({ $form.Text = "Submitted fixture $PID" })
            $form.Controls.AddRange(@($editor,$send))
            [void]$form.ShowDialog()
        "#;
        let fixture = Fixture(
            Command::new("powershell.exe")
                .args(["-NoProfile", "-STA", "-Command", script])
                .creation_flags(0x08000000)
                .spawn()
                .unwrap(),
        );
        let title = format!("Agent Desk fixture {}", fixture.0.id());
        let start = Instant::now();
        let hwnd = loop {
            if let Some((hwnd, _, _)) = platform::list_windows()
                .into_iter()
                .find(|(_, t, _)| t == &title)
            {
                break hwnd;
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "fixture did not open"
            );
            thread::sleep(Duration::from_millis(50));
        };
        let mut recognize = Vec::new();
        let mut dispatch = Vec::new();
        let mut ready = Vec::new();
        for _ in 0..30 {
            let started = Instant::now();
            let steps = parse(&format!("switch to {title}")).unwrap();
            let recognized = started.elapsed().as_micros();
            let [Step::Focus(name)] = steps.as_slice() else {
                panic!("unexpected route")
            };
            let (resolution, decided) = decide(name, true);
            let Resolution::One(target) = resolution else {
                panic!("warm focus was not a single window: {resolution:?}")
            };
            let (_note, issued, checked) = perform(name, &target, &|| true).unwrap();
            recognize.push(recognized);
            dispatch.push(decided.saturating_add(issued));
            ready.push(checked);
        }
        let report = |label: &str, mut samples: Vec<u128>| {
            samples.sort();
            eprintln!(
                "{label}: median {} us, p95 {} us",
                percentile(&samples, 0.5),
                percentile(&samples, 0.95)
            );
        };
        eprintln!("30 warm focus operations, verified foreground");
        report("recognition", recognize);
        report("dispatch", dispatch);
        report("window ready", ready);
        if actions::top_windows("Notepad", &platform::list_windows()).is_empty() {
            let mut cold_r = Vec::new();
            let mut cold_d = Vec::new();
            let mut cold_w = Vec::new();
            for _ in 0..5 {
                let started = Instant::now();
                assert!(parse("Open Notepad").is_some());
                let recognized = started.elapsed().as_micros();
                let (resolution, decided) = decide("Notepad", false);
                let Resolution::One(target) = resolution else {
                    panic!("notepad launch was not a single target: {resolution:?}")
                };
                let (note, issued, checked) = perform("Notepad", &target, &|| true).unwrap();
                assert!(note.starts_with("Opened"), "{note}");
                let hwnd = platform::foreground().hwnd;
                unsafe {
                    use std::ffi::c_void;
                    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                    let _ = PostMessageW(
                        Some(HWND(hwnd as *mut c_void)),
                        WM_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                let closing = Instant::now();
                while platform::list_windows().iter().any(|w| w.0 == hwnd) {
                    assert!(
                        closing.elapsed() < Duration::from_secs(5),
                        "notepad did not close"
                    );
                    thread::sleep(Duration::from_millis(40));
                }
                cold_r.push(recognized);
                cold_d.push(decided.saturating_add(issued));
                cold_w.push(checked);
            }
            eprintln!("5 cold Notepad launches, verified the window appeared");
            report("cold recognition", cold_r);
            report("cold dispatch", cold_d);
            report("cold window ready", cold_w);
        } else {
            eprintln!("cold launch not measured: Notepad is already open");
        }
        let body = "  exact — café 🪁  ";
        let started = std::sync::atomic::AtomicBool::new(false);
        let mark = || started.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(uia::teams_composer(hwnd, body, false, "", || Err("no".into()), mark).is_err());
        assert!(!started.load(std::sync::atomic::Ordering::SeqCst));
        uia::teams_composer(hwnd, body, false, "", || Ok(()), mark).unwrap();
        assert!(uia::teams_composer(hwnd, "replacement", false, "", || Ok(()), mark).is_err());
        assert!(uia::teams_composer(hwnd, "different", true, "", || Ok(()), mark).is_err());
        assert!(!started.load(std::sync::atomic::Ordering::SeqCst));
        uia::teams_composer(hwnd, body, true, "", || Ok(()), mark).unwrap();
        assert!(started.load(std::sync::atomic::Ordering::SeqCst));
        let until = Instant::now() + Duration::from_secs(3);
        while !platform::list_windows()
            .iter()
            .any(|(h, t, _)| *h == hwnd && t == &format!("Submitted fixture {}", fixture.0.id()))
        {
            assert!(
                Instant::now() < until,
                "fixture did not acknowledge submission"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }
    #[test]
    fn non_ascii_names_never_panic() {
        for request in [
            "open café",
            "open 日本語",
            "launch Ωmega please",
            "open é",
            "open ñ ple",
        ] {
            let _ = parse(request);
        }
        assert_eq!(
            parse("open café please"),
            Some(vec![Step::Open("café".into())])
        );
    }

    #[test]
    fn consumes_the_whole_request() {
        assert_eq!(
            parse("Open Calculator and then launch Paint.")
                .unwrap()
                .len(),
            2
        );
        for text in [
            "How do I open Paint?",
            "Open Paint and explain this",
            "Open Paint then explain this",
            "Open https://example.com",
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
        assert_eq!(
            parse("Open the Calculator please.").unwrap(),
            vec![Step::Open("Calculator".into())]
        );
        assert!(parse("Open Calculator").is_some());
        assert!(parse("launch Paint").is_some());
        assert!(parse("switch to Notepad").is_some());
    }
    #[test]
    fn two_installed_apps_are_a_choice_and_one_window_is_focused() {
        let start = [
            ("Microsoft Teams (work or school)", "work.lnk"),
            ("Microsoft Teams classic", "classic.lnk"),
        ]
        .into_iter()
        .map(|(n, p)| (n.to_string(), std::path::PathBuf::from(p)))
        .collect::<Vec<_>>();
        let steps = parse("Open Teams").unwrap();
        let [Step::Open(name)] = steps.as_slice() else {
            panic!("open");
        };
        assert_eq!(
            resolve(name, false, &[], &start, &[]),
            Resolution::Choose(vec![
                Target::Launch {
                    label: "Microsoft Teams (work or school)".into(),
                    target: "work.lnk".into(),
                },
                Target::Launch {
                    label: "Microsoft Teams classic".into(),
                    target: "classic.lnk".into(),
                },
            ])
        );
        let windows = vec![(7, "Calculator".into(), "ApplicationFrameHost.exe".into())];
        assert_eq!(
            resolve("Calculator", false, &windows, &[], &[]),
            Resolution::One(Target::Window {
                hwnd: 7,
                title: "Calculator".into(),
            })
        );
        assert_eq!(
            resolve("Calculator", false, &[], &[], &[]),
            Resolution::One(Target::Launch {
                label: "Calculator".into(),
                target: "calc.exe".into(),
            })
        );
        assert!(matches!(
            resolve("Calculator", true, &[], &[], &[]),
            Resolution::Missing(_)
        ));
    }

    #[test]
    fn recognition_dispatch_and_ready_are_separate() {
        let phases = split_phases([1_000, 1_040, 1_090, 1_400]);
        assert_eq!(phases.recognize_us, 40);
        assert_eq!(phases.dispatch_us, 50);
        assert_eq!(phases.ready_us, 310);
        let mut warm = [10_u128, 30, 20, 40, 100];
        warm.sort();
        assert_eq!(percentile(&warm, 0.5), 30);
        assert_eq!(percentile(&warm, 0.95), 100);
    }

    #[test]
    fn preserves_the_literal_body() {
        assert_eq!(
            parse("Draft to Priya saying exactly \"  hi\nthen open Paint  \""),
            Some(vec![Step::Draft {
                recipient: "Priya".into(),
                body: "  hi\nthen open Paint  ".into()
            }])
        );
        let exact = "I'll be 10 minutes late.\nSee you — 🪁";
        assert_eq!(
            parse(&format!(
                "Draft a message to Priya saying exactly \"{exact}\""
            )),
            Some(vec![Step::Draft {
                recipient: "Priya".into(),
                body: exact.into()
            }])
        );
        assert!(parse("Write a polite reply asking for Friday instead").is_none());
    }

    #[test]
    fn two_priyas_are_different_accounts() {
        let windows: Vec<actions::WindowInfo> = vec![
            (
                1,
                "Chat | Priya | Microsoft Teams".into(),
                "ms-teams.exe".into(),
            ),
            (
                2,
                "Chat | Priya | Microsoft Teams".into(),
                "teams.exe".into(),
            ),
        ];
        let found: Vec<_> = windows
            .iter()
            .filter(|(_, title, process)| {
                ["teams.exe", "ms-teams.exe"]
                    .iter()
                    .any(|p| process.eq_ignore_ascii_case(p))
                    && title
                        .split(" | ")
                        .any(|part| part.trim().eq_ignore_ascii_case("Priya"))
            })
            .cloned()
            .collect();
        assert_eq!(
            teams_choice_labels(&found),
            ["Priya — Work or school", "Priya — Personal"]
        );
    }

    #[test]
    fn drafts_keep_exact_text_and_existing_words() {
        let body = "I'll be 10 minutes late.\nSee you — 🪁";
        assert!(composer_gate("", "", body, false).is_ok());
        assert!(composer_gate("already typing", "", body, false).is_err());
        assert!(composer_gate(body, body, body, true).is_ok());
        assert!(composer_gate(&body.replace('\n', "\r\n"), body, body, true).is_ok());
        assert!(composer_gate("I'll be 10 minutes late.", body, body, true).is_err());
        assert!(switched_away(9, 4, 1));
        assert!(!switched_away(4, 4, 1));
        assert!(!switched_away(1, 4, 1));
        assert!(!switched_away(0, 4, 1));
    }
}
