# Changelog

All notable changes to Agent Desk are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
uses [Semantic Versioning](https://semver.org/).

Write user-facing changes under **Unreleased** as you make them.
`npm run release:version -- <version>` moves them under the new version and
the release workflow uses that section as the GitHub Release notes.

## [Unreleased]

### Added

- **A privacy policy** ([PRIVACY.md](PRIVACY.md)): everything Agent Desk keeps
  on your computer and everything it sends, and to whom.

### Fixed

- With Codex, the screenshot sent with a request no longer stays on disk. It is
  deleted when the request ends, and one left by an earlier version is deleted
  at the next start.

## [0.4.0] - 2026-12-31

### Added

- **Work independently.** Ask for something and Agent Desk finishes it
  without stopping for every step. It still asks before it pays, deletes,
  throws away unsaved work, installs, runs a program, types into a console,
  gives access to something, or sends anything after reading your files.
  On for new installs. If you are updating, turn it on in Settings → Actions.
- **It can draw.** Ask for a picture in Paint or on a whiteboard: it draws
  circles, curves, lines and shapes in one go and fills them with colour.
  Drawing and games need screenshots turned on in Settings.
- **It can hold keys down**, several at once, so it can play simple games.
- **It can talk back.** Settings → "When I talk to it, read the answer aloud".
  Hands-free ignores the microphone while it speaks.
- **It talks to you beside its pointer.** A small caption says what it is
  doing in a few words, follows the pointer and lets the mouse through. Press
  **Reply** in it, tap Ctrl + Alt or just talk to say something in the middle
  of a task: it answers and carries on. Turn it off in Settings → Behaviour.

### Changed

- Answers are shorter: a sentence or two unless you ask for more.
- What you say during a task (hold to talk, hands-free) now reaches it at the
  next step instead of waiting for the task to end.
- **Faster.** A fresh conversation no longer loads your Claude Code plugins
  and hooks, which could take ten seconds. Up to 40 steps go to the computer
  at once instead of 8, screens are read as soon as they settle, and opening
  an app or page hands back what it shows. The pointer is quicker unless you
  chose a speed yourself.
- Pressing a key several times is one step.

### Fixed

- Clicking a listed button whose icon has no name (Paint's shapes, for
  example) was refused as "no longer where it was".
- Opening an app whose window has another name (Windows Terminal) was
  reported as failed.
- Two steps sent at once no longer fail with "Another desktop action is in
  progress".
- Updated two libraries (`zbus`, `zvariant`) with known security problems. The
  Windows app does not use them.

## [0.3.1] - 2026-12-20

### Changed

- Updated the Windows system library Agent Desk is built on (`windows`
  0.101) and the QR code library used for phone pairing (`qrcode` 0.15),
  plus the build and test tools. Nothing changes in how the app works.

## [0.3.0] - 2026-12-20

### Added

- **It notices when it is going round in circles.** If the AI tries the same
  step again and nothing changes, or flips between the same few steps, that
  step is refused and it is told to try something else. If it carries on,
  the request is stopped and it has to tell you what is in the way, instead
  of clicking the same dead button for minutes. Scrolling a long page or
  copying between two windows is not mistaken for a loop.
- **Hands-free.** Press Ctrl + Alt + H (or tray → Hands-free) and just
  talk: each sentence becomes a request and Agent Desk does it, with no keys
  to hold. Say "stop" to stop it and "stop listening" to end. It hears only
  your microphone, never the computer's sound, and risky steps still wait
  for your Allow from the keyboard or a click.
- **An action log.** Every step Agent Desk takes on your computer is written
  to a log on this computer: when, who asked (you, a schedule or your
  phone), whether it asked you first, and what happened. Open it from
  Settings → Actions → **Open log**. It can be turned off there, and it is
  never sent anywhere.

### Fixed

- Saying "open Command Prompt" (or PowerShell, Terminal and other consoles)
  opened it on the spot without asking. It now asks first, like every other
  way of opening one. Opening and switching apps on the device is now in the
  action log too.

## [0.2.0] - 2026-12-17

### Added

- **Esc twice stops it, from anywhere.** While Agent Desk is working in
  another app the notch does not have the keyboard, so two quick presses of
  Esc now stop it. The presses still reach the app in front.
- **"Show me where" outlines the control** as well as pointing at it.
- An introduction video at the top of the README, cut from real recordings.

### Security

A full review of the app, the phone link and the release pipeline. Fixed:

- **Pairing a phone is now safe even if the pairing password leaks later.**
  The phone's key is sent inside a one-time key exchange (ECDH P-256), so
  someone who saved the pairing messages from the relay and later guessed
  the password still cannot get it. Phones must be paired again with the
  new phone page.
- **After it reads your files or clipboard, typing and filling ask first**,
  so the data cannot be sent off through a form any more than through a
  link.
- **Filling a box with a new line asks** (a one-line web box, a dialog or
  a console takes it as Enter), and so does opening a console or system
  tool (Terminal, Command Prompt, PowerShell, Registry Editor, WSL…).
- **A click asks when the button around the spot sends, deletes or buys**,
  not only when the spot itself is named that way; more such words (Sell,
  Withdraw, Book, Reserve, Reset, Repost…) ask too.
- Links with a user name before the site (`https://bank.com@evil.example`)
  are refused.
- More secret files are off limits: `.cargo`, `.kaggle`, `.ngrok2`, `.m2`,
  `.gradle`, `.terraform.d`, `.claude.json`, and settings files whose name
  says credential, secret, token or password.
- Old Office files (`.doc`, `.xls`, `.ppt`) and `.rtf` ask before opening:
  they can carry macros.
- The speech model is downloaded from a fixed version and checked against
  its SHA-256 before use.
- Copying and filling can no longer be "Always allowed".
- A held or doubled Enter no longer approves a step the moment it appears.
- Answers from conversations that read your files or clipboard are not kept
  in the history.
- The notch page has only the permissions it uses.
- The crash log records only where a crash happened, never text.
- The sign-in line on the setup screen quotes the account folder safely.
- Smaller things: strangers on the relay cannot spoil phone messages, the
  local tool server gives up on requests that trickle in, scheduled tasks
  are marked before their first step can arrive, and every GitHub Action
  in the build is pinned to an exact commit.

### Fixed

- **Typing into search boxes on web pages.** Agent Desk used to "press" a
  text box without really clicking it; on some pages (Google Flights) the
  box never opened and the typed text went nowhere. Text boxes now get a
  real, brief click.

- **Faster at doing things.** Once Agent Desk has read a window it can send several clicks, typing, shortcuts and scrolls as one batch, instead of stopping to think after each. A task of five steps in one window used to wait on the AI five times and now waits once or twice. Nothing is checked less: every step still shows in the notch, risky ones still ask, and a click is refused if its button is no longer where it was.
- **Show me where.** Ask "where is…" or "show me how to…" and Agent Desk's pointer goes to the spot and waits there for 20 seconds while it tells you what to do. Nothing is pressed.
- **Drag.** It can move a file or card, a slider or a divider. A drag always asks first, and borrows your mouse for about a third of a second.
- **Pointer speed** in Settings → Look: Slow (easier to follow), Normal or Fast.
- More requests run on your computer without the AI: "scroll down" (also "a bit", "a lot"), "next tab", "previous tab", "new tab", "go back", "go forward", "page down" and "page up".
- A guide for contributors, a code of conduct, and an issue form for apps Agent Desk does not work well with.

- First launch now guides users through AI sign-in, optional local speech, task capabilities, and privacy choices in three short steps. Screenshots and computer actions start off for new installs; users can finish for local-only use without installing an AI CLI. **Later** now leaves setup available at the next launch.
- "Open Calculator", "launch Paint" and "switch to Notepad" run on this computer without Claude or Codex and without a screenshot. If two apps or windows match, the notch asks which one. Agent Desk says it opened only after that window is actually there.
- An exact Teams draft keeps the words you dictated, including line breaks and emoji, and asks which account when two people match. Switching windows leaves the draft in the notch. A send is recorded before the button is pressed, and it is not sent again if that press is interrupted.
- A plan of ordinary steps (open, switch, look, wait) runs one step at a time, and Stop drops whatever is still queued. Opening an app counts only after its window is there. **Save steps** keeps a finished plan. Run it again from Settings with a different app, person, or text; those are looked up again each time.
- **Phone link.** Send a task to your computer from your phone, from anywhere: approve each step on the phone and read the answer there. Pair by scanning a code in **Settings → Phone link** and typing a password you choose, then allow the phone at the computer. Messages are end-to-end encrypted (AES-256-GCM) through the ntfy relay, which only sees scrambled data; you can use your own ntfy server. Off by default, and while off there is no network traffic.
- More requests run on your computer without the AI and without a screenshot: web addresses ("open github.com"), searches ("search for …", "search YouTube for …"), your folders ("open my downloads"), saved commands by name ("run Build site"), one key chord ("press Ctrl+T"), exact quoted typing, and the time or date. Their steps follow the same Allow / Don't rules as the AI's.

### Fixed

- The AI process starts warming up again as soon as the notch appears, and the screenshot is taken while you speak, so answers start as fast as in 0.1.7.
- An app name with an accented letter, such as "open café", no longer crashes the request.
- Stopping a request handled on the computer and starting another at once no longer leaves the new one marked as idle.

### Changed

- Two small libraries are used for the phone link: `ring` (already part of the app through the updater) for its encryption, and `qrcode` to draw the pairing code.

## [0.1.7] - 2026-11-19

### Fixed

- Ctrl + Alt sometimes did nothing while Ctrl + Alt + Space worked. Key
  presses and releases were handled on separate threads, so on a busy
  computer a release could be handled before its press and leave a
  recording running that nothing ended. They are now handled strictly in
  order. Windows can also silently drop a slow keyboard hook (for example
  while speech is being transcribed on every core); the hook now runs at
  high priority, is put back every 15 seconds, and speech leaves a core
  free. A key release the hook never saw no longer leaves the gesture
  stuck, and the right Alt key works too (AltGr still does not wake it).
- A slightly slow tap with nothing said now opens the notch for typing
  instead of saying "I didn't hear anything".
- `scoop update agent-desk` refused to run while Agent Desk was open. The
  tray now has **Update with Scoop**, which closes Agent Desk, lets Scoop
  update it and opens the new version.

### Changed

- New README recordings of the current version, including Agent Desk
  working on the computer (`docs/media/act.gif`), at full size and 15
  frames a second.

## [0.1.6] - 2026-11-19

### Added

- The notch no longer gets in the way of the mouse. Clicks, scrolling and
  dragging go straight through it to the app underneath, as if it were not
  there; only its buttons take the mouse (and the whole notch while you
  type or have Settings or the history open). Hold Ctrl over a long answer
  to scroll or select it.
- Read aloud: the speaker button (or Ctrl + R) reads the answer with
  Windows' own voices, on your computer.
- Pin: the pin button (or Ctrl + P) keeps an answer open until you unpin it
  or ask something new.
- "Try again" on an error asks the same question again.
- The history can be searched, and each earlier answer has "Ask again" and
  "Copy".

### Fixed

- One side of the notch was cut off whenever the question in its top line
  was long. The shape could grow wider than its window; it now always fits
  and long questions end in "...".
- Scrolling could land on the notch instead of the page when the answer
  covered the middle of the window. It now aims past the notch.

## [0.1.5] - 2026-11-19

### Added

- Earlier answers. The clock button in the notch (or Ctrl + H) lists the
  answers you got before, newest first, so a question replaced by a new one
  or an answer that tucked away can be read again. They are kept on this
  computer only; "Clear" removes them.

### Changed

- Steps on your computer now share one line that changes in place ("Open
  github.com in Chrome", then "Scroll down", ...) instead of a growing list
  of finished steps. The line goes once the answer is done, unless a step
  failed or you said no.
- A finished answer stays on screen for at least 10 seconds, longer for
  long answers (up to 40 s), before the notch tucks away. Moving the mouse
  over it still keeps it open.
- Agent Desk's pointer now glides visibly to where it works and stays on
  screen while Agent Desk is busy, instead of disappearing after each click.

### Fixed

- Scrolling did nothing unless Agent Desk had clicked first: it scrolled
  wherever your own mouse happened to be. It now scrolls the window in
  front (its pointer shows where) and tells the AI what came into view.
- The notch could stay on "Working on it", with the edge glowing, after a
  step that ran outside an answer. Such a step now ends the working state
  itself, and an answer that shows no sign of life for 3 minutes is stopped
  with a message, so the notch is never left working forever.

## [0.1.4] - 2026-11-19

### Added

- Crash recovery. If Agent Desk closes unexpectedly, Windows starts it again,
  and the notch offers to continue the request it was working on
  ("Continue" or "Not now"). It asks instead of redoing it by itself, and the
  AI is told to check the screen first so nothing is done twice. If only the
  AI process stops part-way, the request is sent again once, automatically.
- Agent Desk no longer moves your mouse around. When it acts, its own
  pointer, labelled "Agent Desk", glides to the spot, and buttons, links,
  check boxes and text boxes are used directly through Windows'
  accessibility interface. Where a real click is unavoidable, your cursor
  is borrowed for a split second and put back where you left it.
- The screen edge glows in Agent Desk's working colour while it acts on
  your computer, so you can tell it is busy even when the notch is small.
- `crash.log` in the settings folder records what failed and where (never
  what you said), so crashes can be diagnosed.

### Fixed

- Agent Desk closed itself right after "Transcribing" on many computers,
  including Intel 12th to 14th generation laptops. The speech engine had been
  built for processors with AVX-512; it is now built for AVX2, which all
  processors from about 2013 on have. On older processors talking shows a
  message instead of crashing, and typing still works.

## [0.1.3] - 2026-11-19

### Security

- Your data cannot leave unasked: once a file, folder or the clipboard has
  been read in a conversation, every link asks before it opens, and so does
  any link with a long query or fragment. Attaching a file always asks
  (Teams uploads it straight away), and clicking Upload asks.
- Codex can no longer run commands: its shell is switched off for every run,
  so it cannot read files around Agent Desk's checks.
- Opening files: only documents, pictures and media open without asking;
  programs, scripts, shortcuts, macro documents, disk images and the like
  ask. Names ending in a dot or space are refused, network paths
  (`\server\share`, WebDAV) are refused before they are touched, and the
  off-limits check runs on the real, canonical path (short names such as
  `APPDAT~1` no longer slip past).
- "Always allow" is narrower: per key combination, per file type, per
  button; never offered for schedules, programs, attachments or links.
- A lone carriage return now counts as Enter, other control characters
  cannot be typed, and copying text with a line break asks.
- More buttons ask first: Allow, Authorize, Grant, Agree, Yes, OK,
  Continue, Upload, Commit, Join, Call, Update; and a click on an unnamed
  spot of a screenshot asks.
- Agent Desk refuses to click its own window, and nothing runs while a step
  is waiting for your answer.
- Scheduled tasks ask before every step, since nobody asked just then.
- The local action server checks the key before reading a request, caps
  request size and open connections, and its key comes from Windows'
  system random generator. The file holding it is deleted on Quit.
- A strict content security policy for the notch; the glow window can no
  longer call any of the app's commands.

### Changed

- The notch shows only "Listening" while you talk; the dot meter is gone.
- A finished answer goes away by itself after 5 seconds. Keep the mouse
  over it to keep it open.
- A follow-up question replaces the previous answer instead of piling up
  under it. The conversation itself is still remembered.
- Settings and close are now at the right edge of the notch.
- Faster speech to text: silence before and after you speak is skipped,
  Whisper only processes as much audio as you said, and its working memory
  is reused between questions.
- Smoother on slower computers: the indicator's glow and the window
  resizing while an answer streams in cost much less.

### Added

- Agent Desk can now act on your computer: open web pages and apps, switch
  windows, type, press shortcuts, run commands you saved, and look at the
  screen again. Say "open Chrome and go to GitHub" and it does it. Every
  step shows in the notch, and anything that sends, deletes, buys or runs
  a command waits for your OK, with an "Always allow" option per type.
- Schedules: "every weekday at 9, open my calendar and summarise today" or
  "remind me at 5 to send the report". Manage them in Settings → Schedules.
- Settings → Actions: turn actions off, undo "Always allow", and save
  commands the AI may run by name.
- Full desktop control: Agent Desk can see the buttons, links and text
  boxes in any app (including web pages in your own browser), move the
  mouse pointer visibly and click, fill in text, scroll, use the clipboard,
  open files and folders, read text, Word and PDF documents, and attach a
  file in Teams, Slack or Outlook in one step. Clicking Send, Delete, Buy
  and the like waits for your OK, button by button.
- Browser profiles: it asks once which Chrome, Edge or Brave profile to use
  and remembers it (reset it in Settings).
- A setup screen on first launch (and from the tray, "Setup and guide"):
  checks that Claude Code or Codex is installed and signed in, shows the
  account and plan, copies the sign-in command, lets you pin one account
  folder, picks the model from the CLI's own list, shows which speech
  models are downloaded with live download progress, and explains how to
  use everything.

### Changed

- Faster actions: clicks, typing and attachments hand back what is on
  screen straight away, so the AI needs fewer round trips.
- Lighter when hidden: the notch and glow web views are asked to release
  memory while they are not shown.
- Claude and Codex now get Agent Desk's own actions as tools (through a
  local MCP server). They still get none of their own tools, and for Codex
  your apps, plugins and MCP servers are switched off during these runs.

## [0.1.2] - 2026-11-19

### Added

- Automatic updates for copies installed with the installer: Agent Desk
  checks GitHub Releases in the background, downloads and verifies a new
  version, and the tray offers "Restart to update". Turn it off in
  Settings. Scoop, winget, Chocolatey and portable copies keep updating
  through their own tool, and the tray says how.

## [0.1.1] - 2026-11-19

### Fixed

- The notch could start broken: typing, Settings and window sizing did
  nothing until the app was restarted. The interface now waits for the app
  to finish starting.
- The first time you talk, the notch now shows "Downloading speech model
  N%" instead of sitting on "Transcribing" for minutes.
- "Show desktop" (Win + D) no longer hides the notch for good or moves it
  to the corner of the screen.

## [0.1.0] - 2026-11-19

### Added

- Push to talk with Ctrl + Alt, local speech to text with whisper.cpp.
- Morphing notch on any screen edge, with an edge glow while listening.
- Answers through the Claude Code or Codex CLI.
- "Work with me" live mode.
- Insert the last answer into the app you came from.
- CI on every push and pull request: formatting, Clippy, Rust unit tests,
  UI tests with screenshots, and a Windows installer build.
- Tagged releases: installer and portable zip on GitHub Releases, with
  checksums.
- Install with Scoop, winget or Chocolatey.
- Weekly dependency security audit and Dependabot updates.


[Unreleased]: https://github.com/Kedhareswer/Agent-desk/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.4.0
[0.3.1]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.3.1
[0.3.0]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.3.0
[0.2.0]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.2.0
[0.1.7]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.7
[0.1.6]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.6
[0.1.5]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.5
[0.1.4]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.4
[0.1.3]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.3
[0.1.2]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.2
[0.1.1]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.1
[0.1.0]: https://github.com/Kedhareswer/Agent-desk/releases/tag/v0.1.0
