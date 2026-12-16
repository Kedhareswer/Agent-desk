//! More requests answered on this computer, with no AI round trip and no
//! screenshot: web addresses, web searches, the user's own folders, saved
//! commands, one key chord, quoted typing, scrolling, moving between tabs
//! and pages, and the time or date.
//!
//! Pure: it only turns words into Agent Desk's own tool calls. Those calls
//! then go through `tasks::checked_call` like any step the AI asks for, so
//! the same checks and confirmations apply. Anything that is not an exact
//! match returns `None` and goes to the AI as before, so "how do I open
//! google.com" or "search for cats and then open the first result" are
//! never misread.

use serde_json::{json, Value};

#[derive(Debug, PartialEq)]
pub enum Quick {
    /// Agent Desk's own tool calls, run one after another, and the line the
    /// notch shows when they are done.
    Steps {
        steps: Vec<Value>,
        done: String,
    },
    /// Answered from the clock.
    Time,
    Date,
}

/// Folders under the user's home that "open my downloads" may mean.
const FOLDERS: [(&str, &str); 6] = [
    ("downloads", "Downloads"),
    ("documents", "Documents"),
    ("desktop", "Desktop"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("videos", "Videos"),
];

/// `request` is what the user said or typed; `commands` are the names of
/// the commands they saved in Settings.
pub fn parse(request: &str, commands: &[String]) -> Option<Quick> {
    let text = tidy(request)?;
    let lower = text.to_lowercase();

    if [
        "what time is it",
        "what's the time",
        "whats the time",
        "what is the time",
        "time",
    ]
    .contains(&lower.as_str())
    {
        return Some(Quick::Time);
    }
    if [
        "what's the date",
        "whats the date",
        "what is the date",
        "what's today's date",
        "what is today's date",
        "what day is it",
        "what day is it today",
        "date",
    ]
    .contains(&lower.as_str())
    {
        return Some(Quick::Date);
    }

    // Getting around the window in front: "scroll down", "next tab", "go
    // back". Whole phrases only, so "scroll down to the pricing table" or
    // "go back to the draft and fix it" still go to the AI.
    if let Some((direction, amount)) = scroll_words(&lower) {
        return Some(steps(
            vec![
                json!({"name": "scroll", "arguments": {"direction": direction, "amount": amount}}),
            ],
            format!("Scrolled {direction}"),
        ));
    }
    if let Some((_, keys, done)) = MOVES
        .iter()
        .find(|(words, ..)| words.contains(&lower.as_str()))
    {
        return Some(steps(
            vec![json!({"name": "press_keys", "arguments": {"keys": keys}})],
            done.to_string(),
        ));
    }

    // Web address: "open github.com", "go to https://example.org/docs".
    for verb in ["open ", "go to ", "visit ", "browse to "] {
        if let Some(rest) = strip(&text, verb) {
            if let Some(url) = web_address(rest) {
                return Some(steps(
                    vec![json!({"name": "open_url", "arguments": {"url": url}})],
                    format!("Opened {url}"),
                ));
            }
        }
    }

    // Search: "search for X", "google X", "search youtube for X".
    for (prefix, site) in [
        ("search youtube for ", Site::YouTube),
        ("youtube search ", Site::YouTube),
        ("search the web for ", Site::Web),
        ("search google for ", Site::Web),
        ("search for ", Site::Web),
        ("google ", Site::Web),
    ] {
        if let Some(query) = strip(&text, prefix) {
            let query = query.trim();
            let low = query.to_lowercase();
            // A second instruction belongs to the AI.
            if query.is_empty()
                || query.chars().count() > 200
                || [" then ", " and open ", " and click ", " and send "]
                    .iter()
                    .any(|w| low.contains(w))
            {
                return None;
            }
            let url = site.url(query);
            return Some(steps(
                vec![json!({"name": "open_url", "arguments": {"url": url}})],
                format!("Searched {} for {query}", site.name()),
            ));
        }
    }

    // The user's own folders: "open my downloads", "open documents folder".
    if let Some(rest) = strip(&text, "open ") {
        let rest = rest.to_lowercase();
        let rest = rest.strip_prefix("my ").unwrap_or(&rest);
        let rest = rest.strip_prefix("the ").unwrap_or(rest);
        let rest = rest.strip_suffix(" folder").unwrap_or(rest).trim();
        if let Some((_, folder)) = FOLDERS.iter().find(|(word, _)| *word == rest) {
            return Some(steps(
                vec![json!({"name": "open_path", "arguments": {"path": folder}})],
                format!("Opened {folder}"),
            ));
        }
    }

    // A saved command, by its exact name: "run Build site".
    if let Some(name) = strip(&text, "run ") {
        let name = name.trim();
        if let Some(saved) = commands.iter().find(|c| c.eq_ignore_ascii_case(name)) {
            return Some(steps(
                vec![json!({"name": "run_saved_command", "arguments": {"name": saved}})],
                format!("Ran {saved}"),
            ));
        }
        return None;
    }

    // One key chord: "press ctrl+t". Only well-formed chords; "press the
    // blue button" goes to the AI.
    if let Some(keys) = strip(&text, "press ") {
        let keys = keys.trim();
        if is_chord(keys) {
            return Some(steps(
                vec![json!({"name": "press_keys", "arguments": {"keys": keys}})],
                format!("Pressed {keys}"),
            ));
        }
        return None;
    }

    // Typing needs the exact words in quotes: "type a reply" is a request
    // for the AI to write something.
    if let Some(rest) = strip(request.trim(), "type ") {
        if let Some(words) = quoted(rest.trim()) {
            return Some(steps(
                vec![json!({"name": "type_text", "arguments": {"text": words}})],
                "Typed it".into(),
            ));
        }
    }
    None
}

/// Phrases that are one harmless shortcut in the window in front. All of
/// these chords are in `Keys::is_harmless`, so they run without a question.
const MOVES: [(&[&str], &str, &str); 7] = [
    (
        &["next tab", "go to the next tab", "switch to the next tab"],
        "Ctrl+Tab",
        "Next tab",
    ),
    (
        &[
            "previous tab",
            "go to the previous tab",
            "switch to the previous tab",
            "last tab",
        ],
        "Ctrl+Shift+Tab",
        "Previous tab",
    ),
    (
        &["new tab", "open a new tab", "open new tab"],
        "Ctrl+T",
        "New tab",
    ),
    (
        &["go back", "go back a page", "previous page"],
        "Alt+Left",
        "Went back",
    ),
    (
        &["go forward", "go forward a page", "next page"],
        "Alt+Right",
        "Went forward",
    ),
    (&["page down"], "PageDown", "Page down"),
    (&["page up"], "PageUp", "Page up"),
];

/// "scroll down", "scroll up a bit", "scroll down a lot": the direction and
/// how many lines. Nothing else may follow.
fn scroll_words(lower: &str) -> Option<(&'static str, i64)> {
    let rest = lower.strip_prefix("scroll ")?;
    let (direction, rest) = ["down", "up", "left", "right"]
        .into_iter()
        .find_map(|d| rest.strip_prefix(d).map(|r| (d, r.trim())))?;
    let amount = match rest {
        "" => 8,
        "a bit" | "a little" | "a little bit" | "slightly" => 3,
        "more" | "a bit more" | "a little more" => 5,
        "a lot" | "a lot more" | "far" => 20,
        _ => return None,
    };
    Some((direction, amount))
}

fn steps(steps: Vec<Value>, done: String) -> Quick {
    Quick::Steps { steps, done }
}

/// Trim, drop a final ".", "!" or "please", refuse anything with a line break
/// or that is clearly a question about how to do it.
fn tidy(request: &str) -> Option<String> {
    let t = request.trim();
    if t.is_empty() || t.len() > 400 || t.contains(['\n', '\r']) {
        return None;
    }
    let mut t = t.trim_end_matches(['.', '!', '?']).trim();
    for tail in [", please", " please"] {
        let cut = t.len().saturating_sub(tail.len());
        if let (Some(rest), Some(end)) = (t.get(..cut), t.get(cut..)) {
            if end.eq_ignore_ascii_case(tail) {
                t = rest;
            }
        }
    }
    for head in ["please ", "can you ", "could you "] {
        if let Some(rest) = strip(t, head) {
            t = rest;
        }
    }
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// Case-insensitive prefix, never cutting inside a letter.
fn strip<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .and_then(|_| text.get(prefix.len()..))
}

/// "github.com", "www.example.org/docs?a=1" or a full http(s) link, with no
/// spaces. Returned with https:// in front when it had no scheme.
fn web_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 300 || raw.contains(char::is_whitespace) {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let (url, rest) = if lower.starts_with("https://") || lower.starts_with("http://") {
        let at = raw.find("://")? + 3;
        (raw.to_string(), &raw[at..])
    } else {
        (format!("https://{raw}"), raw)
    };
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.split(':').next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last()?;
    let ok = labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && (2..=24).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        && url.chars().all(|c| c.is_ascii_graphic());
    ok.then_some(url)
}

#[derive(Clone, Copy)]
enum Site {
    Web,
    YouTube,
}

impl Site {
    fn url(self, query: &str) -> String {
        let q = encode(query);
        match self {
            Site::Web => format!("https://www.google.com/search?q={q}"),
            Site::YouTube => format!("https://www.youtube.com/results?search_query={q}"),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Site::Web => "the web",
            Site::YouTube => "YouTube",
        }
    }
}

/// Form encoding for a search box: letters and digits stay, spaces become
/// "+", everything else is %XX of its UTF-8 bytes.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// "ctrl+t", "Alt+Tab", "f5", "ctrl+shift+esc": known key names joined by +.
fn is_chord(keys: &str) -> bool {
    const NAMES: [&str; 30] = [
        "ctrl",
        "control",
        "alt",
        "shift",
        "win",
        "windows",
        "enter",
        "return",
        "esc",
        "escape",
        "tab",
        "space",
        "backspace",
        "delete",
        "del",
        "home",
        "end",
        "pageup",
        "pagedown",
        "pgup",
        "pgdn",
        "up",
        "down",
        "left",
        "right",
        "insert",
        "ins",
        "plus",
        "minus",
        "printscreen",
    ];
    let parts: Vec<String> = keys.split('+').map(|p| p.trim().to_lowercase()).collect();
    !parts.is_empty()
        && parts.len() <= 4
        && parts.iter().all(|p| {
            NAMES.contains(&p.as_str())
                || (p.len() == 1 && p.chars().all(|c| c.is_ascii_alphanumeric()))
                || (p.len() >= 2
                    && p.len() <= 3
                    && p.starts_with('f')
                    && p[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)))
        })
}

