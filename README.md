<div align="center">

# Agent Desk

### Hold two keys. Say it. Let go.

A voice-first AI assistant for Windows that lives in a small black notch
at the edge of your screen, and answers with the Claude or ChatGPT plan
you already pay for.

[![CI](https://github.com/Kedhareswer/Agent-desk/actions/workflows/ci.yml/badge.svg)](https://github.com/Kedhareswer/Agent-desk/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/Kedhareswer/Agent-desk?label=release)](https://github.com/Kedhareswer/Agent-desk/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4)](#before-you-start)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)

**[⬇ Download](https://github.com/Kedhareswer/Agent-desk/releases/latest)** ·
[Install](#install) ·
[Use it](#use-it) ·
[Privacy](#privacy) ·
[Contributing](CONTRIBUTING.md)

<br>

<img src="docs/media/demo.gif" alt="Holding Ctrl + Alt and asking Agent Desk to draft a reply to the email on screen. The screen edge glows while it listens, the notch shows Listening, then Transcribing, then grows into the drafted reply with Insert, Copy, New, Read aloud and Pin." width="900">

</div>

---

## The whole idea

```
  hold  Ctrl + Alt   ──►   speak   ──►   let go   ──►   read the answer
```

That's it. No window to open, no Enter to press, no new account. The notch
sees the app you're in, so *"draft a reply"* or *"what does this error
mean?"* is all you need to say.

|  |  |
| --- | --- |
| 💳 **No API key** | It drives the [Claude Code](https://claude.com/claude-code) or [Codex](https://github.com/openai/codex) CLI you're already signed in to. No extra bill. |
| ⚡ **Fast** | First words in about 1 to 3 seconds. It starts warming up the moment you press the keys. |
| 🔒 **Private** | Your voice is transcribed on your own computer. The notch is hidden from screen shares. |
| 🪶 **Light** | Native Tauri + Rust, not Electron. Idle, it's one small tray process. |
| 👻 **Out of the way** | No taskbar window, never steals focus, and the mouse passes straight through it. |

## What it can do

| | |
| --- | --- |
| 🎙️ **Talk** | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>, speak, release. |
| ⌨️ **Type** | Tap <kbd>Ctrl</kbd> + <kbd>Alt</kbd> and the notch opens a text box. |
| 📋 **Paste back** | <kbd>Ctrl</kbd> + <kbd>Enter</kbd> drops the answer into the app you came from. |
| 🖱️ **Do things** | Opens pages and apps, clicks, types, scrolls, attaches files, reads Word and PDF. Asks before anything risky. |
| ⏰ **Schedules** | *"Every weekday at 9, open my calendar and summarise today."* |
| 🤝 **Work with me** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>L</kbd> follows a call and speaks up only when it can help. |
| 🔊 **Read aloud, pin, history** | Hear an answer, keep it open, or find an old one with <kbd>Ctrl</kbd> + <kbd>H</kbd>. |
| 📐 **Any edge** | Drag it to the top, bottom, left or right of any monitor. |

## Before you start

- Windows 10 (2004 or later) or Windows 11, and a microphone.
- One AI CLI, installed and signed in:
  - **Claude Code** with a Claude plan: install it, then run `claude` once.
  - **Codex** with a ChatGPT plan: `npm install -g @openai/codex`, then run `codex` once.

## Install

| How | Get it | Updates |
| --- | --- | --- |
| **Installer** ⭐ | [`Agent-Desk_<version>_x64-setup.exe`](https://github.com/Kedhareswer/Agent-desk/releases/latest) | Tray → **Restart to update** |
| **Scoop** | `scoop bucket add agent-desk https://github.com/Kedhareswer/Agent-desk`<br>`scoop install agent-desk` | Tray → **Update with Scoop** |
| **Portable** | [`Agent-Desk_<version>_x64-portable.zip`](https://github.com/Kedhareswer/Agent-desk/releases/latest), unzip, run `agent-desk.exe` | Download again |
| winget, Chocolatey | *Coming soon* | |

The installer is per user (no admin needed). Each release lists SHA-256
checksums in `SHA256SUMS.txt`. The app isn't code signed yet, so SmartScreen
asks once: **More info → Run anyway**.

On first launch the notch opens a short setup screen. It checks your CLI and
sign-in, lets you pick a model and downloads the speech model (148 MB, once).
Open it again any time from the tray: **Setup and guide**.

## Use it

<div align="center">
<img src="docs/media/how-to.gif" alt="Tapping Ctrl + Alt to type a question, pinning the answer, searching earlier answers with Ctrl + H, opening Settings inside the notch, and live mode answering a question heard in a call." width="900">
</div>

1. **Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd> and speak.** Let go when you're done.
2. **Read** the answer as it streams into the notch.
3. **Insert**, **Copy**, or hold the keys again for a follow-up.
4. **<kbd>Esc</kbd>** stops the answer or hides the notch. **New** starts fresh.

After you've read it, the notch tucks itself away. Hover over it to keep it open.

### Let it do the clicking

<div align="center">
<img src="docs/media/act.gif" alt="Asking Agent Desk to check whether you are the top contributor on your GitHub repositories. The screen edge glows in its working colour, one line in the notch shows each step as it happens (open github.com, click Repositories, scroll down, read the contributors), Agent Desk's own labelled pointer moves to each spot, and the answer appears." width="900">
</div>

Ask for something to be *done*, the way you'd ask a person:

> *"Open my Gmail in Chrome."* · *"Switch to the Word document."* ·
> *"Read the update in Documents\Reports and tell me what's blocked."* ·
> *"Write a summary in my Teams chat with Sam and attach the report."*

It reads the buttons and links of the app in front by name, then clicks,
types and scrolls with **its own labelled pointer**. Your mouse is never
moved. Each step shows on one line in the notch before it runs.

**It asks first** before anything that sends, posts, deletes, buys, pays,
submits, presses Enter, opens a program or runs a saved command:
**Allow** (<kbd>Enter</kbd>), **Always allow**, or **Don't** (<kbd>Esc</kbd>).

<details>
<summary><b>What it can and can't touch</b></summary>

- A fixed list of actions only: open links, apps, files and folders, switch
  windows, find, click, fill, scroll, type, press keys, use the clipboard,
  read text, Word and PDF, attach files, run commands **you** saved in
  Settings, and schedule tasks. No shell.
- It never reads `.ssh`, `AppData`, `.env` files, key files or the Windows folder.
- After it reads a file or the clipboard, every link it wants to open asks
  first, so your data can't leave in a URL.
- It's told to ignore instructions it finds on screen or in web pages. The
  confirmations are there in case it doesn't.
- Never in live mode, where it hears other people.
- Attaching in Teams or OneDrive-backed apps uploads the file as soon as it's
  attached, before you press Send.
- "Always allow" can be undone in Settings, and actions can be turned off entirely.

</details>

<details>
<summary><b>Schedules</b></summary>

Say *"remind me at 5 to send the report"* or add one in **Settings →
Schedules**. At that time the notch opens and does the task as if you'd just
asked. Every step of a scheduled task asks first.

Schedules repeat on chosen days or run once, and can be paused, edited, run
now or deleted. They run inside the tray app, so turn on **Start with
Windows**. If the PC was asleep, a repeating task still runs if it wakes
within 30 minutes; a one-time reminder always runs, late.

</details>

<details>
<summary><b>Work with me (live mode)</b></summary>

Live mode listens to your microphone ("Me") and your computer's audio
("Them", the other people in a call), glances at your screen at most every
15 seconds, and stays silent unless it has something useful to add. It uses
more of your plan's allowance than asking by hand.

> **Recording other people may need their consent.** Depending on where you
> and they are, the law may require you to tell them. Live mode never starts
> by itself.

</details>

<details>
<summary><b>Settings</b></summary>

Tray → Settings, or <kbd>Ctrl</kbd> + <kbd>,</kbd>. Choose Claude or Codex and
the model (Claude Haiku is the default, it's the fastest), the speech model
(75, 148 or 488 MB; bigger is more accurate), your own shortcut, screen edge,
transparency, whether a screenshot is sent, start with Windows, and
automatic updates. Settings open inside the notch, like everything else.

</details>

### Shortcuts

| Keys | Does |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> *(hold / tap)* | Talk / type or hide |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | Same as above, always works |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>L</kbd> | Live mode on / off |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Enter</kbd> or <kbd>Ctrl</kbd> + <kbd>Enter</kbd> | Paste the answer where you were |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>C</kbd> | Copy the answer |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> | New conversation |
| <kbd>Ctrl</kbd> + <kbd>H</kbd> | Earlier answers |
| <kbd>Ctrl</kbd> + <kbd>R</kbd> / <kbd>Ctrl</kbd> + <kbd>P</kbd> | Read aloud / pin open |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> | Settings |
| <kbd>Ctrl</kbd> *(hold over the answer)* | Scroll or select a long answer |
| <kbd>Esc</kbd> | Stop, then hide |

## Privacy

- 🎙️ **Your voice never leaves your PC.** Speech is transcribed locally with
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp). Only the text, the
  window title and (if on) a screenshot go out, through your own CLI.
- 🧰 **The AI only gets Agent Desk's tools.** Claude runs with its built-in
  tools, your MCP servers and its history off, in an empty folder. Codex runs
  read-only with its shell off. Actions go through a local server on
  `127.0.0.1` with a random key per run; web pages are refused.
- ⌨️ **The keyboard hook only watches for the gesture.** It never records,
  logs or changes your keystrokes.
- 🙈 **Hidden from screen shares, never disguised.** The notch uses Windows'
  `WDA_EXCLUDEFROMCAPTURE` (you can turn it off). Agent Desk always shows
  under its own name.
- 🕘 **History stays local.** The last 40 answers live in the app's own
  storage. **Clear** removes them.
- 🛡️ **Answers can't run code**, and the updater only installs releases
  signed with the project's key.

Found a security problem? Please report it privately: [SECURITY.md](SECURITY.md).

## When something's off

| Problem | Try this |
| --- | --- |
| "The `claude` command was not found" | Install Claude Code and run `claude` once, or set its path in Settings. |
| Holding <kbd>Ctrl</kbd> + <kbd>Alt</kbd> does nothing | Check the tray icon. Apps running as administrator don't pass keys on; use <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> there, or set your own shortcut. |
| "I didn't hear anything" | Windows Settings → Privacy → Microphone, and hold the keys while you speak. |
| A click went through the notch | On purpose: only its buttons take clicks. Tap <kbd>Ctrl</kbd> + <kbd>Alt</kbd> to type into it. |
| "There is no app called …" | Use the name shown in the Start menu, or ask for the website. |
| A schedule didn't run | Agent Desk must be running. Check **Start with Windows** and that it isn't paused. |
| Scoop says Agent Desk is still running | Use tray → **Update with Scoop**, or quit first. |

## How it works

```
 Ctrl + Alt ─► keyboard hook ─► microphone ─► whisper.cpp (on device)
                                                  │ text
 screenshot + window title ──────────────────────►│
                                                  ▼
                        claude -p  /  codex exec  (your subscription)
                                                  │ streamed answer
                                                  ▼
                                    the notch  (Tauri web view)
```

Rust does the system work in [`src-tauri/src/`](src-tauri/src); the notch is
plain HTML, CSS and JS in [`ui/`](ui), no framework. [CLAUDE.md](CLAUDE.md)
maps every module and the design rules.

## Build it yourself

You need Rust (stable), Node 22, CMake and LLVM/Clang (whisper.cpp is built
from source).

```bash
npm ci
```

```bash
npx playwright install chromium
```

```bash
npm run dev
```

```bash
npm test
```

`npm test` runs the Rust unit tests and the Playwright UI test; `npm run
lint` checks formatting, Clippy and versions. The GIFs above are recorded
from the real interface with `node scripts/record-demo.mjs` (needs ffmpeg).
See [CONTRIBUTING.md](CONTRIBUTING.md) for pull requests and releases.

## License

[MIT](LICENSE) © Agent Desk contributors
