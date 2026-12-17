//! Noticing when the AI goes round in circles on the desktop.
//!
//! A model that cannot see why a step did not work tends to try it again,
//! and again: the same click on a button that does nothing, a scroll at the
//! bottom of a page, two windows switched back and forth. Every try costs a
//! round trip (1–2 s) and can go on for minutes. The guard remembers each
//! step of the current request with what came back, and refuses a step
//! that has already been tried twice with the same result, or that repeats
//! a short cycle. If the AI carries on anyway, every further step of the
//! request is refused so it has to stop and tell the user.
//!
//! A step whose result changed (the screen moved on) is never a loop, so
//! honest repetition, like scrolling down a long page, is not caught. Pure
//! logic, so it is tested on its own.

use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// How many earlier steps of a request are remembered.
const MEMORY: usize = 12;
/// The same step with the same result this many times: no more.
const SAME_TIMES: usize = 2;
/// Waiting for something to load may rightly be repeated a little longer.
const WAIT_TIMES: usize = 5;
/// After this many refusals in one request, nothing more runs in it.
const STRIKES: u32 = 2;
/// No request needs more steps than this (a long flight search took 96).
pub const MAX_STEPS: u32 = 200;

/// What to do with the next step.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Go,
    /// Do not run it; the text goes back to the AI.
    Refuse(String),
    /// Do not run it or anything else in this request. `first`: the
    /// request has just been stopped (say so once, not for every try).
    Halt {
        why: String,
        first: bool,
    },
}

#[derive(Default)]
pub struct Guard {
    turn: u64,
    /// (step, result) fingerprints, oldest first.
    done: Vec<(u64, u64)>,
    /// Whether each of those came back with something not seen before in
    /// this request: progress.
    fresh: Vec<bool>,
    steps: u32,
    strikes: u32,
    told: bool,
}

/// A fingerprint of a call: its name and arguments, minus the AI's own
/// "consequential" flag (which changes nothing on screen).
pub fn call_print(name: &str, args: &Value) -> u64 {
    let mut args = args.clone();
    if let Some(map) = args.as_object_mut() {
        map.remove("consequential");
    }
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    // serde_json keeps object keys sorted, so equal arguments print alike.
    args.to_string().hash(&mut h);
    h.finish()
}

/// A fingerprint of what came back, including whether it failed.
pub fn result_print(text: &str, failed: bool) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    failed.hash(&mut h);
    h.finish()
}

impl Guard {
    fn for_turn(&mut self, turn: u64) {
        if self.turn != turn {
            *self = Guard {
                turn,
                ..Default::default()
            };
        }
    }

    /// Before a step runs. `is_wait`: a plain wait, allowed more repeats.
    pub fn check(&mut self, turn: u64, call: u64, is_wait: bool) -> Verdict {
        self.for_turn(turn);
        if self.strikes >= STRIKES {
            return self.halt(HALT.into());
        }
        if self.steps >= MAX_STEPS {
            return self.halt(format!(
                "This request has already taken {MAX_STEPS} steps, which is too many. Stop and tell the user how far you got and what is in the way."
            ));
        }
        let limit = if is_wait { WAIT_TIMES } else { SAME_TIMES };
        // The same step that already came back the same way `limit` times,
        // with no progress from any other step since, is not tried again.
        // (Switching to a window again after copying something new there
        // is progress, so copying between two windows is not a loop.)
        let since = self
            .done
            .iter()
            .zip(&self.fresh)
            .rposition(|((c, _), fresh)| *fresh && *c != call)
            .map_or(0, |i| i + 1);
        let recent = &self.done[since..];
        if let Some(&(_, last)) = recent.iter().rev().find(|(c, _)| *c == call) {
            let same = recent
                .iter()
                .filter(|(c, r)| *c == call && *r == last)
                .count();
            if same >= limit {
                return self.strike(
                    "You already did exactly this step and nothing changed. Do not repeat it: try something different, or stop and tell the user what is in the way.",
                );
            }
        }
        // A cycle: the last 2 or 3 steps, with the same results, came just
        // before them too, and this step starts the cycle a third time.
        for period in [2, 3] {
            let n = self.done.len();
            if n >= period * 2 {
                let a = &self.done[n - period..];
                let b = &self.done[n - 2 * period..n - period];
                // (One step over and over is the rule above, with its own limit.)
                if a == b && a[0].0 == call && a.iter().any(|x| x.0 != call) {
                    return self.strike(
                        "You are going round in circles: the last steps repeat with the same results. Do not repeat them: try something different, or stop and tell the user what is in the way.",
                    );
                }
            }
        }
        Verdict::Go
    }

    fn strike(&mut self, text: &str) -> Verdict {
        self.strikes += 1;
        if self.strikes >= STRIKES {
            self.halt(HALT.into())
        } else {
            Verdict::Refuse(text.into())
        }
    }

    fn halt(&mut self, why: String) -> Verdict {
        let first = !self.told;
        self.told = true;
        Verdict::Halt { why, first }
    }

    /// After a step ran (or failed), with what came back.
    pub fn record(&mut self, turn: u64, call: u64, result: u64) {
        self.for_turn(turn);
        self.steps += 1;
        self.fresh.push(!self.done.contains(&(call, result)));
        self.done.push((call, result));
        if self.done.len() > MEMORY {
            self.done.remove(0);
            self.fresh.remove(0);
        }
    }
}