/// Text between matching quotes, kept exactly.
fn quoted(text: &str) -> Option<&str> {
    [('"', '"'), ('\u{201c}', '\u{201d}'), ('\'', '\'')]
        .iter()
        .find_map(|(open, close)| text.strip_prefix(*open)?.strip_suffix(*close))
        .filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url_of(q: Option<Quick>) -> String {
        match q {
            Some(Quick::Steps { steps, .. }) => steps[0]["arguments"]["url"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn web_addresses_open_directly() {
        assert_eq!(url_of(parse("open github.com", &[])), "https://github.com");
        assert_eq!(
            url_of(parse("Go to https://example.org/docs?a=1.", &[])),
            "https://example.org/docs?a=1"
        );
        assert_eq!(
            url_of(parse("please visit www.bbc.co.uk", &[])),
            "https://www.bbc.co.uk"
        );
        // Not addresses: these are app names or questions.
        for r in [
            "open notepad",
            "open github.com and star the repo",
            "open file.txt1",
            "open 1.2",
            "how do I open github.com",
            "open github.com\nthen post",
        ] {
            assert!(
                !matches!(parse(r, &[]), Some(Quick::Steps { ref steps, .. }) if steps[0]["name"] == "open_url"),
                "{r}"
            );
        }
    }

    #[test]
    fn searches_are_encoded() {
        assert_eq!(
            url_of(parse("search for rust & tauri", &[])),
            "https://www.google.com/search?q=rust+%26+tauri"
        );
        assert_eq!(
            url_of(parse("search youtube for lo-fi beats", &[])),
            "https://www.youtube.com/results?search_query=lo-fi+beats"
        );
        assert_eq!(
            url_of(parse("google café", &[])),
            "https://www.google.com/search?q=caf%C3%A9"
        );
        assert_eq!(
            parse("search for cats and then open the first one", &[]),
            None
        );
        assert_eq!(parse("search for ", &[]), None);
    }

    #[test]
    fn known_folders_only() {
        let Some(Quick::Steps { steps, .. }) = parse("open my Downloads folder", &[]) else {
            panic!()
        };
        assert_eq!(
            steps[0],
            json!({"name":"open_path","arguments":{"path":"Downloads"}})
        );
        assert!(parse("open documents", &[]).is_some());
        assert_eq!(parse("open my secrets folder", &[]), None);
        assert_eq!(parse("open spotify", &[]), None); // apps are local.rs
    }

    #[test]
    fn saved_commands_by_exact_name_only() {
        let saved = vec!["Build site".to_string()];
        let Some(Quick::Steps { steps, .. }) = parse("run build site", &saved) else {
            panic!()
        };
        assert_eq!(steps[0]["arguments"]["name"], "Build site");
        assert_eq!(parse("run the tests", &saved), None);
    }

    #[test]
    fn chords_typing_and_clock() {
        assert!(parse("press ctrl+t", &[]).is_some());
        assert!(parse("Press Ctrl + Shift + Esc", &[]).is_some());
        assert!(parse("press f5", &[]).is_some());
        assert_eq!(parse("press the blue button", &[]), None);
        assert_eq!(parse("press ctrl+t+u+v+w", &[]), None);

        let Some(Quick::Steps { steps, .. }) = parse("type \"Hello, Sam 👋\"", &[]) else {
            panic!()
        };
        assert_eq!(steps[0]["arguments"]["text"], "Hello, Sam 👋");
        assert_eq!(parse("type a polite reply", &[]), None);

        assert_eq!(parse("What time is it?", &[]), Some(Quick::Time));
        assert_eq!(parse("what's the date", &[]), Some(Quick::Date));
        assert_eq!(parse("what time is it in Tokyo", &[]), None);
    }

    #[test]
    fn getting_around_needs_no_ai() {
        let step = |r: &str| match parse(r, &[]) {
            Some(Quick::Steps { steps, .. }) => steps[0].clone(),
            other => panic!("{r}: {other:?}"),
        };
        assert_eq!(
            step("Scroll down."),
            json!({"name":"scroll","arguments":{"direction":"down","amount":8}})
        );
        assert_eq!(step("scroll up a bit")["arguments"]["amount"], 3);
        assert_eq!(step("please scroll down a lot")["arguments"]["amount"], 20);
        assert_eq!(step("scroll right")["arguments"]["direction"], "right");
        assert_eq!(step("next tab")["arguments"]["keys"], "Ctrl+Tab");
        assert_eq!(step("Previous tab")["arguments"]["keys"], "Ctrl+Shift+Tab");
        assert_eq!(step("open a new tab")["arguments"]["keys"], "Ctrl+T");
        assert_eq!(step("go back")["arguments"]["keys"], "Alt+Left");
        assert_eq!(step("go forward")["arguments"]["keys"], "Alt+Right");
        assert_eq!(step("page down")["arguments"]["keys"], "PageDown");
        // Every one of these shortcuts runs without a question.
        for (_, keys, _) in MOVES {
            assert!(
                crate::actions::parse_keys(keys).unwrap().is_harmless(),
                "{keys}"
            );
        }
        // Anything more than the bare phrase is a request for the AI.
        for r in [
            "scroll down to the pricing table",
            "scroll",
            "scroll downwards",
            "scroll down and click buy",
            "go back to the draft and fix it",
            "next tab and close it",
            "how do I open a new tab",
            "back",
            "close tab",
            "reload",
        ] {
            assert_eq!(parse(r, &[]), None, "{r}");
        }
    }

    #[test]
    fn odd_input_never_panics() {
        for r in [
            "",
            " ",
            "é",
            "open é",
            "go to ő.",
            "search for 日本",
            "press ⌘",
            "type \"",
        ] {
            let _ = parse(r, &[]);
        }
    }
}
