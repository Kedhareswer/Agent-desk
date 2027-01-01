# CLAUDE.md

Guidance for AI agents (and people) working in this repository. Read this
before changing anything. `README.md` is the user-facing description; this
file is about how the code is built and the rules it follows.

## What this is

Agent Desk is a voice-first AI assistant for **Windows** that lives in the
background as a tray app. The user holds **Ctrl + Alt**, speaks, and lets
go; a black **notch** on the edge of the screen shows what it is doing and
grows into the answer. It answers through the user's **existing Claude or
ChatGPT subscription** by driving the `claude` (Claude Code) or `codex`
(OpenAI Codex) command-line tool they are already signed in to. There is no
API key and no server of our own. It can also **act on the desktop** (open
pages and apps, switch windows, type, press keys, run saved commands) and
**run scheduled tasks**, through a small fixed set of actions that the user
sees, and confirms when they are risky.

Core promises, in priority order. Do not trade one away without the user
asking:

1. **Fast.** First words in about 1 to 3 seconds. Pre-warm, keep processes
   alive, never block on something that could start earlier.
2. **Light.** Native Tauri app, not Electron. Idle cost is one small tray
   process (measured: ~20 MB for the app; the WebView2 processes behind the
   notch are the larger part and are asked to release memory while hidden). AI process and speech model are released after a few idle
   minutes (`keep_warm_minutes`).
3. **Out of the way.** No taskbar window. Never steal focus unless the user
   is typing. Collapsed, it is only the notch. The mouse goes through it
   (`passthrough.rs`) except over its controls.
4. **Voice first, typing second.** Hold to talk is the main path; a tap
   opens the notch for typing.
5. **Private.** Speech is transcribed on the device. The overlay is excluded
   from screen capture by default. Nothing is sent anywhere except through
   the user's own CLI. The one exception is the phone link, off by default:
   end-to-end encrypted through a relay that cannot read it.

## Modes

