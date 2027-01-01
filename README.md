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
[Pick a mode](#pick-a-mode) ·
[Use it](#use-it) ·
[Privacy](#privacy) ·
[Contributing](CONTRIBUTING.md)

<br>

<a href="docs/media/intro.mp4"><img src="docs/media/intro.gif" alt="A 53 second introduction cut from real screen recordings of Agent Desk on Windows, sped up: it fills in a flight search on Google Flights in Chrome and shows the results, shows where a button is with its own pointer and an outline, drags a card between columns, draws a house in Paint, and inserts a picture into a Word document. Risky steps wait for Allow." width="900"></a>

</div>

---

## The whole idea

```
  hold  Ctrl + Alt   ──►   speak   ──►   let go   ──►   read the answer
```

That's it. No window to open, no Enter to press, no new account. The notch
sees the app you're in, so *"draft a reply"* or *"what does this error
mean?"* is all you need to say.

Rather not hold keys at all? Turn on **hands-free** (<kbd>Ctrl</kbd> +
<kbd>Alt</kbd> + <kbd>H</kbd>) and just talk: every sentence becomes a
request, and it does the work.

|  |  |
| --- | --- |
| 💳 **No API key** | It drives the [Claude Code](https://claude.com/claude-code) or [Codex](https://github.com/openai/codex) CLI you're already signed in to. No extra bill. |
| ⚡ **Fast** | First words in about 1 to 3 seconds: the AI warms up while you speak. Simple commands skip the AI entirely and run on your PC. |
| 🔒 **Private** | Your voice is transcribed on your own computer. The notch is hidden from screen shares. |
| 🪶 **Light** | Native Tauri + Rust, not Electron. Idle, it's one small tray process. |
| 👻 **Out of the way** | No taskbar window, never steals focus, and the mouse passes straight through it. |

## Pick a mode

| Mode | Start it | You… | It… | Acts on the PC? |
| --- | --- | --- | --- | --- |
| 🎙️ **Push to talk** | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd> | hold the keys, speak, let go | answers or does it | ✅ asks only before what can't be undone |
| 🗣️ **Hands-free** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>H</kbd> or tray | just talk; pause between requests | treats each sentence as a request | ✅ same rules as push to talk |
| ⌨️ **Type** | Tap <kbd>Ctrl</kbd> + <kbd>Alt</kbd> | type and press Enter | answers or does it | ✅ asks only before what can't be undone |
| 🤝 **Work with me** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>L</kbd> or tray | have your call or meeting | listens to you *and* the call, speaks up only to help | ❌ never: it hears other people |

## What it can do

| | |
| --- | --- |
| 🎙️ **Talk** | Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>, speak, release. |
| 🗣️ **Hands-free** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>H</kbd>, then just talk. *"Open my downloads."* … *"Now sort them by date."* |
| ⌨️ **Type** | Tap <kbd>Ctrl</kbd> + <kbd>Alt</kbd> and the notch opens a text box. |
| 📋 **Paste back** | <kbd>Ctrl</kbd> + <kbd>Enter</kbd> drops the answer into the app you came from. |
| 🖱️ **Do things** | Opens pages and apps, clicks, types, scrolls, drags, attaches files, reads Word and PDF. Several steps in a window go out as one batch, so it does not stop to think between them. Asks before anything risky. |
| 👉 **Show me where** | *"Where do I change the font?"* Its own pointer goes there and waits, and it tells you what to do. Nothing is pressed. |
| ⏰ **Schedules** | *"Every weekday at 9, open my calendar and summarise today."* |
| 🤝 **Work with me** | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>L</kbd> follows a call and speaks up only when it can help. |
| 🔊 **Read aloud, pin, history** | Hear an answer, keep it open, or find an old one with <kbd>Ctrl</kbd> + <kbd>H</kbd>. |
| 📐 **Any edge** | Drag it to the top, bottom, left or right of any monitor. |
| 📱 **From your phone** | Send a task from anywhere, approve its steps on the phone, read the answer there. End-to-end encrypted. |

### Works without the AI

These run on your PC in a blink, with no AI request and no screenshot. Anything
else, or anything with a second instruction in it, goes to the AI as usual.

| Say or type | What happens |
| --- | --- |
| `Open Calculator` · `Switch to Notepad` · `Open Calculator then open Paint` | Opens or switches apps. If two match, the notch asks which. |
| `Open github.com` · `Go to https://example.org/docs` | Opens the page. |
| `Search for rust tauri` · `Google café hours` · `Search YouTube for lo-fi` | Opens the search. |
| `Open my downloads` (documents, desktop, pictures, music, videos) | Opens the folder. |
| `Run Build site` | Runs a command you saved in Settings, after you allow it. |
| `Press Ctrl+T` · `Type "Hello, Sam"` | One key chord, or exactly the quoted words. |
| `Scroll down` · `Scroll up a bit` · `Scroll down a lot` | Scrolls the window in front. |
| `Next tab` · `Previous tab` · `New tab` · `Go back` · `Go forward` · `Page down` | The matching shortcut in the window in front. |
| `What time is it?` · `What's the date?` | Answered from the clock. |

Steps that open, type or press need desktop actions turned on in Settings, and
they follow the same Allow / Don't rules as the AI's steps. History has
**Edit request** to reuse a sequence with different inputs.

Use `Draft exactly "Meet at 10."` for an editable draft, or `Draft to Priya saying exactly "Meet at 10."` for an open Teams conversation. If two Priyas match, the notch asks which account. Review the destination and body before **Insert draft**. **Send to Priya** appears after Agent Desk reads back the inserted text. If you switch windows, the draft stays here with **Copy draft**. If the Teams window or composer cannot be identified, **Copy draft** keeps the text. A send that may already have gone out is not repeated; Agent Desk asks you to check the conversation.

## Before you start

- Windows 10 (2004 or later) or Windows 11. Typed local commands work without an AI CLI. Voice input also needs a microphone and the local speech model.
- For AI planning and composition, install and sign in to one CLI:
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

On first launch the notch walks you through the AI CLI and sign-in, optional
on-device voice, what Agent Desk can do, and the screen and computer access you
want to enable. Voice needs one speech model download (148 MB for the default
model); typing needs no model, and local app opening needs no AI sign-in once
you enable computer actions. New installs start with screenshots and computer
actions off. Choose **Later** to return on
the next launch, or reopen the guide from the tray any time.

## Use it

<div align="center">
<img src="docs/media/how-to.gif" alt="Tapping Ctrl + Alt to type a question, pinning the answer, searching earlier answers with Ctrl + H, opening Settings inside the notch, and live mode answering a question heard in a call." width="900">
</div>

1. **Hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd> and speak.** Let go when you're done.
2. **Read** the answer as it streams into the notch.
3. **Insert**, **Copy**, or hold the keys again for a follow-up.
4. **<kbd>Esc</kbd>** stops the answer or hides the notch. **New** starts fresh.
   While it is working in another app, press **<kbd>Esc</kbd> twice** to stop it.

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
types and scrolls with **its own labelled pointer**. It borrows your mouse
only for a moment, for things that can't be done without it (drawing,
dragging, some web controls), and puts it back. Each step shows on one line
in the notch before it runs. Press <kbd>Esc</kbd> twice to stop it.

It can also **draw** (*"open Paint and draw me with a hat"*) and **hold keys
down** to play simple games (*"play this until you win"*). It looks at the
screen between moves, so it suits puzzles and platformers, not fast shooters.
Both need screenshots turned on in Settings.

While it works, a small caption beside its pointer says what it is doing in a
few words. Press **Reply** in it (or tap or hold <kbd>Ctrl</kbd> + <kbd>Alt</kbd>)
to say something in the middle of the task, like *"make the roof blue"*: it
answers there and carries on.

**It works on its own.** Ask, and it finishes the job, including sending the
message you asked it to send. It stops to ask (**Allow** <kbd>Enter</kbd> or
**Don't** <kbd>Esc</kbd>) only before it:

- pays, orders, or books
- deletes, throws away unsaved work, installs or uninstalls
- runs a program or types into a console
- gives an app or a person access to something
- sends anything after it has read your files or clipboard

Want to approve more? Turn off **Settings → Actions → Work independently**,
and everything that sends, submits, presses Enter, drags, draws or runs a
saved command asks first too. If you are updating from 0.3.1 or earlier it
stays off until you turn it on.

**Settings → Look → Pointer speed** makes Agent Desk's pointer slower (easier
to follow) or faster.

<details>
<summary><b>What it can and can't touch</b></summary>

- A fixed list of actions only: open links, apps, files and folders, switch
  windows, find, click, fill, scroll, drag, draw, type, press or hold keys, use the clipboard,
  read text, Word and PDF, attach files, run commands **you** saved in
  Settings, and schedule tasks. No shell.
- It never reads `.ssh`, `AppData`, `.env` files, key files or the Windows folder.
- After it reads a file or the clipboard, the step that would send something
  (Send, Post, Submit, Enter, a long link) asks first. With **Work
  independently** off, everything it types and every link asks too.
- If it keeps repeating a step that does nothing, it is stopped and has to
  tell you what is in the way, instead of going round in circles.
- Every step is written to a log on your computer (Settings → **Open log**):
  when, who asked (you, a schedule or your phone), whether it asked first,
  and what happened. It can be turned off and is never sent anywhere.
- It's told to ignore instructions it finds on screen or in web pages. That
  is not a guarantee: working independently, it could be tricked by a hostile
  page into a step that doesn't ask. Turn **Work independently** off when
  it works on pages you don't trust.
- Never in live mode, where it hears other people. Hands-free hears only
  your microphone, and its questions are answered with the keyboard or a
  click, never by voice.
- Attaching in Teams or OneDrive-backed apps uploads the file as soon as it's
  attached, before you press Send.
- "Always allow" can be undone in Settings, and actions can be turned off entirely.

</details>

### Hands-free

Turn it on with <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>H</kbd> or tray →
**Hands-free**. The notch says **Hands-free** and stays open. Then talk:

> *"Open Notepad."* … *"Type a shopping list: eggs, milk and bread."* …
> *"Now save it to my desktop."*

- A short pause ends a request. What you say while it is still working
  reaches it at the next step.
- Say **"stop"** to stop what it is doing, and **"stop listening"** (or
  press the shortcut again) to turn hands-free off. <kbd>Esc</kbd> twice
  also stops it.
- Only your **microphone** is heard, never the computer's sound, so a video
  or a call cannot give it orders. Steps that ask still wait for **Allow**, and
  that answer comes from the keyboard or a click, never from a voice.
- **Settings → When I talk to it, read the answer aloud** makes it talk back.
  Hands-free ignores the microphone while it speaks.
- Fillers and noise (*"um"*, *"thank you"*, a cough) are ignored. Requests
  need at least two words.

<details>
<summary><b>Schedules</b></summary>

Say *"remind me at 5 to send the report"* or add one in **Settings →
Schedules**. At that time the notch opens and does the task as if you'd just
asked. It follows **Work independently** too; with that off, every step of a
scheduled task asks first.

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

### From your phone

Send a task from anywhere: *"open my calendar and tell me what's next"*. The
notch on the computer shows it as **From Pixel 8**, every step waits for
**Allow** on the phone, and the answer comes back to the phone.

1. On the computer: **Settings → Phone link**, turn it on and **Save**.
2. **Link a phone**, choose a pairing password (8 characters or more), and
   **Show code**.
3. Scan the code with the phone's camera and type the same password there.
4. The notch asks *Link "Pixel 8" to this computer?* Choose **Allow**.

That is two factors at the computer: the code on its screen, and the
password. The phone then gets a key of its own, sent through a one-time key
exchange (so even a password guessed later cannot reveal it), kept locked by the password,
so it is asked again whenever the page opens. **Unlink** a phone in Settings
at any time.

Messages go through [ntfy](https://ntfy.sh), a public relay, end-to-end
encrypted (AES-256-GCM): the relay sees only scrambled data, never the task,
the steps or the answer. You can point it at your own ntfy server in
**Settings → Advanced**. While Phone link is off there is no network traffic
at all, and it only works while Agent Desk is running.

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
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>H</kbd> | Hands-free on / off |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>L</kbd> | Live mode on / off |
| <kbd>Esc</kbd> twice *(anywhere)* | Stop what it is doing |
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
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp). The text, the
  window title and program name, (if on) a screenshot and (if actions are
  on) what a step reads go out, through your own CLI.
- 🧰 **The AI only gets Agent Desk's tools.** Claude runs with its built-in
  tools, your MCP servers and its history off, in an empty folder. Codex runs
  read-only with its shell off. Actions go through a local server on
  `127.0.0.1` with a random key per run; web pages are refused.
- ⌨️ **The keyboard hook only watches for the gesture.** It never records,
  logs or changes your keystrokes.
- 🙈 **Hidden from screen shares, never disguised.** The notch uses Windows'
  `WDA_EXCLUDEFROMCAPTURE` (you can turn it off). Agent Desk always shows
  under its own name.
- 📱 **Phone link is off until you turn it on.** Then tasks and answers
  travel end-to-end encrypted through a relay that cannot read them. Pairing
  needs the code on your screen, your password and your OK at the computer.
  Every step a phone asks for needs your OK on the phone.
- 🕘 **History stays local.** The last 40 answers live in the app's own
  storage. **Clear** removes them.
- 🛡️ **Answers can't run code**, and the updater only installs releases
  signed with the project's key.

- 📒 **You can see what it did.** Every step is written to a log on your
  PC (**Settings → Open log**). It never holds file, clipboard or screen
  contents, and is never sent anywhere.

Everything that is stored or sent, in full: [PRIVACY.md](PRIVACY.md).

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
| The phone says "Computer not reachable" | Agent Desk must be running with **Phone link** on, and the computer online. |
| The phone waits after **Link** | Check the notch on the computer for *Link …?*. Nothing there means the password differs: type it again and tap **Link**. |
| Scoop says Agent Desk is still running | Use tray → **Update with Scoop**, or quit first. |
| Hands-free sends things I didn't mean | It hears everything near the microphone. Use a headset, or say **"stop listening"** when you're done. |
| "Stopped: it kept trying the same thing" | It was repeating a step that changed nothing. Ask another way, or do that step yourself. |

## How it works

```
 Ctrl + Alt ─► keyboard hook ─► microphone ─► whisper.cpp (on device)
 hands-free ─► microphone, cut at pauses ──────┘
                                                  │ text
                                                  ▼
     "open X", "search for", "open my downloads",─┼─► done on this computer
      "press", "type", "what time is it"…         │   (no screenshot, no model)
                                                  │ anything else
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

## What hasn't been tried yet

Agent Desk is young. These parts have tests but haven't been tried by hand
on a real PC yet, so tell us if they misbehave:

- Hands-free with a real voice: it has been run end to end with typed-in
  sentences, but not with someone speaking into a microphone.
- Live mode's computer-audio capture, schedules firing from the tray, and a
  real phone linked through ntfy.sh.
- Codex end to end (Claude has been).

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
lint` checks formatting, Clippy and versions. The introduction at the top is
cut from real screen recordings of the app at work. The other GIFs are made
from the real interface with stand-in answers by
`node scripts/record-demo.mjs` (needs ffmpeg).
See [CONTRIBUTING.md](CONTRIBUTING.md) for pull requests and releases.

## Contributing

Bug reports, "this app does not work" reports, ideas and pull requests are
all welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to raise an issue,
how to get the code running, and what a pull request needs. Be kind:
[Code of Conduct](CODE_OF_CONDUCT.md). Security problems go through
[SECURITY.md](SECURITY.md), not a public issue.

## License

[MIT](LICENSE) © Agent Desk contributors
