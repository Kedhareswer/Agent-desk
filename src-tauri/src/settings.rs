//! User settings, stored as JSON in the app config directory.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "shortcut" | "ctrl_alt" (hold to talk, tap to type) | "double_ctrl". The last two need the
    /// Windows keyboard hook; the shortcut below always works as well.
    pub wake_mode: String,
    /// Accelerator such as "Ctrl+Alt+Space". Empty disables it.
    pub shortcut: String,
    /// "claude" | "codex"
    pub provider: String,
    pub claude_model: String,
    /// Empty means "whatever the Codex CLI is configured to use".
    pub codex_model: String,
    /// Attach a screenshot of the active monitor to each question.
    pub include_screen: bool,
    /// Exclude the overlay from screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
    pub hide_on_blur: bool,
    pub autostart: bool,
    /// Optional explicit paths to the CLIs. Empty means "find on PATH".
    pub claude_path: String,
    pub codex_path: String,
    /// How long an idle Claude session stays in memory before it is closed.
    pub keep_warm_minutes: u32,
    /// Speech model: "tiny.en", "base.en", "small.en", "base" or "small".
    pub voice_model: String,
    /// Screen edge the overlay is docked to, and how far along it (0 to 1).
    pub dock_edge: crate::dock::Edge,
    pub dock_along: f64,
    /// How solid the overlay background is, from 0.3 (see-through) to 1.0.
    pub opacity: f64,
    /// Show a soft glow around the screen while listening.
    pub edge_glow: bool,
    /// Turns "work with me" live mode on and off.
    pub live_shortcut: String,
    /// Turns hands-free (talk, it acts) on and off.
    pub hands_free_shortcut: String,
    /// In live mode, also listen to what the computer is playing (the other
    /// people in a call), not just the microphone.
    pub live_system_audio: bool,
    /// Look for new versions in the background (installer copies only).
    pub auto_update: bool,
    /// Let the AI act on the computer (open apps and pages, type, press
    /// keys, run saved commands, schedule tasks). Never in live mode.
    pub actions_enabled: bool,
    /// Finish tasks without asking, except before what cannot be undone
    /// (`Action::asks_when_independent`). On for a new install. A settings
    /// file from before this existed keeps asking until the user turns it on.
    #[serde(default)]
    pub independent: bool,
    /// Read the answer to a spoken request aloud.
    #[serde(default)]
    pub speak_answers: bool,
    /// Show what the AI says while it works beside its pointer.
    pub caption: bool,
    /// Keep a record of every desktop step on this computer
    /// (`<config>/action-log.txt`).
    pub action_log: bool,
    /// Action types the user chose "Always allow" for, e.g. "press_keys"
    /// or "run_command:build site". These no longer ask first.
    pub always_allow: Vec<String>,
    /// Commands the user saved. The AI can run these by name, nothing else.
    pub commands: Vec<crate::actions::SavedCommand>,
    /// Steps that worked, saved so they can be run again. App, recipient
    /// and text are filled in at run time and looked up again.
    pub sequences: Vec<crate::actions::Sequence>,
    /// The browser profile chosen once per browser ("chrome" → "projects"),
    /// used from then on without asking again.
    pub browser_profiles: std::collections::BTreeMap<String, String>,
    /// Tasks from a linked phone, through an end-to-end encrypted relay.
    /// Off by default: while off there is no network traffic at all.
    pub phone_link: bool,
    /// The relay (ntfy). The user's own server works too.
    pub phone_relay: String,
    /// Where the phone page is served; the QR code opens it.
    pub phone_page: String,
    /// Use only this Claude sign-in: its config folder (CLAUDE_CONFIG_DIR).
    /// Empty means the usual one in the user's home folder.
    pub claude_config_dir: String,
    /// Use only this Codex sign-in: its home folder (CODEX_HOME).
    pub codex_home: String,
    /// The setup screen has been completed once.
    pub setup_done: bool,
    /// How fast Agent Desk's own pointer glides to where it acts: "slow"
    /// (easier to follow), "normal" or "fast". Only the glide changes;
    /// every check before a click is the same.
    pub pointer_speed: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wake_mode: if cfg!(windows) {
                "ctrl_alt"
            } else {
                "shortcut"
            }
            .into(),
            shortcut: "Ctrl+Alt+Space".into(),
            provider: "claude".into(),
            claude_model: "haiku".into(),
            codex_model: String::new(),
            include_screen: false,
            hide_from_capture: true,
            hide_on_blur: false,
            autostart: false,
            claude_path: String::new(),
            codex_path: String::new(),
            keep_warm_minutes: 5,
            voice_model: "base.en".into(),
            dock_edge: crate::dock::Edge::Top,
            dock_along: 0.5,
            opacity: 0.92,
            edge_glow: true,
            live_shortcut: "Ctrl+Alt+L".into(),
            hands_free_shortcut: "Ctrl+Alt+H".into(),
            live_system_audio: true,
            auto_update: true,
            actions_enabled: false,
            independent: true,
            speak_answers: false,
            caption: true,
            action_log: true,
            always_allow: Vec::new(),
            commands: Vec::new(),
            sequences: Vec::new(),
            browser_profiles: Default::default(),
            phone_link: false,
            phone_relay: crate::remote::DEFAULT_RELAY.into(),
            phone_page: crate::remote::DEFAULT_PAGE.into(),
            claude_config_dir: String::new(),
            codex_home: String::new(),
            setup_done: false,
            pointer_speed: "fast".into(),
        }
    }
}

impl Settings {
    /// Whether this action may run without asking first.
    pub fn always_allows(&self, key: &str) -> bool {
        self.always_allow.iter().any(|k| k == key)
    }

    pub fn load(dir: &PathBuf) -> Self {
        fs::read_to_string(dir.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &PathBuf) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(dir.join("settings.json"), json).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_files_get_the_new_fields() {
        let old: Settings = serde_json::from_str(r#"{"provider":"codex"}"#).unwrap();
        assert_eq!(old.provider, "codex");
        assert!(!old.actions_enabled && !old.include_screen);
        assert!(old.always_allow.is_empty() && old.commands.is_empty() && old.sequences.is_empty());
        assert!(old.browser_profiles.is_empty());
        assert_eq!(old.pointer_speed, "fast");
        assert!(!old.independent, "an update never takes confirmations away");
        assert!(
            Settings::default().independent,
            "a new install works on its own"
        );
        let mut s = Settings::default();
        s.always_allow.push("press_keys".into());
        assert!(s.always_allows("press_keys"));
        assert!(!s.always_allows("run_command:x"));
    }
}