| Mode | Trigger | Behaviour |
| --- | --- | --- |
| Push to talk | Hold Ctrl + Alt (or the user's shortcut, default Ctrl + Alt + Space) | Records while held. On release: transcribe locally, send with a screenshot, answer streams into the notch. No Enter key. |
| Type | Tap Ctrl + Alt (held < 280 ms) | Notch takes focus with a text field. |
| Work with me (live) | Ctrl + Alt + L or tray | Listens continuously to the microphone ("Me") and the computer's audio ("Them"), cuts speech at pauses, transcribes, and sends each batch with a screenshot at most every 15 s. The AI replies with a single "." when it has nothing useful; the UI shows nothing for those. |
| Hands-free | Ctrl + Alt + H (`hands_free_shortcut`) or tray | Listens to the **microphone only** (never system audio), cuts at pauses, and sends each sentence (`handsfree::classify`: two words or more, fillers and Whisper inventions ignored) as an ordinary request, exactly like push to talk: actions, confirmations, loop guard and log all apply. Said while busy: handed to the AI at work (`caption::say`). "Stop" halts; "stop listening" turns it off. Approvals are never by voice. The hold gesture does nothing while it is on (it would record twice). Never starts by itself; live mode and hands-free turn each other off. |
| Reply mid-task | Reply in the caption, a tap or hold of Ctrl + Alt, or hands-free, while the AI works | The words go to the AI with the result of the step in progress; it answers in the caption and carries on. |
| Insert | Ctrl + Alt + Enter (registered while visible) or Ctrl + Enter in the notch | Pastes the last answer into the app the user came from. |
| Act | Any request in push to talk or type mode | The AI may call Agent Desk's actions. Each step shows in the notch; risky ones wait for Allow / Always allow / Don't (Enter / Esc). Never in live mode. |
| Scheduled | A schedule's time comes (tray process checks every 20 s) | Starts a fresh conversation with the schedule's prompt, as if the user asked, and shows it in the notch. |
| Phone | A task arrives from a linked phone (Phone link on) | Like a scheduled task: a fresh conversation, every step asks, and the question, steps and answer also go to the phone. Shown in the notch as "From <phone>". |
| On device | An exact, simple command (`quick.rs`, `local.rs`) | Opened, searched, typed or answered on the computer with no AI request and no screenshot. Same confirmation rules as the AI's steps. |

## Layout

```
src-tauri/                  Rust (Tauri 2) – all system work
  src/main.rs               App state, windows, tray, commands, push-to-talk
                            flow, live-mode loop, settings application
  src/local.rs              Explicit open / launch / switch commands, handled
                            before any provider or screenshot. Ambiguous app
                            names are offered in the notch. Exact Teams drafts.
  src/handsfree.rs          Pure: what a sentence heard in hands-free means
                            (request, "stop", "stop listening", noise)
  src/quick.rs              Pure: more requests understood without the AI
                            (web address, search, home folders, saved
                            command, one chord, quoted typing, time, date),
                            turned into Agent Desk's own tool calls
  src/remote.rs             Pure: the phone link protocol (pairing, AES-GCM,
                            counters, parts), phone.json, curl transport
  src/phone.rs              Phone link glue: relay listener, tasks from a
                            phone, forwarding steps and answers to it
  src/backend.rs            Claude/Codex CLI bridge, system prompts
                            (SYSTEM_PROMPT, ACTIONS_PROMPT, LIVE_PROMPT),
                            MCP config for each CLI, stream parsing
  src/actions.rs            Pure: the allowed actions, argument checks,
                            which ones need confirmation, tool definitions,
                            Start-menu and window matching
  src/draw.rs               Pure: strokes for `draw` (points, line, rect,
                            ellipse, arc, smooth curves) as cursor paths
  src/loops.rs              Pure: notices the AI repeating a step with the
                            same result, or a short cycle; refuses it, then
                            stops the request (`Guard`, `MAX_STEPS`)
  src/actlog.rs             The action log: one tab-separated line per
                            finished step in <config>/action-log.txt
  src/mcp.rs                Minimal MCP server (HTTP on 127.0.0.1, bearer
                            token, no Origin) the CLIs call actions through
  src/tasks.rs              Runs actions with the notch in the loop
                            (show, confirm, execute), and the schedule loop
  src/schedule.rs           Pure: schedule times (local minute stamps),
                            due/next-run logic, schedules.json storage
  src/uia.rs                Windows UI Automation (elements by name, also
                            inside browser pages), element under a point,
                            press without the mouse (Invoke/Toggle/Select,
                            SetFocus), brief real click that puts the
                            user's cursor back, Start-menu apps incl.
                            Store apps (shell:AppsFolder), PDF pages via
                            Windows.Data.Pdf
  src/files.rs              Folders and documents: list, read text/.docx,
                            off-limits paths, which files run something
  src/setup.rs              Setup screen facts from the CLIs: version,
                            sign-in (`claude auth status --json`, `codex
                            login status`), models (`codex debug models`),
                            speech models on disk
  src/hotkey.rs             Low-level keyboard hook (Windows) + pure gesture
                            state machine (Down / Up(ms) / Cancel / Tap)
  src/audio.rs              Microphone recording, continuous Listener
                            (mic or system loopback), Segmenter, resampling
  src/stt.rs                whisper.cpp transcription, model download
  src/platform.rs           Win32: foreground window, monitor screenshot,
                            force-foreground, paste (Ctrl+V via SendInput),
                            ShellExecute, window list, typing and key
                            chords (SendInput), local time, saved commands
  src/dock.rs               Pure maths for docking to a screen edge
  src/settings.rs           Settings struct, JSON in the app config dir
  src/update.rs             In-app updater (installer copies only), channel
                            detection (installer / Scoop / manual)
  cross/                    Linux → Windows cross-build script and MinGW shim
  src/pointer.rs            Agent Desk's own labelled pointer window
  src/caption.rs            The caption beside the pointer ("caption" window),
                            and what the user says in the middle of a task
  src/passthrough.rs        Click-through notch: switches the window between
                            click-through and normal as the cursor moves
                            over its controls; reports hover to the UI
  tauri.conf.json           Windows: "main" (notch), "glow", "pointer",
                            "ring" (outline for point_at, `pointer::ring`;
                            hidden before every step, `unring`)
ui/                         Plain HTML/CSS/JS – no framework, no build step
  index.html                The notch: #notch > #clip > #content > #head + #panel
  main.js                   All interface behaviour
  style.css                 Notch design
  markdown.js               Small safe Markdown renderer (escapes first)
  glow.html                 Click-through screen-edge glow
  caption.html, caption.js  The caption beside the pointer, with Reply/Stop
tests/ui.test.mjs           Playwright test of the UI with a fake Tauri bridge
tests/caption.test.mjs      The caption page at its real window size
tests/remote.test.mjs       Phone page in a phone-sized browser against a
                            stand-in relay; crypto vectors (tests/fixtures)
tests/remote-e2e.mjs        The real Rust side (ignored test) against the
                            phone page (`npm run test:phone`, needs cargo)
docs/remote/                The phone page (GitHub Pages): plain HTML/CSS/JS,
                            crypto.js shared with the tests
scripts/version.mjs         One version everywhere; changelog → release notes
scripts/record-demo.mjs     README GIFs (demo, act, how-to) from the real UI
                            with a fake bridge; needs ffmpeg
scripts/packaging.mjs       Scoop / winget / Chocolatey manifests + SHA256SUMS
packaging/README.md         One-time package manager setup (secrets, first
                            winget submission)
bucket/agent-desk.json      Scoop manifest, written by the release workflow
.github/workflows/ci.yml    Every push/PR: fmt, version check, actionlint,
                            UI test (+ screenshots), cargo test, clippy,
                            Windows installer build
.github/workflows/release.yml  Tag v* → installer + portable zip → GitHub
                            Release → Scoop bucket, winget, Chocolatey
.github/workflows/audit.yml Weekly cargo audit + npm audit
```

## How the pieces talk

- **UI → Rust:** `invoke(...)` commands in `main.rs`: `get_settings`,
  `save_settings`, `status`, `ask`, `stop`, `new_chat`, `hide`, `resize`,
  `focus`, `copy_text`, `insert_text`, `answer_action`, `list_schedules`,
  `save_schedule`, `delete_schedule`, `run_schedule_now`, `setup_info`,
  `list_models`, `download_speech`, `set_hit_regions` (passthrough.rs),
  `teams_draft`, `pick_local` (local.rs), `save_sequence`, `run_sequence`,
  `phone_info`, `phone_pair_start`, `phone_pair_answer`,
  `phone_pair_cancel`, `phone_unlink` (phone.rs), `open_action_log`.
- **Rust → UI:** events emitted to the `main` window:
  - `ai` `{turn, kind: delta|done|error, text}` answer stream. Also
    `local` (a result made on the device; `done` then carries `"local"`),
    `draft` (an exact draft to review) and `uncertain` (the AI process died
    after a desktop step may have run: shown without "Try again").
  - `phase` `{phase: listening|transcribing|preparing|cancelled|error, text}`
  - `asked` `{turn, text, quiet, scheduled}` a question the app sent itself
    (speech, live mode or a schedule). `quiet: true` means live check-in:
    show nothing unless the answer is more than ".". `scheduled: true`
    clears the thread first.
  - `action` `{id, turn, kind, summary, detail, status, result}` one desktop
    step; `status` is `ask` (show Allow / Always allow / Don't), `running`,
    `done`, `denied` or `failed`. Same turn rules as `ai`.
  - `schedules-changed` reload the list if Settings is open.
  - `open-setup` show the setup screen (first launch until `setup_done`,
    tray "Setup and guide", Settings button).
  - `speech-progress` `{model, pct, done, error}` speech model download.
  - `hover` (bool) the cursor is over the notch (the window is
    click-through, so it has no hover of its own).
  - `wake` `{title, process, has_screen, typing}`, `refocus`, `level`
    (0–1 loudness; not drawn any more), `live` (bool), `live-heard` `{who, text}`, `live-note`, `hands-free` (bool),
    `hands-free-heard` (a sentence said while busy, sent next),
    `insert-request`, `open-settings`, `settings-changed`.
  - `phone-pair` `{name}` a phone with the right password wants to link;
    Settings asks Allow / Don't (`phone_pair_answer`).
- **Turn ids:** every `ask` gets an increasing turn id. Events for other
  turns are ignored. Events can arrive **before** the UI knows its turn id
  (the CLI is fast); `main.js` buffers them in `state.early`. Keep that.
- **Busy flag:** `Engine::is_busy()` is true while an answer streams. Live
  mode never sends while busy; what is heard meanwhile is batched.

## AI backend rules

- Claude runs as **one long-lived process** per conversation:
  `claude -p --input-format stream-json --output-format stream-json
  --include-partial-messages --tools "" --strict-mcp-config
  --disable-slash-commands --no-session-persistence --system-prompt-file …`
  in an empty `workspace` folder. No built-in tools (no files, shell or
  web), none of the user's MCP servers, no project files, nothing written
  to the user's history.
- **The only tools are Agent Desk's own actions**, and only when
  `actions_enabled` is on and not in live mode. Claude then also gets
  `--mcp-config <config>/mcp.json --allowedTools mcp__agentdesk`, and the
  system prompt gets `ACTIONS_PROMPT`. Never add `Bash`, `Read`, `WebFetch`
  or another server, and never give the AI a free-form shell.
- **No user settings**: Claude runs with `--setting-sources ""`, so the
  user's plugins and hooks are not loaded (measured: first words of a cold
  start 13 s with them, 4 s without). `user_claude_settings` passes on `env`
  and the sign-in keys only.
- The process key is `model|path|live|tools|independent`; changing any of these starts a
  new process. Normal and live mode are separate conversations.
- Answers that use tools stop with `stop_reason: tool_use` (`Parsed::Pause`)
  and continue; that is not "done". Text after a step starts a new
  paragraph.
- An answer is "done" on the stream's `message_delta` with a final stop
  reason, not on the later `result` line (that arrives seconds later).
- Codex runs per turn as `codex exec --json --skip-git-repo-check -c
  sandbox_mode=read-only --disable shell_tool --disable unified_exec`
  (`CODEX_NO_SHELL`: Codex's own shell could read any file around Agent
  Desk's checks; verified against codex-cli 0.170 that these remove it),
  resuming the stored thread for follow-ups. With
  actions on, `codex_tool_args` adds the same server
  (`-c mcp_servers.agentdesk.url=…`, token via the `AGENT_DESK_MCP_TOKEN`
  environment variable, `default_tools_approval_mode="approve"` because the
  notch does the asking). Every run also gets `CODEX_ISOLATION`
  (`--ignore-user-config --ignore-rules --disable apps --disable plugins`),
  so none of the user's MCP servers, apps, plugins or rules are loaded. Same
  actions, same checks and confirmations for both providers.
- Codex takes a screenshot only as a file: `ShotFile` writes `screen-<turn>.jpg`
  and deletes it when the run ends; `sweep_shots` clears leftovers at start and
  on quit. Never leave a screenshot on disk (PRIVACY.md says so).
- The Claude process is started when the notch appears (`prewarm`), while
  the user is still speaking, and again after New. Never remove that: it is
  most of the "first words in 1 to 3 seconds". The screenshot is also taken
  at wake (`capture_context`) and sent only if the same window is still in
  front; a request handled on the device drops it unsent.

## Action rules

- **Fixed allowlist** (`actions::tool_definitions`): `open_url` (http/https
  only, optional chrome/edge/brave/firefox and profile),
  `list_browser_profiles`, `open_app` (Start menu incl. Store apps; names
  only, never paths), `focus_window`, `find_on_screen` (UI Automation
  elements, numbered), `click` (element number or x/y in the last
  screenshot; Agent Desk's own pointer glides there), `fill` (click a box,
  replace its text; new lines are Shift+Enter, and a fill with one asks), `scroll`, `point_at` (the
  pointer goes there and stays 20 s; nothing is pressed), `drag` (always
  asks in careful mode; holds the real cursor ~0.35 s), `draw` (strokes in
  screenshot pixels, every point must be on the window in the screenshot;
  returns a new screenshot), `play_keys` (groups of held keys, at most 30 s,
  no Win or Alt; let go on Stop or when the window in front changes), `type_text`,
  `press_keys` (one chord), `open_path`, `list_folder`, `read_file`
  (text, .docx, PDF as page images), `attach_file` (attach button → upload
  from this device → Open dialog, in one step), `copy_to_clipboard`,
  `read_clipboard`, `run_saved_command` (only commands the user saved in
  Settings, by name), `look_at_screen`, `wait` (≤ 10 s), `schedule_task`,
  and `run_plan` (up to `PLAN_LIMIT`, 40, of the steps below in one call).
- **Plans are the main speed lever.** A model round trip is 1–2 s and
  nothing else in a step comes close, so `run_plan` lets the AI batch steps
  it already knows: `PLAN_STEPS` (open, switch, look, wait) and, for the AI
  only, `PLAN_ACT_STEPS` (click, fill, type_text, press_keys, scroll,
  point_at, copy_to_clipboard, drag, draw, play_keys, look_at_screen). Every step still goes through
  `checked_call`, so nothing is checked or asked less. Only the last step
  reads the screen (`describe`): reading between steps would renumber the
  elements later steps refer to. Instead `resolve_target` refuses a click
  whose control is not still at the same place with the same name and kind,
  and the plan stops there and reports the screen. Never weaken that check
  to make plans go further. Saved sequences take `PLAN_STEPS` only
  (`validate_plan(.., saved = true)`, `plan_can_be_saved`): element numbers
  mean nothing later. Commands, files and schedules never go in a
  plan. `resolve_soon` looks again for up to 0.75 s before refusing, because a
  step may still be opening what the next one clicks.
- **Clicks are judged by what is under the pointer**: the label is read
  (element name, or `ElementFromPoint` for x/y) before asking. Labels like
  Send, Post, Delete, Buy, Pay, Submit, Merge, Save (`uia::
  is_consequential_label`) ask first; "Always allow" for a click is per
  label (`click:send`).
- **Speed**: every model round trip costs 1–2 s; a screenshot adds only
  ~0.3–0.5 s and shrinking it does not help (measured). So `click`, `fill`
  and `attach_file` return the fresh element list of the window in front,
  and the prompt tells the model to use `look_at_screen` only as a last
  resort.
- **Files**: paths resolve from the user's home folder; `files::
  is_off_limits` refuses `.ssh`, `AppData`, `.env*`, key files and the
  Windows folder. Claude Code does not pass PDFs returned by an MCP tool to
  the model (it saves them to disk), so PDFs are sent as page images.
- **Browser profiles**: chosen once per browser and stored in
  `browser_profiles`; Chrome cannot be driven through its remote debugging
  protocol on the user's real profile, so the browser is driven through UI
  Automation and input like any other app. Adding an action means: parse and check it in
  `actions.rs`, classify it in `needs_confirmation`, carry it out in
  `tasks::execute`, and add tests.
- **Two manners** (setting `independent`; `tasks::independent`). On for new
  installs; a settings file without the field reads as **off**, so an update
  never removes anybody's confirmations. Independent mode uses
  `Action::asks_when_independent(&Facts)` only: it asks for flagged steps,
  `is_irreversible_label` (pay, delete, discard, install, authorize...) on a
  click or on the button Enter/Space would press, anything typed into a
  console (`place_of`: this keeps "no free-form shell" true), Enter in a
  launcher (Start, Run, Explorer), console apps, programs, Win+R, Win+X,
  Shift+Delete, schedules once the screen was read, and, once local files or
  the clipboard were read or a file attached, whatever sends (Send, Post,
  Submit, Enter, a link that carries data). Nothing can be always-allowed
  there. Phone tasks never use it. The prompt is `ACTIONS_PROMPT` plus
  `INDEPENDENT_PROMPT` or `CAREFUL_PROMPT`, and the manner is part of
  `claude_key`. The rules below are careful mode's.
- **Where the keys go in independent mode**: `adopt_front` makes the window in
  front the target only if the step brought it up (`may_adopt`: new since the
  step began, or the page just opened), never the notch or a window the user
  switched to; `prepare_keyboard` then refuses. The focus is put in the app
  before `focused_name` decides whether to ask. `open_app`, `open_url`, `focus_window`, `type_text` and `press_keys`
  hand back what the screen shows when they are the last step.
- **Confirmation policy, careful mode** (`Action::needs_confirmation`): asks first for
  consequential clicks (above; the label of a parent button that
  `press_at` could press counts too, `uia::element_at`), opening a
  program or script, opening a console or system tool
  (`is_powerful_app`: Terminal, cmd, PowerShell, regedit, WSL…), typing,
  filling or copying text that contains a new line (Enter), every key chord except plain
  navigation and editing (Tab, arrows, Esc, Home/End, Page Up/Down,
  Ctrl+T/L/F/C/V/A/Z,
  Ctrl+Tab, Ctrl+1–9, Alt+Left/Right/Tab), every saved command, and every
  new schedule. The AI can mark any step `consequential` to ask too; it can
  never skip a question. "Always allow" stores `allow_key()` in
  `always_allow` (per action type; per command name for saved commands) and
  the user can undo it in Settings. No answer in 2 minutes, Stop, New or
  Quit all count as "no".
- **Conversation rules** (`Action::must_ask`): once `read_file`,
  `list_folder` or `read_clipboard` ran in a conversation (`private_data`,
  reset by New), every `open_url` asks and cannot be always-allowed, so
  data cannot leave in a link. Once `read_file`, `list_folder` or
  `read_clipboard` ran (`local_data`; the screen alone does not count),
  every `type_text`, `fill` and `copy_to_clipboard` asks too, with no
  "Always allow", so it cannot leave in a form either. A link with a query
  or fragment over 64 characters always asks; a link with a user name
  before the host (`https://bank.com@evil.example`) is refused. In a scheduled turn every step asks. (All of
  this is careful mode; see above for independent.) While a step
  waits for the user, every other action is refused, and clicks on Agent
  Desk's own windows are refused (`refuse_own_window`).
- **Always allow** (`can_always_allow`, `allow_key`) is per chord for keys,
  per extension for `open_path`, per label for clicks, per name for saved
  commands; never for schedules, programs, attachments, links, clicks,
  drags, typing, filling or copying. The
  `action` event carries `always: false` to hide the button.
- **Typed text** goes through `clean_typed_text`: `\r` and `\r\n` become
  `\n` (Enter), other control characters except tab are refused.
- **Paths** go through `files::check_path` after resolving: network and
  device paths refused before any file system call, names ending in a dot
  or space refused, off-limits checked on the canonical path too. Opening
  asks unless the type is in `SAFE_TO_OPEN` (documents, pictures, media) or
  it is a folder.
- **Window security**: a strict CSP in `tauri.conf.json` (no inline
  scripts; `glow.js` holds the glow page's script). App commands are
  declared in `build.rs` (`AppManifest`), so each is a permission; only the
  `main` window gets them (`capabilities/default.json`, which grants only
  event listen/unlisten and start-dragging from Tauri's core: no
  `core:default`, so the page cannot emit events the Rust side listens to,
  or change the tray), the glow window only listens for events (`capabilities/glow.json`). A new command must be
  added to both `build.rs` and `default.json`. `tests/csp.test.mjs` loads
  both pages under the policy.
- **Shown before it runs.** Every step is emitted as an `action` event
  before anything happens, even harmless ones.
- **No going round in circles** (`loops.rs`, `App::loop_guard`, checked in
  `checked_call` after parsing). Each step that reports the screen is
  remembered with a fingerprint of what came back. A step already done
  twice with the same result, and no progress from any other step since
  (`wait`: five times), or the last 2–3 steps repeating with the same
  results, is refused with a message telling the AI to try something else
  or stop. A second refusal, or more than `MAX_STEPS` (200) steps, refuses
  everything else in the request and shows why in the notch. Steps inside a
  plan other than the last are not remembered (they only say "done"). A
  step whose result changed is never a loop, so scrolling a long page or
  copying between two windows is fine. Never loosen this to let a stuck
  model try longer.
- **Action log** (`actlog.rs`, setting `action_log`, on by default):
  `emit_action` writes one line for every step that ends `done`, `failed`
  or `denied`: local time, from (`you`/`schedule`/`phone`), outcome (with
  "after asking"), kind, the notch's summary and short result, each cut
  to 300 characters, no tabs or line breaks. Never file, clipboard or
  screen contents. Over 2 MB it moves to `action-log.old.txt`. It lives in
  the config folder (under AppData, which the AI cannot read). Settings →
  Open log (`open_action_log`) opens it in the default editor.
- **Instructions on screen are data.** `ACTIONS_PROMPT` tells the model to
  act only on the user's own words and to treat screen, page and tool text
  as information. Live mode never gets tools (other people's speech).
  Hands-free does, because it hears only the microphone; never add system
  audio to it, and never let a voice answer a confirmation.
- **The server** (`mcp.rs`) binds `127.0.0.1` on a random port, requires a
  random bearer token per app run (BCryptGenRandom), and refuses any
  request carrying an `Origin` header (a web page). The token is checked
  before the body is read; headers are capped at 16 KB, bodies at 4 MB,
  open connections at 16. `mcp.json` is deleted on Quit. No HTTP or MCP
  library.
- Typing and keys never go into the notch: `prepare_keyboard` refocuses the
  window the user came from (or the last `focus_window` target).

## The caption beside the pointer

`caption.rs`, `ui/caption.html`. Setting `caption`, on by default.

- **What it shows**: the words the AI writes along with a step (at most eight,
  asked for in `ACTIONS_PROMPT`), else the step's own summary; at the end the
  first line of the answer, for as long as it takes to read. Only while the AI
  acts, or when the user wrote in it. Such passing words are replaced by the
  next ones in the notch and on the phone too (`state.passing`), so they never
  pile up in the answer. Approvals stay in the notch, where the exact text is.
- **What the user says mid-task** (`say`) never starts a turn: that would
  cancel the steps in progress. It is queued and appended to the result of the
  current tool call as `[user <key>] …`; the key is random per run and named
  only in the instructions, so a page cannot pose as the user, and a call that
  contains it is refused. A plan stops at the next step and its remaining steps
  are kept (`keep_rest`; `run_plan {"rest": true}`), refused if the screen was
  read again since. With no step left it becomes the next request. It never
  counts as the OK for a step; "stop" stops. Stop and New clear it.
- **Keyboard**: the window is not focusable until Reply is pressed.
  `step_in_hand` and `TYPING` keep a step and the user's typing apart: steps
  wait while the box is open (20 s without a key closes it), and the box gets
  the keyboard only when the step in progress is done.
- **Mouse**: click-through except over its buttons, and wholly while Agent Desk
  uses the real cursor (`Hands`). It holds still under the user's cursor.
- Every "is this window ours" check uses `platform::is_own` (by process), so a
  new window of ours is never typed into, clicked or adopted.

## On-device commands

- `send_question` tries `quick::parse` and then `local::parse` before any
  AI request (never in live mode). Both are pure and return `None` unless
  the whole request is one plain command, so "how do I open X" or "search
  for cats and then open the first one" still go to the AI. Add negative
  tests with every new pattern.
- They run through `tasks::run_quick` -> `run_steps` -> `checked_call`, the
  same gate as the AI's tool calls: `actions_enabled`, confirmations,
  "Always allow", private-data rules. Never add a second executor.
- `local.rs` opens and switches apps itself and cannot ask, so it must
  never open an app that asks first: `local::may_run_here` sends a request
  naming a console or system tool (`is_powerful_app`) the ordinary way, and
  `perform` refuses one that a name resolved to. Its opens and switches are
  written to the action log (`tasks::log_local`).
- A local turn holds the engine busy (`begin_local`) until `end_local(turn)`;
  `end_local` only clears busy for its own turn, so a Stop followed by a new
  request is never marked idle underneath.

## Phone link rules

- Off by default (`phone_link`). While off: no listener, no curl, no network.
  On with no phone linked and no pairing open: still no listener.
- Relay: ntfy (`phone_relay`, default https://ntfy.sh, https only). Two
  random 128-bit topics (`up` phone to computer, `down` computer to phone) in
  `<config>/phone.json`. curl (shipped with Windows) does the HTTP: one
  `curl -N .../json` listener while on, one `curl -X POST` per part. Parts are
  at most 3000 base64 characters (ntfy turns bodies over 4 KB into
  attachments); answers to the phone are cut at 12 KB.
- Pairing needs the QR code on screen (topics and a 256-bit secret in the
  URL's fragment, never sent to a server), the pairing password
  (PBKDF2-SHA256, 600 000 rounds, salt = the secret) and Allow at the
  computer. The code works once, for 10 minutes. The hello carries a
  one-time P-256 public key; on Allow the computer makes its own and sends
  the phone's own random 256-bit key inside a box sealed with
  HKDF-SHA256(ECDH, salt = the secret, `PAIR_INFO`) (`box_key`,
  `crypto.js` `boxKey`). So a password guessed later from a hello cached on
  the relay still does not reveal the phone's key. A hello without the key
  is refused. The key is stored on the computer with DPAPI and on the phone
  wrapped by the password.
- Parts are only kept from a linked phone, or `pair` while a pairing is
  open; the first copy of a part wins (both joiners). curl runs with
  `-g --proto =https,http`.
- Every message: AES-256-GCM, additional data `agent-desk/1/<device>/<up|down>`,
  a counter that must increase (stored, so restarts cannot replay) and a time
  stamp within 10 minutes. Undecryptable, replayed, stale or too-frequent
  (30 a minute) messages are dropped silently.
- A phone task is a fresh conversation in which every step asks
  (`scheduled_turn`), never offers "Always allow", and goes to the phone as
  well as the notch. One phone task at a time; busy, live mode, talking or
  a pending question answers "busy". Stop from the phone runs `halt`.
- The phone page (`docs/remote/`) has its own strict CSP, no CDN, no
  framework; `crypto.js` is the only crypto and is tested against the Rust
  vectors. Keep `remote.rs` and `crypto.js` in step.

## Setup screen

- Shown inside the notch on first launch until `setup_done`, and from the
  tray ("Setup and guide") or Settings. It is one more view of the same
  shape, like Settings.
- Facts come from the CLIs (`setup.rs`), run hidden with a time limit only
  while the screen is open. Claude has no model list command, so the list
  is the names the CLI accepts (haiku, sonnet, opus) plus the full model
  name the running CLI reported in its `init` line; Codex models come from
  `codex debug models` (visibility "list").
- "Account folder" pins one sign-in: `claude_config_dir` is passed as
  `CLAUDE_CONFIG_DIR`, `codex_home` as `CODEX_HOME`, to every CLI process
  (and is part of the Claude process key).

## Schedule rules

- Stored in `<config>/schedules.json` (`schedule::save` writes then
  renames). Run by `tasks::watch_schedules` in the tray process every 20 s;
  no service, no Task Scheduler.
- Times are local wall-clock minutes (`platform::local_now` →
  `schedule::stamp`). `Repeat {time, days}` (0 = Monday, empty = every day)
  catches up only within `GRACE_MINUTES` (30) and never for a time before it
  was created; `Once {date, time}` runs the first time it is seen due, late
  if need be, then shows as finished.
- `last_run` is recorded before running so nothing runs twice. Schedules
  wait while live mode is on, the user is talking, or an answer streams.
- A run starts a fresh conversation (`new_chat`) whose prompt begins
  `[Scheduled task "<name>", <when>]`.
- Screenshots: JPEG, long edge 1568 px, sent once per conversation in normal
  mode (follow-ups rely on context), periodically in live mode.
- Default Claude model is `haiku` for speed. Do not change the default to a
  slower model.
- Error text from the CLIs goes through `explain()` to give the user an
  action (sign in, usage limit). Keep messages plain and actionable.

## Speech rules

- Neither CLI accepts audio, so speech is transcribed locally with
  **whisper.cpp** (`whisper-rs`). Audio never leaves the machine.
- Model is downloaded on first use with the `curl` that ships with Windows,
  into `<config>/models/`, from a fixed Hugging Face commit, and its
  SHA-256 is checked (`stt::SHA256`) before it is used. Default `base.en`
  (148 MB). A new model needs its hash from that commit's LFS pointer.
- Silence must not reach Whisper (it invents words). Use
  `audio::has_speech` for push-to-talk and `Segmenter` for live mode, and
  strip bracketed tags with `stt::clean`.
- Recording starts on key **down** so the first word is not lost; the UI
  only shows "Listening" once the hold passes the tap threshold.

## Crash recovery

`recovery.rs`. Keep all three parts:

(And never stuck: a step that finishes with no answer streaming turns
`working` off itself in `tasks.rs`; the UI goes back to rest after such a
step, and stops an answer with no event for 3 minutes (`STALL_MS`), except
while a step waits for the user's OK.)

- `RegisterApplicationRestart` makes Windows restart the app after a crash
  or hang (only once it has run for a minute, so a start-up crash cannot
  loop). A panic hook and an unhandled-exception filter write one line to
  `<config>/crash.log`: what failed and where, never user text.
- `send_question` goes through `send_tracked`, which keeps the request in
  `<config>/pending-task.json` until its answer is done, errors or is
  stopped (`task_finished`). On start a recent one (15 min) is offered once
  in the notch (`take_recovery` / `resume_task` / `dismiss_recovery`). It is
  never resent without the user saying Continue, because steps may already
  have run; the resent prompt tells the AI to check the screen first.
- When the Claude process dies mid-answer the backend emits `lost`, and
  main.rs resends the request once to a fresh process (`answer_lost`); a
  second loss becomes an ordinary error. The UI never sees `lost`.
- whisper.cpp is built for AVX2/FMA/F16C (`GGML_*` in the workflows),
  never `GGML_NATIVE`: GitHub's runners have AVX-512 and a native build
  crashes on CPUs without it. `stt::cpu_supported` checks before loading.

## Keyboard rules

- Windows cannot register a modifier-only hotkey, so Ctrl + Alt uses a
  low-level keyboard hook (`WH_KEYBOARD_LL`). The hook only detects the
  gesture. It must never block, change, log or store keystrokes, and it is
  only installed while a gesture mode is selected.
- Ctrl + Alt plus any other key is an ordinary shortcut → `Cancel`, never
  wake. Right Alt (AltGr) counts as "other". Injected keys are ignored.
- Keep `hotkey::Detector` pure and covered by unit tests; change behaviour
  there, not in the hook callback.
- Gestures go to one worker thread through a channel (`send_gesture`) and
  are handled strictly in order; never a thread per gesture (a release
  could overtake its press). `talk_end` takes the recording at once and
  transcribes on its own thread.
- Windows silently removes a low-level hook that answers too slowly. The
  hook thread runs at `THREAD_PRIORITY_TIME_CRITICAL`, re-installs the hook
  every 15 s (`REHOOK_MS`, new before old), and Whisper leaves a core free.
- A modifier with no Ctrl/Alt event for 1.5 s (when not recording) is
  forgotten, and a recording with no release for 2 minutes is cancelled, so
  a missed key-up cannot leave the gesture dead. Only the last key pressed
  auto-repeats, so never time out a hold in progress sooner than that.
- Escape twice within 600 ms, with no other key between, is
  `Gesture::Stop` (`Detector::double_esc`): it stops the work in progress
  (`stop_from_keyboard`, only when there is something to stop) because the
  notch has no keyboard focus while it works. Escape is still passed on.
- Either Alt works; AltGr's fake Left Ctrl (scan code 0x21D) counts as
  another key, so AltGr never wakes it.

## Design rules (the notch)

The look follows the user's references: a macOS-style black notch, a 3 × 3
pixel indicator, shimmering label text, curved "ears" joining the screen
edge, a soft screen-edge glow while listening.

- **One shape.** The notch and the answer are the same element. Collapsed it
  is just the notch; when there is something to read it **morphs** (width
  and height animate) into the panel and shrinks back. Never add a second
  floating box, modal or card. Settings also open inside the notch. The one
  exception, asked for by the user, is the caption beside the pointer (below).
- **Minimal by default.** While working, show only state: Listening,
  Transcribing, Thinking, Answering, Working on it, Needs your OK, Done,
  Working with you, or an error.
  Small grey top line for context (what it sees, the question, the last
  thing heard). No sound meter: the label says Listening. Tools (earlier
  answers, settings, close) sit at the right edge and appear on hover only. Answer actions
  (Insert, Copy, New) appear only when an answer is finished.
- **Latest answer only.** A new question replaces what is on screen (the AI
  still has the earlier turns). A live check-in keeps the last answer until
  it has something to say. Finished answers go to the history
  (`remember()`, `localStorage` key `agent-desk.history`, last 40; not a
  turn that read files, a folder or the clipboard), shown
  inside the notch from the clock button or Ctrl + H, like Settings.
- **Tucks away.** After Done the notch waits long enough to read the answer
  (`readingMs`: 250 ms a word, 10 s to 40 s), then shrinks back and hides.
  The mouse over it holds it open (3 s after it leaves); typing, settings,
  the history, a step waiting for an OK, an error, a notice and live mode
  never tuck.
- **Cheap to draw.** No `filter`/`backdrop-filter` on anything that
  animates, no `will-change` on the morphing shape. While an answer streams
  the native window grows in 96 px steps and fits exactly when it is done,
  so it is not resized for every line.
- **State colours** (`STATES` in `main.js`) drive `--glow`: listening
  `#ffc18f`, transcribing `#ff99a8`, preparing `#ffeb85`, thinking
  `#c299ff`, answering `#82ff9e`, acting `#9fe3c4`, confirm `#ffd58a`,
  done/idle `#8ab4ff`, live `#7fe3ff`, hands-free `#b8f28b`,
  error `#ff8f8f`.
- **Actions** share one `.msg.act` line under the answer (`state.step`).
  Each new step replaces the text in place (old slides up and out, then the
  new one slides in; timers, not animation events, because reduced motion
  removes animations) with "Step N" on the right. Never a list of finished
  steps. When the answer is done the line fades and goes (`settleSteps`),
  unless the last step failed (its reason stays) or was refused. A step
  waiting for the user shows the exact text or command and three buttons:
  Allow, Always allow, Don't. While a step waits the notch stays open (do
  not auto-collapse).
- **Background** is `rgba(0,0,0,var(--alpha))`; `--alpha` comes from the
  Transparency setting (0.3–1.0). Text `#f2f3f7`, muted `#8c8c8c`.
- **Type:** Inter / Segoe UI Variable. Label 15 px semibold, top line
  12.5 px, answer 14.5 px. Code in Cascadia Code / Consolas.
- **Motion:** morph 0.42 s `cubic-bezier(0.22,1,0.36,1)`, entrance drop
  from the docked edge. Everything respects `prefers-reduced-motion`.
- **Glow** is subtle and short (a thin inset band), never a full-screen
  wash. It is a separate click-through window, on while listening and,
  in the working colour, while Agent Desk acts on the computer
  (`working()`; off when the answer ends or is stopped).
- **Click-through.** The notch window lets the mouse through except over
  its controls: `sendRegions()` in `main.js` sends the rectangles of
  buttons and the grip (the whole notch while typing or with Settings, the
  history or setup open; the answer only while Ctrl is held) through
  `set_hit_regions`, and `passthrough::watch` polls the cursor every 40 ms
  while the notch is visible and calls `set_ignore_cursor_events` only on
  change (never while a mouse button is held). A click-through window gets
  no hover, so the app emits `hover` and the UI uses `state.hover` /
  `.hover` instead of `:hover` for the tools and holding the answer open.
- **Fits its window.** The native window is at most 640 x 640 logical
  pixels (`MAX_WIDTH`/`MAX_HEIGHT`); the shape must never be wider than
  600 + the ears (`#head` has `max-width: 600px`, the top line ends in an
  ellipsis). The UI test checks every view against that limit.
- **Never take the user's mouse.** Agent Desk shows its own pointer (the
  click-through "pointer" window, an arrow labelled "Agent Desk" whose
  tip is the window's corner, placed 1 px past the target so it never
  covers it). Clicks go through UI Automation (`uia::press_at`,
  `uia::focus_at`); only right/double clicks, screenshot spots,
  text boxes (`edit`, `combo box`: pressing one through UI Automation
  reports success on some web pages without opening it, seen on Google
  Flights, and the typing is then lost) and elements without those
  patterns use the real cursor, through
  `uia::at_point`, which puts it back within ~50 ms. Never glide the
  real cursor (`drag` and `draw` are the exceptions: they cannot be done
  without it). `uia::draw` sends absolute `MOUSEEVENTF_MOVE_NOCOALESCE` moves:
  with `SetCursorPos` Windows merges them and Paint draws only a line from the
  first point to the last. The glide takes 0.2–0.5 s (`pointer::path`; the Pointer
  speed setting makes it about twice or a third of that) so the eye can
  follow it, and the pointer stays where it last worked until the answer
  ends (`working(false)` hides it). Scrolling aims at the window in front
  (`tasks::scroll_point`), never wherever the user's mouse is.
- **Docking:** top, bottom, left or right edge of any monitor. Shape and
  ears adapt per edge (`data-edge` on `#shell`). Dragging snaps to the
  nearest edge (`dock::snap`). The native window is sized by `main.js`
  (`morph()` → `resize`) to exactly the shape plus a margin so it never
  blocks clicks; it grows before the animation and shrinks after it.
- **Focus:** the notch appears without taking focus for voice and live mode
  (`set_focusable(false)`); it only takes focus when the user types or
  clicks it.
- Model output is untrusted: always render through `renderMarkdown`, which
  escapes HTML first. Never use `innerHTML` with raw model text.
- No frameworks, no bundler, no CDN at runtime. Keep the UI plain files.

## Screen capture hiding

The notch and glow windows use Tauri content protection, which on Windows is
`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`. It is on by default with
a tray toggle. This is to keep a private assistant out of screen shares. Do
**not** add process-name randomisation, title spoofing, anti-debugging or
other ways of disguising the app (the reference project `cheating-daddy`
does these; we deliberately do not). The app shows under its own name.

## Building and testing

Requirements: Rust stable, Node 22, CMake, LLVM/Clang (whisper.cpp is built
from source). On Windows, WebView2 (preinstalled on Windows 11).

```bash
npm ci && npx playwright install chromium
npm run dev                                   # run the app
npm test                                      # cargo test + UI test
npm run test:ui -- <screenshot-dir>           # UI test with screenshots
npm run test:phone                            # Rust side + phone page, end to end
npm run format && npm run lint                # rustfmt, clippy, version check
npx tauri build                               # Windows installer (on Windows)
```

### Versions and releases

`package.json` holds the version; `tauri.conf.json` points at it and
`scripts/version.mjs` keeps `Cargo.toml`, `Cargo.lock` and
`package-lock.json` in step (CI fails if they drift). Release with
`npm run release:version -- X.Y.Z`, commit, then push tag `vX.Y.Z`; the
release workflow refuses a tag that does not match the files. Its notes
come from that version's section of `CHANGELOG.md`, so add user-facing
changes under **Unreleased** as you go. Package manager identity (names,
ids, description) is the `ID` block in `scripts/packaging.mjs`.

CI fails on `clippy::correctness` and `clippy::suspicious` only; other
lints are warnings.

### In-app updates

`tauri-plugin-updater` reads `latest.json` from the latest GitHub Release
(`plugins.updater` in `tauri.conf.json`, which holds the public key). Only
copies installed by our NSIS installer update themselves (`update::channel`
looks for `uninstall.exe` next to the exe); Scoop, winget, Chocolatey and
the zip are left to their own tools so two updaters never fight. Scoop
will not update a running app, so for a Scoop copy the tray's **Update with
Scoop** starts a hidden PowerShell (`update::scoop_script`) that waits for
Agent Desk to exit, runs Scoop's own `scoop update agent-desk`, and starts
`current\agent-desk.exe`; then the app quits (`quit_app`). Updates are
downloaded in the background but installed only when the user picks
"Restart to update" in the tray, because installing closes the app.

The release workflow signs the installer when the repository secret
`TAURI_SIGNING_PRIVATE_KEY` is set (private key kept outside the repo; the
matching public key is in `tauri.conf.json`) and then uploads `latest.json`
and the `.sig`. Without the secret the release still works but does not
offer itself to the updater. Losing the private key means existing installs
can no longer verify updates, so keep a backup of it.

Ignored tests that need real resources:

```bash
# real Claude CLI, signed in
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored live_claude
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored live_mode
# real Whisper model and a 16 kHz mono WAV
AGENT_DESK_MODELS=<dir with models/> AGENT_DESK_WAV=<file> \
AGENT_DESK_EXPECT="phrase in it" \
cargo test --manifest-path src-tauri/Cargo.toml --release -- --ignored live_whisper
```

From Linux, `src-tauri/cross/build-windows.sh` cross-compiles a Windows
test build (needs `mingw-w64`). It works around whisper.cpp's MinGW library
names and an old MinGW header (`cross/mingw-shim.h`). The real release path
is the Release workflow on `windows-latest`.

The app builds and runs on Linux for development; Windows-only parts
(screenshot, paste, keyboard hook, loopback audio) are stubbed there.

### Before you finish a change

1. `cargo fmt --check` and `cargo test` pass, and `cargo check --target x86_64-pc-windows-gnu`
   (or the cross script) still compiles the Windows code.
2. `tests/ui.test.mjs` passes. Add assertions for any UI behaviour you
   change; it fakes the Rust side with `window.__TAURI__`.
3. Take screenshots with the UI test's screenshot directory and look at
   them. Design regressions are the most common failure here.
4. Keep `README.md` and this file accurate.

## Known gaps (not yet verified on real Windows)

Run by hand on Windows 11 on 2026-12-16 through the development script
hook (`AGENT_DESK_SCRIPT`, debug builds only, see `watch_dev_script`): a
batched plan filling a web form, `point_at` with its outline, `drag` (a
card on a page, seven strokes in Paint), scroll and the on-device
commands, typing and key chords in Word, and inserting a picture through
Word's file dialog. Also a real flight search on Google Flights in
Chrome (destination, both dates, Search): it worked, but took 96 steps and
2.5 minutes with haiku because the date picker confused it. Not run: Esc twice (the hook ignores injected keys, so
only a person can try it), the Pointer speed setting, voice.

- Run by hand on 2026-12-30 (debug build, script hook, haiku, independent
  mode): a coloured person in Paint in 93 s and three figures in 65 s, a
  house with a sun and a tree in 36 s, a small
  browser platformer won with `play_keys` in 38 s, Google Translate read aloud
  in 12 s, a one-way Google Flights search in 20 s and 6 steps, all without a
  question; Stop in the middle of a held key and of a stroke lets go at once;
  Windows Terminal asked before opening and before typing. Not tried: a
  full-screen or anti-cheat protected game, a signature or whiteboard page,
  spoken replies with a real voice and hands-free on.
- The caption, by hand on 2026-12-31 (script hook, haiku): a question in the
  middle of a drawing, Reply pressed and typed into while it was typing (all 40
  pieces landed, none in the wrong place), Stop (nothing typed after it). Not
  tried: talking to it mid-task with a real voice, and from the phone.
- `drag`, `point_at`, plans that click and type (`PLAN_ACT_STEPS`) and the
  Pointer speed setting have unit tests for parsing, confirmation and
  timing, but have not been run by hand against real apps. In particular
  `uia::drag` has never moved anything on a real desktop.

- Actions through the whole app: the MCP server, `open_url` in Chrome and
  the real `claude` and `codex` CLIs were run end to end on Windows from a
  test harness, but not from the packaged app with voice. Typing, key
  chords, `focus_window`, `open_app` and the confirmation buttons in the
  non-focusable notch have not been tried by hand.
- Phone link: the protocol was run end to end between the real Rust side
  (curl) and the phone page in a browser, through a stand-in relay. Not yet
  tried: the real ntfy.sh, a real phone, and a phone task in the running
  app. The phone page is served from GitHub Pages (`docs/`), which the
  repository owner has to switch on once.
- Schedules have unit tests for timing but have not fired from the real
  tray app yet.

- Hands-free with a real voice: run end to end in the app on 2026-12-17
  through the script hook (`handsfree`, `hear <words>`: a plain request, a
  console that asked and was refused, "stop listening"), and the microphone
  listener started, but nobody spoke into it.
- Microphone capture, the Ctrl + Alt hook, paste into other apps, the
  click-through glow window, dragging between edges, and whether the notch
  appears without stealing focus.
- System-audio (loopback) capture for live mode has never run; if it fails,
  live mode falls back to the microphone and shows a note.
- Smoothness of the native window resizing alongside the morph animation.
- Codex has been parsed against sample events but not run end to end.

## Conventions

- Rust: small modules, pure logic separated from OS calls so it can be unit
  tested on Linux. Comments explain why, in plain English.
- User-facing text: plain, short, actionable, no jargon. Errors say what to
  do next.
- Do not add dependencies lightly; size and idle cost matter.
- Settings are `#[serde(default)]`; new fields need a default in
  `Settings::default()` and handling in `TEXT_FIELDS` / `TOGGLES` in
  `main.js` and the settings form in `index.html`.
- Live mode records other people. Keep the consent note in the README and
  do not make live mode start automatically.
