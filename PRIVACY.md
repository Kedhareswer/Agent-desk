# Privacy policy

**Agent Desk for Windows.** Effective 1 January 2027. Applies to version 0.4.0
and later, until this page says otherwise.

Agent Desk is a free, open-source app published by
[Kedhareswer](https://github.com/Kedhareswer). It has no account and no
server of its own. **The developer does not collect, receive or sell your
data, and the app has no analytics, advertising or telemetry of its own.**

To do its job, the app keeps some data on your computer and sends some to
services you choose. This page lists both.

## What is sent to your AI provider

Requests go through the command-line tool you are signed in to: Claude Code
(Anthropic) or Codex (OpenAI), under your own account with them.

| Data | When |
| --- | --- |
| The words you typed or said (as text) | Every request the AI handles |
| The title of the window in front and its program name | With those requests |
| A screenshot of the monitor you are using | Only if you turn screenshots on. Off by default |
| What a step returns: names and text of items on screen, window and app names, and the contents of files, folders or the clipboard the AI reads for your task | Only if you let Agent Desk act on the computer. Off by default. PDF files are sent as page images |
| What the microphone and, if on, the computer's sound pick up, as text | Only while "Work with me" is on. This can include what other people say, so tell them and get their consent where the law asks for it |

Simple commands such as "open my downloads" are done on your computer
without the AI.

What the provider does with this data, and how long it keeps it, is set by
your agreement with it and your account settings:
[Anthropic](https://www.anthropic.com/legal/privacy),
[OpenAI](https://openai.com/policies/privacy-policy/).

## Your voice

Speech is turned into text on your computer. Recordings are held in memory
only while that happens; they are not saved or sent. The microphone is used
only while you hold the talk keys, or while hands-free or "Work with me" is
on. If you have answers read aloud, the app uses the voices that Windows and
WebView2 provide.

The keyboard hook only watches for the talk gesture and Escape pressed twice.
It does not record, log or change what you type.

## Other connections

| Service | Why | What it can see |
| --- | --- | --- |
| [Hugging Face](https://huggingface.co/privacy) | Downloads the speech model once | Your IP address and which model |
| [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) | Installed copies look for updates shortly after start and every six hours. You can turn this off in Settings | Your IP address and ordinary request details |
| [ntfy.sh](https://docs.ntfy.sh/privacy/), or a relay you choose | Carries phone link messages. Off by default | Your IP address, and the time and size of messages. The content is end-to-end encrypted, so the relay cannot read it |
| Websites and apps | You, or the AI on your request, open, search or fill them in. Searches use Google or YouTube | Whatever is opened, searched or entered there |

The app's window is drawn by Microsoft Edge WebView2, a Windows component
that may send Microsoft diagnostic data according to your Windows settings:
[WebView2 data and privacy](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy).

## What is kept on your computer

In `%APPDATA%\com.agentdesk.app`:

- **Settings**, saved commands and steps, and schedules.
- **Action log**: one line for each step taken on the computer, with its
  time, a short summary and a short result. The summary can include the start
  of typed text, a link or a button's name. It is never sent anywhere. You can
  turn it off in Settings. It starts a new file at about 2 MB and keeps one
  old one.
- **The request in progress**, so it can be offered again after a crash. It is
  deleted when the request ends. A Teams message about to be sent is kept the
  same way, and can stay until you dismiss it or another replaces it.
- **Crash log**: what failed and where, not what you said.
- **Phone link**: the relay addresses and linked phones. Each phone's key is
  encrypted for your Windows account.
- **Codex only**: the screenshot sent with a request, while Codex works on it.
  Versions after 0.4.0 delete it when the request ends. Version 0.4.0 keeps
  the last one (`screen.jpg`) until the next replaces it or you delete it.
- **The speech model** and the instructions given to the AI.

In `%LOCALAPPDATA%\com.agentdesk.app`: the last 40 questions and answers, and
WebView2's own files. Requests that read a file, a folder or the clipboard are
left out of that history.

Claude Code is run with its session history off. Codex can keep its own record
of conversations in its home folder (usually `%USERPROFILE%\.codex`).

A linked phone keeps its pairing details in the browser, with the key
encrypted by your pairing password.

## Your choices

- Screenshots, acting on the computer and the phone link are off until you
  turn them on, and can be turned off again in Settings at any time.
- **Clear** in the history removes the saved questions and answers.
- Unlinking a phone in Settings removes its key from the computer. **Unlink**
  on the phone removes it there.
- To delete everything Agent Desk keeps, quit it from the tray and delete the
  two folders above.
- To see or delete what your AI provider holds, use your account with it. The
  developer has no copy and cannot do this for you.

## Children

Agent Desk is not directed at children. The age rules of your AI provider
apply.

## Changes and contact

Changes to this policy are made on this page, and its
[history](https://github.com/Kedhareswer/Agent-desk/commits/HEAD/PRIVACY.md)
shows every version. Questions:
[open an issue](https://github.com/Kedhareswer/Agent-desk/issues) (issues are
public, so leave personal details out). Report security problems privately as
described in [SECURITY.md](SECURITY.md).