const HALT: &str = "Agent Desk stopped this request because it kept repeating steps that did not work. Do not call any more tools. Tell the user what you were trying to do and what seems to be in the way.";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn c(name: &str, args: Value) -> u64 {
        call_print(name, &args)
    }

    #[test]
    fn the_same_step_with_the_same_result_is_tried_twice_only() {
        let mut g = Guard::default();
        let click = c("click", json!({"element": 4}));
        let same = result_print("Clicked. Screen: A", false);
        for _ in 0..2 {
            assert_eq!(g.check(1, click, false), Verdict::Go);
            g.record(1, click, same);
        }
        assert!(matches!(g.check(1, click, false), Verdict::Refuse(_)));
        // Something else that changes things makes it worth one more try;
        // the same nothing again ends the request.
        let other = c("press_keys", json!({"keys": "Tab"}));
        assert_eq!(g.check(1, other, false), Verdict::Go);
        g.record(1, other, result_print("x", false));
        assert_eq!(g.check(1, click, false), Verdict::Go);
        g.record(1, click, same);
        assert_eq!(g.check(1, click, false), Verdict::Go);
        g.record(1, click, same);
        assert!(matches!(
            g.check(1, click, false),
            Verdict::Halt { first: true, .. }
        ));
        assert!(
            matches!(g.check(1, other, false), Verdict::Halt { first: false, .. }),
            "nothing more runs, and it is said once"
        );
        // A new request starts clean.
        assert_eq!(g.check(2, click, false), Verdict::Go);
    }

    #[test]
    fn a_step_whose_result_changes_is_not_a_loop() {
        let mut g = Guard::default();
        let scroll = c("scroll", json!({"direction": "down"}));
        for i in 0..20 {
            assert_eq!(g.check(1, scroll, false), Verdict::Go, "scroll {i}");
            g.record(1, scroll, result_print(&format!("page part {i}"), false));
        }
        // At the bottom the page stops changing: then it is caught.
        g.record(1, scroll, result_print("bottom", false));
        g.record(1, scroll, result_print("bottom", false));
        assert!(matches!(g.check(1, scroll, false), Verdict::Refuse(_)));
    }

    #[test]
    fn the_same_failure_is_not_retried_for_ever() {
        let mut g = Guard::default();
        let open = c("open_app", json!({"name": "Photoshop"}));
        let fail = result_print("There is no app called Photoshop", true);
        g.record(1, open, fail);
        assert_eq!(g.check(1, open, false), Verdict::Go);
        g.record(1, open, fail);
        assert!(matches!(g.check(1, open, false), Verdict::Refuse(_)));
    }

    #[test]
    fn waiting_may_repeat_a_little_longer() {
        let mut g = Guard::default();
        let wait = c("wait", json!({"seconds": 2}));
        let same = result_print("Waited.", false);
        for _ in 0..5 {
            assert_eq!(g.check(1, wait, true), Verdict::Go);
            g.record(1, wait, same);
        }
        assert!(matches!(g.check(1, wait, true), Verdict::Refuse(_)));
    }

    #[test]
    fn back_and_forth_is_caught() {
        let mut g = Guard::default();
        let a = c("focus_window", json!({"name": "Chrome"}));
        let b = c("focus_window", json!({"name": "Word"}));
        let (ra, rb) = (
            result_print("In Chrome", false),
            result_print("In Word", false),
        );
        g.record(1, a, ra);
        g.record(1, b, rb);
        g.record(1, a, ra);
        g.record(1, b, rb);
        assert!(matches!(g.check(1, a, false), Verdict::Refuse(_)));
        // Three steps round and round too.
        let mut g = Guard::default();
        let x = c("click", json!({"element": 1}));
        for _ in 0..2 {
            g.record(1, a, ra);
            g.record(1, b, rb);
            g.record(1, x, rb);
        }
        assert!(matches!(g.check(1, a, false), Verdict::Refuse(_)));
    }

    #[test]
    fn copying_between_two_windows_is_not_a_loop() {
        let mut g = Guard::default();
        let chrome = c("focus_window", json!({"name": "Chrome"}));
        let word = c("focus_window", json!({"name": "Word"}));
        let copy = c("press_keys", json!({"keys": "Ctrl+C"}));
        let paste = c("press_keys", json!({"keys": "Ctrl+V"}));
        for i in 0..6 {
            assert_eq!(g.check(1, chrome, false), Verdict::Go, "round {i}");
            g.record(1, chrome, result_print("In Chrome", false));
            g.record(1, copy, result_print(&format!("copied {i}"), false));
            assert_eq!(g.check(1, word, false), Verdict::Go, "round {i}");
            g.record(1, word, result_print("In Word", false));
            g.record(1, paste, result_print(&format!("document {i}"), false));
        }
    }

    #[test]
    fn the_consequential_flag_does_not_make_a_step_new() {
        assert_eq!(
            c("click", json!({"element": 2})),
            c("click", json!({"element": 2, "consequential": true}))
        );
        assert_ne!(
            c("click", json!({"element": 2})),
            c("click", json!({"element": 3}))
        );
    }

    #[test]
    fn too_many_steps_ends_the_request() {
        let mut g = Guard::default();
        for i in 0..MAX_STEPS {
            let step = c("scroll", json!({"amount": i}));
            assert_eq!(g.check(1, step, false), Verdict::Go);
            g.record(1, step, result_print(&i.to_string(), false));
        }
        assert!(matches!(
            g.check(1, c("scroll", json!({})), false),
            Verdict::Halt { first: true, .. }
        ));
        assert!(matches!(
            g.check(1, c("scroll", json!({})), false),
            Verdict::Halt { first: false, .. }
        ));
    }
}
