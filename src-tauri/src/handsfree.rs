//! Hands-free: the user talks, Agent Desk does it, with no keys to hold.
//!
//! The microphone is heard continuously (never the computer's own audio,
//! so a call or a video cannot drive the desktop). Each sentence, cut at a
//! pause, becomes an ordinary request, exactly as if the user had held
//! Ctrl + Alt and said it: same actions, same confirmations (answered with
//! Enter or a click, never by voice, because the microphone can hear other
//! people), same loop guard and action log.
//!
//! This file is the pure part: what a transcribed sentence means.

/// What to do with one sentence that was heard.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// Noise, a filler word or something Whisper tends to invent.
    Ignore,
    /// "Stop": stop what is running now.
    Stop,
    /// "Stop listening": turn hands-free off.
    Off,
    /// A request.
    Ask(String),
}

/// Words compared without case, punctuation or bracketed tags such as
/// "[BLANK_AUDIO]" or "(music)".
fn plain(text: &str) -> String {
    let mut depth = 0u32;
    let unbracketed: String = text
        .chars()
        .filter(|c| {
            match c {
                '[' | '(' => depth += 1,
                ']' | ')' => {
                    depth = depth.saturating_sub(1);
                    return false;
                }
                _ => {}
            }
            depth == 0
        })
        .collect();
    unbracketed
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn classify(text: &str) -> Heard {
    let text = text.trim();
    let words = plain(text);
    if words.is_empty() {
        return Heard::Ignore;
    }
    match words.as_str() {
        "stop" | "stop it" | "stop that" | "cancel" | "cancel that" | "never mind"
        | "nevermind" => return Heard::Stop,
        "stop listening"
        | "turn off hands free"
        | "hands free off"
        | "go to sleep"
        | "that's all"
        | "that is all" => return Heard::Off,
        _ => {}
    }
    // Whisper invents these over breathing, typing or silence.
    const INVENTED: &[&str] = &[
        "you",
        "thank you",
        "thanks",
        "thank you very much",
        "thanks for watching",
        "thank you for watching",
        "bye",
        "okay",
        "ok",
        "um",
        "uh",
        "hmm",
        "mm",
        "so",
        "yeah",
        "yes",
        "no",
        "right",
    ];
    if INVENTED.contains(&words.as_str()) || words.split(' ').count() < 2 {
        return Heard::Ignore;
    }
    Heard::Ask(text.to_string())
}

/// Sentences heard while an answer was running, sent together after it.
pub fn join(waiting: &[String]) -> String {
    waiting.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_passed_on_as_said() {
        assert_eq!(
            classify(" Open my calendar for tomorrow. "),
            Heard::Ask("Open my calendar for tomorrow.".into())
        );
        assert_eq!(classify("search cats"), Heard::Ask("search cats".into()));
    }

    #[test]
    fn noise_and_invented_words_are_ignored() {
        for text in [
            "",
            "  ",
            "Thank you.",
            "Thanks for watching!",
            "you",
            "Um.",
            "Okay",
            "Hello",
            "[BLANK_AUDIO]",
            "(music playing)",
        ] {
            assert_eq!(classify(text), Heard::Ignore, "{text:?}");
        }
        // Not even "yes": answers to questions are given with the keyboard.
        assert_eq!(classify("Yes."), Heard::Ignore);
    }

    #[test]
    fn stop_and_stop_listening() {
        assert_eq!(classify("Stop!"), Heard::Stop);
        assert_eq!(classify("Never mind."), Heard::Stop);
        assert_eq!(classify("Stop listening."), Heard::Off);
        assert_eq!(classify("That's all."), Heard::Off);
        // Only on its own: inside a request it is part of the request.
        assert_eq!(
            classify("Stop the music in Spotify"),
            Heard::Ask("Stop the music in Spotify".into())
        );
    }

    #[test]
    fn waiting_sentences_go_together() {
        assert_eq!(
            join(&["Open Word.".into(), "And make a new document.".into()]),
            "Open Word. And make a new document."
        );
    }
}
