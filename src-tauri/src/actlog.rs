//! A record of what Agent Desk did on the computer, kept on this computer.
//!
//! One line per desktop step once it has finished: when, who asked (you, a
//! schedule, a phone), whether it asked first, whether it was done, refused
//! or failed, and the same short summary the notch showed. It answers
//! "what did it do while I was away?" and helps with bug reports.
//!
//! Plain text, tab-separated, in `<config>/action-log.txt`, so it opens in
//! Notepad. Nothing read from files, the clipboard or the screen is
//! written, only the step's own summary and short result, each cut to a
//! few hundred characters. The file is started afresh (the old one kept
//! as `action-log.old.txt`) once it passes [`MAX_BYTES`]. It can be turned
//! off in Settings, and is never sent anywhere.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
};

pub const FILE: &str = "action-log.txt";
pub const OLD_FILE: &str = "action-log.old.txt";
/// About 10 000 steps.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
const HEADER: &str = "# Agent Desk action log: time, from, outcome, action, what, result\n";

/// One finished step.
pub struct Entry<'a> {
    /// Local time, "2026-12-17 14:03".
    pub when: String,
    /// "you", "schedule", "phone".
    pub from: &'a str,
    /// "done", "failed" (including a step Agent Desk stopped because the
    /// AI kept repeating itself), or "denied" (the user said no).
    pub status: &'a str,
    pub asked: bool,
    pub kind: &'a str,
    pub summary: &'a str,
    pub result: &'a str,
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// A field on one line: no tabs or line breaks, and not too long.
fn field(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max {
        let cut: String = flat.chars().take(max).collect();
        format!("{cut}…")
    } else {
        flat
    }
}

/// The line written for one step.
pub fn line(e: &Entry) -> String {
    let outcome = if e.asked {
        format!("{} after asking", e.status)
    } else {
        e.status.to_string()
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\n",
        e.when,
        e.from,
        outcome,
        e.kind,
        field(e.summary, 300),
        field(e.result, 300)
    )
}

/// Add one step. Errors are ignored: a full disk must not stop the work.
pub fn append(dir: &Path, e: &Entry) {
    let file = path(dir);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&file, dir.join(OLD_FILE));
    }
    let new = !file.exists();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&file) {
        if new {
            let _ = f.write_all(HEADER.as_bytes());
        }
        let _ = f.write_all(line(e).as_bytes());
    }
}

/// "2026-12-17 14:03" from the local clock's parts.
pub fn when(y: i64, mo: u32, d: u32, h: u32, mi: u32) -> String {
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry<'a>(summary: &'a str, result: &'a str) -> Entry<'a> {
        Entry {
            when: when(2026, 12, 17, 9, 5),
            from: "you",
            status: "done",
            asked: false,
            kind: "type_text",
            summary,
            result,
        }
    }

    #[test]
    fn one_tidy_line_per_step() {
        let l = line(&entry("Type “hi\tthere\nfriend”", ""));
        assert_eq!(
            l,
            "2026-12-17 09:05\tyou\tdone\ttype_text\tType “hi there friend”\t\n"
        );
        let mut asked = entry("Run “Build site”", "Started.");
        asked.asked = true;
        asked.status = "denied";
        assert!(line(&asked).contains("\tdenied after asking\t"));
        let long = "x".repeat(1000);
        let l = line(&entry(&long, &long));
        assert!(l.chars().count() < 700, "long text is cut");
        assert_eq!(l.matches('\t').count(), 5);
    }

    #[test]
    fn written_to_a_file_that_starts_again_when_large() {
        let dir = std::env::temp_dir().join(format!("agent-desk-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        append(&dir, &entry("Open https://github.com", ""));
        append(&dir, &entry("Press Ctrl+T", ""));
        let text = std::fs::read_to_string(path(&dir)).unwrap();
        assert!(text.starts_with("# Agent Desk action log"));
        assert_eq!(text.lines().count(), 3);
        // Past the limit the file moves aside and a new one begins.
        std::fs::write(path(&dir), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        append(&dir, &entry("Scroll down", ""));
        assert!(dir.join(OLD_FILE).exists());
        assert_eq!(
            std::fs::read_to_string(path(&dir)).unwrap().lines().count(),
            2
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
