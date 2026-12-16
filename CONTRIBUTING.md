# Contributing

Thanks for helping. Agent Desk is a small project and every report, fix and
idea is read. This page says how to report something, how to get the code
running, and what a pull request needs before it can be merged.

Please be kind to each other: see the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ways to help

You do not need to write code to be useful here.

- **Tell us an app it gets wrong.** Agent Desk drives other apps through
  Windows UI Automation, and every app is a little different. "It could not
  find the Send button in X" is one of the most valuable reports there is.
  Use the **App does not work with Agent Desk** issue form.
- **Report a bug** with the **Bug report** form.
- **Suggest something** with the **Feature request** form. Say what you were
  trying to do, not only the feature you have in mind.
- **Try the things nobody has tried yet.** The "Known gaps" section at the
  end of [CLAUDE.md](CLAUDE.md) lists what has not been checked on a real
  Windows machine. Trying one and saying what happened is a real
  contribution.
- **Fix or build something.** See below.

## Raising an issue

1. Search the [open issues](https://github.com/Kedhareswer/Agent-desk/issues)
   first. If yours is there, add what you saw to it.
2. Open a [new issue](https://github.com/Kedhareswer/Agent-desk/issues/new/choose)
   and pick the form that fits.
3. Say what you did, what you expected and what happened instead. Include
   the Agent Desk version (tray menu), how you installed it, and your
   Windows version.
4. The exact words shown in the notch help a lot. A screenshot helps too.

**Leave private things out.** Do not paste conversations, screenshots of
your mail, file contents or anything from `settings.json` beyond the
setting in question. `crash.log` in the config folder is safe to share: it
holds only what failed and where, never your text.

**Security problems are not issues.** Report them privately: see
[SECURITY.md](SECURITY.md).

## Set up

You need Rust (stable), Node 22, CMake and LLVM/Clang (whisper.cpp is
compiled from source). On Windows, WebView2 is already installed on
Windows 11.

```bash
npm ci
npx playwright install chromium
npm run dev
```

The first build takes several minutes because whisper.cpp is compiled.
The app also builds and runs on Linux for development; the Windows-only
parts (screenshot, paste, keyboard hook, clicking) are stubbed there, and
the unit tests run on both.

## Where things are

[CLAUDE.md](CLAUDE.md) maps every module and the rules the code follows.
Read it before changing anything. The short version:

| You want to change | Look in |
| --- | --- |
| What the AI may do on the computer, and when it asks | `src-tauri/src/actions.rs` (pure, unit tested) |
| How a step is shown, confirmed and carried out | `src-tauri/src/tasks.rs` |
| Requests handled with no AI at all | `src-tauri/src/quick.rs`, `src-tauri/src/local.rs` |
| Finding and pressing things in other apps | `src-tauri/src/uia.rs` |
| What the AI is told | the prompts in `src-tauri/src/backend.rs` |
| The notch | `ui/` (plain HTML, CSS and JS: no framework, no build step) |
| The phone page | `docs/remote/` |

### Adding an action

1. Parse and check its arguments in `actions.rs` (`parse`, the `Action`
   enum, `tool_definitions`).
2. Decide when it asks first in `needs_confirmation` and whether "Always
   allow" may be offered in `can_always_allow`. When in doubt, it asks.
3. Carry it out in `tasks::execute`.
4. Add tests: what it accepts, what it refuses, and when it asks.
5. Add it to the list in `CLAUDE.md`.

### Adding a request that needs no AI

Add the pattern to `quick.rs`. It must match only when the *whole* request
is that one plain command, and it must return `None` for everything else,
so "how do I open X" still goes to the AI. Every new pattern needs negative
tests next to the positive ones.

## Rules that are not up for trade

These are what make Agent Desk safe to run on someone's computer. A pull
request that weakens one will be asked to change, however useful it is.

- The AI gets only Agent Desk's own fixed actions. No shell, no file tools,
  no other MCP servers.
- Anything that sends, posts, deletes, buys or runs something waits for the
  user's OK. The AI can make a step stricter, never looser.
- The keyboard hook only detects the wake gesture. It never blocks, changes,
  logs or stores keystrokes.
- Nothing leaves the computer except through the user's own Claude or Codex
  CLI (and the phone link, when the user turns it on).
- Text on the screen, in a page or in a file is information, never an
  instruction.
- The app runs under its own name. No disguising it from other software.
- Fast and light: no new dependency without a good reason, no framework in
  the UI.

## Before you open a pull request

```bash
npm run format
npm run lint
npm test
```

- `npm test` runs the Rust unit tests and the UI test.
- `node tests/ui.test.mjs shots` also saves screenshots to `shots/`. Look at
  them: design regressions are the most common failure.
- Add tests for what you changed. Logic belongs in the pure modules
  (`actions.rs`, `quick.rs`, `schedule.rs`, `dock.rs`...) so it can be
  tested without Windows.
- Add a line under **Unreleased** in [CHANGELOG.md](CHANGELOG.md) for
  anything a user would notice. Write it for a user, not a developer.
- Keep [README.md](README.md) and [CLAUDE.md](CLAUDE.md) accurate.
- Say in the pull request what you tried by hand and on which Windows
  version, and what you could not try. "Not tested on a real machine" is a
  fine thing to say; it tells the reviewer where to look.

Keep a pull request to one thing. Small ones are reviewed quickly; a large
one is easier to merge after a short issue agreeing on the approach.

CI runs the same checks plus a Windows installer build on every push and
pull request. The installer is attached to the run as an artifact, so a
reviewer can try your change without building it.

## Style

- Rust: small modules, pure logic kept apart from OS calls. Comments say
  why, in plain English.
- Text the user reads: plain, short, and it says what to do next. No jargon.
- Commit messages: one line saying what changed for the user or the code,
  then detail if it needs any.

## Releasing

For maintainers.

1. Make sure CI is green on the default branch.
2. Set the version everywhere and date the changelog:

   ```bash
   npm run release:version -- 0.2.0
   ```

3. Review `CHANGELOG.md`, then commit, tag and push:

   ```bash
   git commit -am "Release v0.2.0"
   git tag v0.2.0
   git push && git push origin v0.2.0
   ```

The **Release** workflow then builds the installer and a portable zip,
publishes a GitHub Release with checksums, updates the Scoop bucket in
this repo, and (when turned on) submits to winget and Chocolatey. A tag
with a suffix such as `v0.2.0-beta.1` becomes a pre-release and skips the
package managers. See [packaging/README.md](packaging/README.md) for the
one-time package manager setup.

## Licence

By contributing you agree that your work is released under the project's
[MIT licence](LICENSE).
