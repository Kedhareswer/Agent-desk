// Overlay behaviour. All system work (keys, microphone, speech-to-text,
// screenshots, the AI process) happens in the Rust side; this file draws
// the notch and the answer panel.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const el = {
  shell: $("shell"), notch: $("notch"), content: $("content"), topLine: $("top-line"), label: $("label"), prompt: $("prompt"),
  stop: $("stop"), openSettings: $("open-settings"), openHistory: $("open-history"), close: $("close"),
  history: $("history"), historyList: $("history-list"), historyEmpty: $("history-empty"), historyClear: $("history-clear"),
  panel: $("panel"), notice: $("notice"), thread: $("thread"), actions: $("actions"),
  insert: $("insert"), copy: $("copy"), newChat: $("new-chat"), stat: $("stat"), speak: $("speak"), pin: $("pin"),
  historySearch: $("history-search"),
  setup: $("setup"), recover: $("recover"),
  settings: $("settings"), settingsMsg: $("settings-msg"), shortcutInput: $("shortcut-input"), settingsCancel: $("settings-cancel"), opacityOut: $("opacity-out"),
};

// Each state has a label and the colour the notch glows in.
const STATES = {
  idle: ["", "#8ab4ff"],
  listening: ["Listening", "#ffc18f"],
  transcribing: ["Transcribing", "#ff99a8"],
  preparing: ["Getting ready", "#ffeb85"],
  thinking: ["Thinking", "#c299ff"],
  answering: ["Answering", "#82ff9e"],
  done: ["Done", "#8ab4ff"],
  confirm: ["Needs your OK", "#ffd58a"],
  acting: ["Working on it", "#9fe3c4"],
  live: ["Working with you", "#7fe3ff"],
  handsfree: ["Hands-free", "#b8f28b"],
  error: ["Couldn't do that", "#ff8f8f"],
  interrupted: ["Stopped unexpectedly", "#ffd58a"],
};
const MODELS = { haiku: "Haiku", sonnet: "Sonnet", opus: "Opus" };
const TEXT_FIELDS = ["wake_mode", "shortcut", "live_shortcut", "hands_free_shortcut", "provider", "claude_model", "codex_model", "claude_path", "codex_path", "voice_model", "dock_edge", "phone_relay", "phone_page", "pointer_speed"];
const TOGGLES = ["include_screen", "hide_from_capture", "hide_on_blur", "autostart", "edge_glow", "live_system_audio", "auto_update", "actions_enabled", "independent", "speak_answers", "caption", "action_log", "phone_link"];
const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const HISTORY_KEY = "agent-desk.history";
const HISTORY_MAX = 40;

const state = {
  settings: null,
  context: { title: "", process: "", has_screen: false },
  phase: "idle",
  busy: false,
  turn: 0,
  early: [],           // answer events that arrived before their question was announced
  answer: "",          // text of the answer being streamed or last finished
  segment: "",         // the part of it after the last action, shown in answerNode
  answerNode: null,
  step: null,          // the one line that shows the step being done
  steps: 0,            // steps taken for this answer
  question: "",        // what was asked, for the history
  asking: 0,           // id of the action waiting for the user's OK
  choice: false,       // that wait is a list of apps or windows, not Allow
  draft: { allow: [], commands: [] }, // settings lists while editing
  schedules: [],
  editing: null,       // schedule being edited (id 0 = new)
  startFresh: false,   // the engine lost the conversation; clear before the next question
  lastActivity: Date.now(),
  lastEvent: 0,         // when the answer in progress last showed a sign of life
  askedAt: 0,
  live: false,         // "work with me" mode is on
  handsFree: false,    // hands-free is on: every sentence said is a request
  quiet: null,         // a live check-in whose answer is not shown yet
  tucked: false,       // the finished answer was put away; only the notch remains
  hover: false,        // the cursor is over the notch (told by the app: the window is click-through)
  pinned: false,       // the user asked to keep this answer open
};

/* ---------- notch ---------- */

function hexToRgba(hex, alpha) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

// Show a state in the notch. `top` is the small grey line above the label.
function setPhase(phase, top, label) {
  const [text, colour] = STATES[phase] || STATES.idle;
  state.phase = phase;
  el.notch.dataset.state = phase;
  el.shell.style.setProperty("--glow", colour);
  el.shell.style.setProperty("--glow-dim", hexToRgba(colour, 0.22));
  el.label.textContent = label || text;
  if (top !== undefined) el.topLine.textContent = top;
  el.stop.hidden = !state.busy;
  // Idle shows the text field; anything else shows the status label.
  setView(phase === "idle" ? "input" : "status");
}

const HANDS_FREE_HINT = "Say what to do. Say \u201cstop listening\u201d to end.";

// What the notch shows when nothing is in progress.
function rest(top) {
  if (state.live) setPhase("live", top ?? el.topLine.textContent);
  else if (state.handsFree) setPhase("handsfree", top ?? HANDS_FREE_HINT);
  else setPhase(state.answer.trim() ? "done" : "idle", top ?? contextLine());
}

function setView(view) {
  el.notch.dataset.view = view;
  if (view === "input") growPrompt();
}

function contextLine() {
  const c = state.context;
  if (!state.settings.include_screen || !c.has_screen) return "";
  const app = (c.process || "").replace(/\.exe$/i, "");
  return `Seeing ${c.title || app || "your screen"}`;
}

function modelName() {
  const s = state.settings;
  return s.provider === "codex" ? `Codex${s.codex_model ? " " + s.codex_model : ""}` : `Claude ${MODELS[s.claude_model] || s.claude_model}`;
}

function applyLook() {
  const s = state.settings;
  if (el.shell.dataset.edge !== s.dock_edge) {
    el.shell.dataset.edge = s.dock_edge;
    windowSize.w = windowSize.h = 0; // margins differ per edge: size afresh
    morph();
  }
  document.documentElement.style.setProperty("--alpha", s.opacity);
}

/* ---------- panel ---------- */

function refreshPanel() {
  const settingsOpen = !el.settings.hidden || !el.setup.hidden || !el.history.hidden;
  const hasThread = !state.tucked && [...el.thread.children].some((n) => !n.hidden && !n.classList.contains("current"));
  const hasAnswer = !state.tucked && !state.busy && state.answer.trim().length > 0;
  el.thread.hidden = !hasThread || settingsOpen;
  el.actions.hidden = !hasAnswer || settingsOpen;
  $("insert").hidden = !!state.messageDraft?.recipient || !!state.localResult;
  el.recover.hidden ||= settingsOpen;
  el.panel.hidden = el.thread.hidden && el.actions.hidden && el.notice.hidden && el.recover.hidden && !settingsOpen;
  el.notch.classList.toggle("settings-open", settingsOpen);
  el.openSettings.classList.toggle("active", !el.settings.hidden);
  el.openHistory.classList.toggle("active", !el.history.hidden);
  el.stop.hidden = !state.busy;
}

/* ---------- putting a finished answer away ---------- */

// A finished answer stays on screen long enough to read it (at least 10 s,
// longer for long answers), then the notch shrinks back and tucks away.
// The mouse over it keeps it open; so do typing, settings, the history, a
// step waiting for an OK, errors, notices and live mode.
let tuckTimer = 0;
const TUCK_MS = () => window.__tuckMs ?? readingMs(state.answer);
const AFTER_HOVER_MS = () => window.__tuckAfterHoverMs ?? 3000;
// About 4 words a second, between 10 and 40 seconds.
function readingMs(text) {
  const words = (text.match(/\S+/g) || []).length;
  return Math.min(40000, Math.max(10000, words * 250));
}

function canTuck() {
  const typing = document.activeElement === el.prompt && el.notch.dataset.view === "input";
  return state.phase === "done" && !state.busy && !state.live && !state.handsFree && !state.asking && !state.messageDraft && !typing && !state.pinned && !state.speaking &&
    el.settings.hidden && el.setup.hidden && el.history.hidden && el.notice.hidden;
}

function scheduleTuck(ms = TUCK_MS()) {
  clearTimeout(tuckTimer);
  tuckTimer = setTimeout(tuck, ms);
}

function tuck() {
  tuckTimer = 0;
  if (!canTuck()) return;
  if (hovered()) return void (tuckTimer = -1); // leaving it starts the clock again
  state.tucked = true;
  refreshPanel(); // the shape shrinks back to the notch...
  setTimeout(() => {
    if (!state.tucked || !canTuck()) return;
    if (hovered()) tuckTimer = -1; // the mouse came back: go once it leaves
    else invoke("hide"); // ...then goes
  }, 480);
}

function untuck() {
  clearTimeout(tuckTimer);
  tuckTimer = 0;
  if (!state.tucked) return;
  state.tucked = false;
  refreshPanel();
}

// The window is click-through, so it gets no hover of its own: the app
// says when the cursor is over the notch. Real hover counts too.
const hovered = () => state.hover || el.notch.matches(":hover");
function hoverStart() {
  if (tuckTimer > 0) {
    clearTimeout(tuckTimer);
    tuckTimer = -1;
  }
}
function hoverEnd() {
  if (tuckTimer === -1 && !hovered()) scheduleTuck(AFTER_HOVER_MS());
}
el.notch.addEventListener("mouseenter", hoverStart);
el.notch.addEventListener("mouseleave", hoverEnd);
listen("hover", ({ payload }) => {
  state.hover = payload;
  el.notch.classList.toggle("hover", payload);
  payload ? hoverStart() : hoverEnd();
  showCtrlHint();
});

function showNotice(text) {
  el.notice.textContent = text || "";
  el.notice.hidden = !text;
  if (text && text.startsWith("You switched windows")) pauseForSwitch(el.notice);
  refreshPanel();
}

// The write was refused because focus moved. The text stays put.
function pauseForSwitch(parent) {
  parent.querySelectorAll("[data-switch]").forEach((n) => n.remove());
  const back = document.createElement("button");
  back.type = "button";
  back.dataset.switch = "back";
  back.textContent = "Return to draft";
  back.addEventListener("click", () => {
    invoke("focus");
    document.querySelector(".draft-editor")?.focus();
    if (parent === el.notice) showNotice("");
    else parent.querySelectorAll("[data-switch]").forEach((n) => n.remove());
  });
  const copy = document.createElement("button");
  copy.type = "button";
  copy.dataset.switch = "copy";
  copy.textContent = "Copy";
  copy.addEventListener("click", async () => {
    await invoke("copy_text", { text: state.answer });
    copy.textContent = "Copied";
  });
  parent.append(back, copy);
}

function copyLabel(text) {
  const node = [...el.copy.childNodes].find((n) => n.nodeType === Node.TEXT_NODE);
  if (node) node.textContent = text;
}

function addMessage(kind, text) {
  const node = document.createElement("div");
  node.className = `msg ${kind}`;
  node.textContent = text;
  el.thread.appendChild(node);
  refreshPanel();
  el.thread.scrollTop = el.thread.scrollHeight;
  return node;
}

let renderQueued = false;
function renderAnswer() {
  if (renderQueued || !state.answerNode) return;
  renderQueued = true;
  requestAnimationFrame(() => {
    renderQueued = false;
    if (!state.answerNode) return;
    const stick = el.thread.scrollHeight - el.thread.scrollTop - el.thread.clientHeight < 40;
    const wasHidden = state.answerNode.hidden;
    const text = state.segment.trimStart();
    state.answerNode.hidden = !text;
    state.answerNode.innerHTML = window.renderMarkdown(text);
    if (wasHidden !== state.answerNode.hidden) refreshPanel(); // the notch grows now
    if (stick) el.thread.scrollTop = el.thread.scrollHeight;
  });
}

function clearThread() {
  el.thread.innerHTML = "";
  state.messageDraft = null;
  state.localResult = false;
  copyLabel("Copy");
  state.answer = "";
  state.segment = "";
  state.answerNode = null;
  state.step = null;
  state.steps = 0;
  state.privateTurn = false;
  state.asking = 0;
  state.startFresh = false;
  state.tucked = false;
  clearTimeout(tuckTimer);
  refreshPanel();
}

function growPrompt() {
  el.prompt.style.height = "auto";
  // While the field is hidden it measures as zero; leave the height alone then.
  const h = el.prompt.scrollHeight;
  el.prompt.style.height = h ? Math.min(h, 84) + "px" : "";
}

function flash(text) {
  const before = el.stat.textContent;
  el.stat.textContent = text;
  el.stat.classList.add("flash");
  setTimeout(() => {
    el.stat.classList.remove("flash");
    if (el.stat.textContent === text) el.stat.textContent = before;
  }, 1400);
}

/* ---------- asking ---------- */

// Put a new question on screen. The answer fills in as events arrive.
// A `quiet` turn is a live-mode check-in: nothing appears unless the AI
// actually has something to say.
function beginTurn(shown, quiet = false) {
  state.messageDraft = null;
  state.localResult = false;
  state.sequence = null;
  copyLabel("Copy");
  if (state.startFresh) clearThread();
  if (!quiet) showNotice("");
  if (!quiet) closeOverlays();
  if (!quiet && state.recovering) dismissRecovery(); // a new request replaces the old one
  untuck();
  // Only the latest question and answer are shown; the AI still remembers
  // the earlier ones. The question itself is in the notch's top line.
  // A live check-in keeps the last answer until it has something to say.
  const old = [...el.thread.children];
  if (!quiet) old.forEach((n) => n.remove());
  const before = { answer: state.answer, node: state.answerNode, old };
  const userNode = addMessage("user", shown);
  userNode.classList.add("current");
  state.answer = "";
  state.segment = "";
  state.mark = 0; // where the words since the last step begin
  state.passing = false;
  state.asking = 0;
  state.choice = false;
  state.step = null;
  state.steps = 0;
  state.privateTurn = false;
  state.question = shown;
  state.spoken = false;
  setPinned(false);
  stopSpeaking();
  state.answerNode = addMessage("ai", "");
  state.answerNode.hidden = true;
  state.askedAt = performance.now();
  state.lastEvent = state.askedAt;
  state.lastActivity = Date.now();
  state.busy = true;
  if (quiet) {
    userNode.hidden = true;
    state.quiet = { userNode, before };
    refreshPanel();
  } else {
    state.quiet = null;
    el.stat.textContent = "";
    setPhase("thinking", shown);
    refreshPanel();
  }
}

// In live mode the AI answers "." when it has nothing to add.
const nothingToSay = (text) => text.replace(/[.\s]/g, "") === "";

// The turn id is now known: accept its events, including any early ones.
function adoptTurn(turn) {
  state.turn = turn;
  state.context.has_screen = false; // sent with this question
  const waiting = state.early.splice(0);
  waiting.forEach((p) => ("status" in p ? onAction(p) : onAiEvent(p)));
}

/* ---------- actions on the computer ---------- */

// The steps the AI takes share one line under the answer. It shows the
// step being done and changes in place when the next one starts, so the
// answer is not pushed down by a list of finished steps. A risky step
// waits on that line for Allow. When the answer is done the line goes,
// unless the last step failed or was refused.
function onAction(p) {
  if (p.turn > state.turn || state.turn === Infinity) return void state.early.push(p);
  if (p.turn !== state.turn) return;
  let node = state.step;
  const fresh = !node || node.dataset.id !== String(p.id);
  if (!node) {
    node = document.createElement("div");
    node.className = "msg act";
    node.innerHTML = '<div class="act-line"><span class="act-dot"></span><span class="act-text"></span><span class="act-status"></span></div>';
    node.querySelector(".act-text").textContent = p.summary;
    el.thread.appendChild(node); // below the answer so far
    state.step = node;
  } else if (fresh) {
    swapStepText(node, p.summary);
  }
  // A turn that read the user's files or clipboard is not kept in the history.
  if (["read_file", "list_folder", "read_clipboard"].includes(p.kind)) state.privateTurn = true;
  if (fresh) {
    state.steps += 1;
    state.answerNode?.classList.remove("streaming"); // no typing cursor while a step runs
    // A few words said along with a step ("Now the colours") are only for
    // now: the next words replace them, so the answer is not a list of them.
    const said = state.answer.slice(state.mark).trim();
    state.passing = !!said && said.length <= 120 && !said.includes("\n");
    if (!state.passing) state.mark = state.answer.length;
    // Text after a step starts a new paragraph of the same answer.
    if (state.segment.trim() && !/\n\n$/.test(state.segment)) state.segment += "\n\n";
  }
  node.classList.remove("leaving");
  node.dataset.id = p.id;
  node.dataset.status = p.status;
  node.dataset.summary = p.summary;
  node.querySelector(".act-text").title = p.summary;
  node.querySelector(".act-status").textContent = state.steps > 1 ? `Step ${state.steps}` : "";
  node.querySelector(".act-detail")?.remove();
  node.querySelector(".act-buttons")?.remove();
  node.querySelector(".act-error")?.remove();
  if (p.status === "failed" && p.result) {
    const why = document.createElement("div");
    why.className = "act-error";
    why.textContent = p.result;
    node.appendChild(why);
  }
  if (p.status === "ask") {
    if (p.detail && p.detail !== p.summary) {
      const pre = document.createElement("pre");
      pre.className = "act-detail";
      pre.textContent = p.detail;
      node.appendChild(pre);
    }
    const buttons = document.createElement("div");
    buttons.className = "act-buttons";
    const choices = Array.isArray(p.choices) ? p.choices : [];
    state.choice = choices.length > 0;
    if (state.choice) {
      buttons.setAttribute("role", "group");
      buttons.setAttribute("aria-label", p.summary || "Choose");
      choices.forEach((label, i) => {
        const b = document.createElement("button");
        b.type = "button";
        b.dataset.choice = String(i);
        b.textContent = String(label);
        buttons.appendChild(b);
      });
    } else {
      buttons.innerHTML = `<button class="primary" data-decision="allow">Allow</button>${p.always === false ? "" : '<button data-decision="always">Always allow</button>'}<button data-decision="deny">Don't</button>`;
    }
    node.appendChild(buttons);
    state.asking = p.id;
    state.askedStepAt = performance.now();
    setPhase("confirm"); // the step itself is in the panel; the question stays on top
    if (state.choice) {
      // The notch is not focusable during voice, so take focus for this
      // decision. Escape then reaches Stop, and Tab reaches the choices.
      invoke("focus")
        .then(() => buttons.querySelector("button")?.focus())
        .catch(() => {});
    }
  } else {
    state.choice = false;
    if (state.asking === p.id) state.asking = 0;
    if (p.status === "running") setPhase("acting");
    else if (state.busy) setPhase("thinking");
    else {
      // A step with no answer in progress: nothing else will end it, so
      // go back to rest now instead of showing "Working on it" forever.
      settleSteps();
      rest();
      if (state.phase === "done") scheduleTuck();
    }
  }
  state.lastEvent = performance.now();
  refreshPanel();
  el.thread.scrollTop = el.thread.scrollHeight;
}

// The old step slides up and out, then the new one comes in from below.
// Timers, not animation events: those never fire with reduced motion.
function swapStepText(node, text) {
  const span = node.querySelector(".act-text");
  clearTimeout(node.swapTimer);
  span.classList.remove("in");
  span.classList.add("out");
  node.swapTimer = setTimeout(() => {
    span.textContent = text;
    span.classList.remove("out");
    void span.offsetWidth; // restart the animation
    span.classList.add("in");
  }, 140);
}

// The answer is finished: the step line goes, unless it shows a problem.
function settleSteps() {
  const node = state.step;
  if (!node) return;
  state.step = null;
  if (node.dataset.status === "failed" || node.dataset.status === "denied") return;
  node.classList.add("leaving");
  setTimeout(() => {
    node.remove();
    refreshPanel();
    morph();
  }, 260);
}

/* ---------- earlier answers ---------- */

// Finished answers are kept on this computer (the window's own storage) so
// they can be read again after the notch has tucked away or a new question
// replaced them. Storage can be unavailable; then there is just no history.
function loadHistory() {
  try {
    const list = JSON.parse(localStorage.getItem(HISTORY_KEY) || "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

function remember(question, answer, steps) {
  if (!answer.trim()) return;
  const list = loadHistory();
  list.unshift({ q: question, a: state.messageDraft ? answer : answer.trim(), at: Date.now(), steps });
  try {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(list.slice(0, HISTORY_MAX)));
  } catch {}
}

function when(at) {
  const d = new Date(at);
  const today = new Date().toDateString() === d.toDateString();
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return today ? time : `${d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${time}`;
}

function renderHistory() {
  const all = loadHistory();
  const words = el.historySearch.value.toLowerCase().split(/\s+/).filter(Boolean);
  const list = all.filter((item) => words.every((w) => `${item.q}
${item.a}`.toLowerCase().includes(w)));
  el.historyList.textContent = "";
  for (const item of list) {
    const row = document.createElement("div");
    row.className = "hist";
    const q = document.createElement("div");
    q.className = "hist-q";
    const text = document.createElement("span");
    text.textContent = item.q || "";
    const time = document.createElement("time");
    time.textContent = when(item.at);
    q.append(text, time);
    const a = document.createElement("div");
    a.className = "msg ai";
    a.innerHTML = window.renderMarkdown(String(item.a || "")); // escapes first
    row.append(q, a);
    if (item.steps) {
      const steps = document.createElement("div");
      steps.className = "hist-steps";
      steps.textContent = item.steps === 1 ? "1 step on your computer" : `${item.steps} steps on your computer`;
      row.append(steps);
    }
    const tools = document.createElement("div");
    tools.className = "hist-tools";
    const again = document.createElement("button");
    again.textContent = "Ask again";
    again.title = "Ask this question again now";
    again.addEventListener("click", () => {
      closeHistory();
      askText(item.q || "");
    });
    const copy = document.createElement("button");
    copy.textContent = "Copy";
    copy.addEventListener("click", async () => {
      await invoke("copy_text", { text: String(item.a || "") });
      copy.textContent = "Copied";
    });
    const edit = document.createElement("button");
    edit.textContent = "Edit request";
    edit.addEventListener("click", () => {
      closeHistory();
      el.prompt.value = item.q || "";
      growPrompt();
      focusPrompt();
    });
    tools.append(again, copy, edit);
    row.append(tools);
    el.historyList.append(row);
  }
  el.historyEmpty.hidden = list.length > 0;
  el.historyEmpty.textContent = all.length ? "Nothing matches." : "Nothing yet. Answers you get are kept here, on this computer, so you can read them again.";
  el.historyClear.hidden = all.length === 0;
  el.historySearch.hidden = all.length === 0;
}

async function openHistory() {
  closeOverlays();
  untuck();
  clearTimeout(tuckTimer);
  el.historySearch.value = "";
  renderHistory();
  el.history.hidden = false;
  el.historyList.scrollTop = 0;
  refreshPanel();
  await invoke("focus");
}

function closeHistory() {
  el.history.hidden = true;
  refreshPanel();
  if (state.phase === "done") scheduleTuck();
}

async function answerAction(id, decision) {
  if (state.step?.dataset.id === String(id)) state.step.querySelector(".act-buttons")?.remove();
  if (state.asking === id) state.asking = 0;
  await invoke("answer_action", { id, decision });
}

async function send() {
  if (state.busy || !el.settings.hidden) return;
  const text = el.prompt.value;
  el.prompt.value = "";
  growPrompt();
  await askText(text, state.settings.include_screen && state.context.has_screen);
}

// Ask a question in words (typed, retried or asked again from the history).
async function askText(text, withScreen = false) {
  if (state.busy) return;
  beginTurn(text || "Help with what's on my screen");
  state.turn = Infinity; // hold events until the id is known
  try {
    const turn = await invoke("ask", { prompt: text, withScreen });
    if (state.busy) adoptTurn(turn);
  } catch (err) {
    state.turn = 0;
    fail(String(err));
  }
}

function onAiEvent(payload) {
  if (payload.turn > state.turn || state.turn === Infinity) return void state.early.push(payload);
  if (payload.turn !== state.turn) return;
  state.lastEvent = performance.now();
  if (payload.kind === "draft") {
    showDraft(JSON.parse(payload.text));
  } else if (payload.kind === "delta" && state.messageDraft) {
    return;
  } else if (payload.kind === "local" && state.messageDraft) {
    showNotice(payload.text);
  } else if (payload.kind === "delta" || payload.kind === "local") {
    state.localResult = payload.kind === "local";
    if (state.passing) {
      state.passing = false;
      state.answer = state.answer.slice(0, state.mark);
      state.segment = state.answer;
    }
    state.answer += payload.text;
    state.segment += payload.text;
    if (state.quiet) {
      if (nothingToSay(state.answer)) return; // still nothing worth showing
      state.quiet.userNode.hidden = false;
      state.quiet.before.old.forEach((n) => n.remove());
      el.topLine.textContent = state.quiet.userNode.textContent;
      state.quiet = null;
      el.stat.textContent = "";
    }
    if (state.phase !== "answering") {
      setPhase("answering");
      state.answerNode?.classList.add("streaming");
    }
    renderAnswer();
  } else if (payload.kind === "done") {
    state.lastActivity = Date.now();
    state.busy = false;
    state.messageDraft?.ready?.();
    if (state.quiet) {
      // Nothing to add: remove the placeholders and keep the last answer.
      state.quiet.userNode.remove();
      state.answerNode?.remove();
      state.answer = state.quiet.before.answer;
      state.segment = state.answer;
      state.answerNode = state.quiet.before.node;
      state.quiet = null;
    } else {
      state.answerNode?.classList.remove("streaming");
      if (state.answerNode && !state.segment.trim()) state.answerNode.remove(); // ended on an action
      el.stat.textContent = `${payload.text === "local" ? "On device" : modelName()} · ${((performance.now() - state.askedAt) / 1000).toFixed(1)}s`;
      if (!state.privateTurn) remember(state.question, state.segment || state.answer, state.steps);
    }
    settleSteps();
    if (state.sequence) offerSaveSequence();
    rest();
    refreshPanel();
    showCtrlHint();
    morph(); // fit the window exactly now that it has stopped growing
    if (state.spoken && state.settings.speak_answers && !state.live && state.segment.trim()) {
      // The answer is drawn on the next frame, and what is drawn is read.
      const turn = state.turn;
      setTimeout(() => {
        if (state.turn === turn && !state.busy && !state.speaking) toggleSpeaking();
      }, 80);
    }
    if (state.phase === "done") scheduleTuck();
  } else if (payload.kind === "error" || payload.kind === "uncertain") {
    fail(payload.text, payload.kind !== "uncertain");
  }
}

function fail(message, retryable = true) {
  if (state.answerNode && !state.answer) state.answerNode.remove();
  state.answerNode?.classList.remove("streaming");
  state.quiet?.userNode.remove();
  state.quiet = null;
  state.answerNode = null;
  state.answer = ""; // a cut-off answer is not offered for Insert
  state.busy = false;
  state.startFresh = true;
  settleSteps();
  const node = addMessage("error", message);
  const question = state.question;
  if (question && !state.live && retryable) {
    const retry = document.createElement("button");
    retry.className = "retry";
    retry.textContent = "Try again";
    retry.addEventListener("click", () => askText(question));
    node.appendChild(retry);
  }
  setPhase("error");
  refreshPanel();
  morph();
}

/* ---------- out of the way: click-through ---------- */

// The notch is visible but lets the mouse through, as if it were not
// there: clicks, scrolling and dragging reach the app underneath. Only its
// controls take the mouse; while typing, or with Settings or the history
// open, the whole notch does; and holding Ctrl over the answer lets the
// user scroll or select it. The app switches the window as the cursor
// moves, from the rectangles sent here (window CSS pixels).
let regionsQueued = false;
let lastRegions = "";
function box(node) {
  if (!node || node.closest("[hidden]") || !node.getClientRects().length) return null;
  const r = node.getBoundingClientRect();
  if (r.width < 1 || r.height < 1) return null;
  return [Math.floor(r.left), Math.floor(r.top), Math.ceil(r.width), Math.ceil(r.height)];
}
function sendRegions() {
  if (regionsQueued) return;
  regionsQueued = true;
  requestAnimationFrame(() => {
    regionsQueued = false;
    showCtrlHint();
    const notch = box(el.notch);
    const whole = !el.settings.hidden || !el.setup.hidden || !el.history.hidden || el.notch.dataset.view === "input";
    const controls = whole
      ? [notch]
      : [...el.notch.querySelectorAll("button, #grip, a[href], .draft-editor, .msg.ai select")].map(box);
    const regions = {
      notch,
      controls: controls.filter(Boolean),
      with_ctrl: whole ? [] : [box(el.thread)].filter(Boolean),
    };
    const json = JSON.stringify(regions);
    if (json === lastRegions) return;
    lastRegions = json;
    invoke("set_hit_regions", { regions }).catch(() => (lastRegions = ""));
  });
}
// Layout also changes during animations; a cheap check catches the end.
setInterval(sendRegions, 400);

// A long answer can be scrolled with Ctrl held over it; say so, only when
// there is more to see.
const ctrlHint = document.createElement("span");
ctrlHint.id = "ctrl-hint";
ctrlHint.textContent = "Hold Ctrl to scroll";
ctrlHint.hidden = true;
el.stat.before(ctrlHint);
function showCtrlHint() {
  ctrlHint.hidden = !(el.thread.scrollHeight > el.thread.clientHeight + 4);
}

/* ---------- pin and read aloud ---------- */

// Pin keeps a finished answer on screen until the user unpins it or asks
// something new.
function setPinned(on) {
  state.pinned = on;
  el.pin.setAttribute("aria-pressed", String(on));
  el.pin.querySelector("span").textContent = on ? "Pinned" : "Pin";
  el.pin.setAttribute("aria-label", on ? "Unpin this answer" : "Keep this answer open");
  if (on) {
    clearTimeout(tuckTimer);
    tuckTimer = 0;
  } else if (state.phase === "done" && !state.busy) {
    scheduleTuck();
  }
}

// Read the answer aloud with Windows' own voices (on the device, nothing
// is sent anywhere). The notch stays open while it speaks.
const canSpeak = "speechSynthesis" in window;
el.speak.hidden = !canSpeak;
function answerText() {
  return [...el.thread.querySelectorAll(".msg.ai")].map((n) => n.textContent.trim()).filter(Boolean).join("\n\n");
}
// Hands-free must not hear the answer as a request, so the app is told while
// it is read, and for a moment after (the room still rings).
let toldSpeaking = false;
let quietTimer = 0;
function tellSpeaking(on) {
  clearTimeout(quietTimer);
  if (on === toldSpeaking) return;
  const tell = () => {
    toldSpeaking = on;
    invoke("speaking", { on }).catch(() => {});
  };
  if (on) tell();
  else quietTimer = setTimeout(tell, 500);
}
function stopSpeaking() {
  if (!canSpeak) return;
  tellSpeaking(false);
  state.speaking = false;
  speechSynthesis.cancel();
  el.speak.setAttribute("aria-pressed", "false");
  el.speak.querySelector("span").textContent = "Read";
}
function toggleSpeaking() {
  if (!canSpeak || state.busy) return;
  if (state.speaking) {
    stopSpeaking();
    if (state.phase === "done") scheduleTuck();
    return;
  }
  const text = answerText();
  if (!text) return;
  const say = new SpeechSynthesisUtterance(text);
  say.rate = 1.05;
  say.onend = say.onerror = () => {
    if (!state.speaking) return;
    stopSpeaking();
    if (state.phase === "done") scheduleTuck();
  };
  state.speaking = true;
  clearTimeout(tuckTimer);
  tuckTimer = 0;
  el.speak.setAttribute("aria-pressed", "true");
  el.speak.querySelector("span").textContent = "Stop";
  speechSynthesis.cancel();
  tellSpeaking(true);
  speechSynthesis.speak(say);
}

/* ---------- never stuck ---------- */

// An answer that shows no sign of life for this long (no text, no step) is
// stopped and said so, instead of the notch working forever. A step that
// waits for the user's OK has its own two-minute limit and is not counted.
const STALL_MS = () => window.__stallMs ?? 180000;
setInterval(() => {
  if (!state.busy || state.quiet || state.asking || state.turn === Infinity) return;
  if (performance.now() - (state.lastEvent || state.askedAt) < STALL_MS()) return;
  invoke("stop").catch(() => {});
  state.turn = -1; // late events from the stopped answer are ignored
  fail("No reply for a while, so Agent Desk stopped waiting. Ask again to try once more.");
}, 1000);

async function stop() {
  if (!state.busy) return;
  await invoke("stop");
  state.asking = 0;
  el.thread.querySelectorAll(".act-buttons").forEach((n) => n.remove());
  settleSteps();
  state.turn = -1;
  if (state.answerNode && !state.answer) state.answerNode.remove();
  state.answerNode?.classList.remove("streaming");
  state.busy = false;
  state.startFresh = true; // stopping ends the AI session
  state.quiet = null;
  morph();
  if (state.live) return void rest();
  setPhase("idle", contextLine());
  refreshPanel();
  focusPrompt();
}

async function newChat() {
  // In live mode this only clears what is on screen: the AI keeps what it
  // has heard so far.
  if (state.live) {
    clearThread();
    showNotice("");
    return void rest();
  }
  clearThread();
  state.busy = false;
  showNotice("");
  setPhase("idle", contextLine());
  await invoke("new_chat");
  focusPrompt();
}

function offerSaveSequence() {
  if (!state.sequence || document.getElementById("save-seq")) return;
  const row = document.createElement("div");
  row.id = "save-seq";
  row.className = "msg act";
  const input = document.createElement("input");
  input.placeholder = "Name these steps";
  input.setAttribute("aria-label", "Name these steps");
  const save = document.createElement("button");
  save.type = "button";
  save.textContent = "Save steps";
  save.addEventListener("click", async () => {
    save.disabled = true;
    try {
      state.settings = await invoke("save_sequence", { name: input.value, steps: state.sequence });
      state.sequence = null;
      row.remove();
      refreshPanel();
    } catch (err) {
      showNotice(String(err));
      save.disabled = false;
    }
  });
  row.append(input, save);
  el.thread.append(row);
  refreshPanel();
  morph();
}

function showDraft(draft) {
  state.messageDraft = draft;
  state.answer = state.segment = draft.body;
  copyLabel("Copy draft");
  const node = state.answerNode;
  node.hidden = false;
  const label = document.createElement("label");
  label.textContent = draft.recipient ? "Draft ready in Teams for " + draft.recipient : "Draft";
  const editor = document.createElement("textarea");
  editor.className = "draft-editor";
  editor.rows = 4;
  editor.value = draft.body;
  editor.addEventListener("pointerdown", () => invoke("focus"));
  label.append(editor);
  node.replaceChildren(label);
  editor.addEventListener("input", () => {
    state.answer = state.segment = editor.value;
    refreshPanel();
  });
  if (!draft.recipient) return;
  const status = document.createElement("div");
  status.setAttribute("role", "status");
  const windows = Array.isArray(draft.windows) ? draft.windows : [];
  const labels = Array.isArray(draft.labels) ? draft.labels : [];
  if (!windows.length) {
    status.textContent = "Open the intended Teams conversation and copy your draft.";
    node.append(status);
    return;
  }
  if (windows.length > 1) status.textContent = "Which " + draft.recipient + "?";
  const destination = document.createElement("select");
  destination.setAttribute("aria-label", windows.length > 1 ? "Which " + draft.recipient : "Teams conversation");
  windows.forEach((entry, i) => {
    const handle = entry[0];
    const title = entry[1];
    const option = new Option(labels[i] || title, String(handle));
    option.dataset.title = title;
    destination.add(option);
  });
  if (windows.length > 1) destination.selectedIndex = -1;
  const apply = document.createElement("button");
  apply.type = "button";
  apply.className = "small";
  const reset = () => {
    apply.dataset.send = "";
    apply.textContent = "Insert draft";
    apply.disabled = state.busy || !destination.value || !editor.value.trim();
    status.querySelectorAll("[data-switch]").forEach((n) => n.remove());
  };
  reset();
  if (draft.verified) {
    apply.dataset.send = "yes";
    apply.textContent = "Send to " + draft.recipient;
  }
  draft.ready = () => { apply.disabled = !destination.value || !editor.value.trim(); };
  destination.addEventListener("change", reset);
  editor.addEventListener("input", reset);
  apply.addEventListener("click", async () => {
    const send = apply.dataset.send === "yes";
    const chosen = destination.selectedOptions[0];
    apply.disabled = editor.disabled = destination.disabled = true;
    status.querySelectorAll("[data-switch]").forEach((n) => n.remove());
    try {
      status.textContent = await invoke("teams_draft", {
        turn: state.turn, recipient: draft.recipient, window: Number(destination.value),
        title: chosen?.dataset.title || chosen?.textContent || "", body: editor.value, send
      });
      if (!send) {
        apply.dataset.send = "yes";
        apply.textContent = "Send to " + draft.recipient;
        apply.disabled = false;
      }
    } catch (err) {
      const message = String(err);
      status.textContent = message;
      if (message.startsWith("You switched windows")) {
        apply.dataset.send = "";
        apply.textContent = "Insert draft";
        apply.disabled = !destination.value || !editor.value.trim();
        pauseForSwitch(status);
      } else if (!send) reset();
    } finally {
      editor.disabled = destination.disabled = false;
      morph();
    }
  });
  node.append(status, destination, apply);
}

async function insertAnswer() {
  if (state.busy || state.messageDraft?.recipient || state.localResult || !state.answer.trim()) return;
  try {
    await invoke("insert_text", { text: state.messageDraft ? state.answer : state.answer.trim() });
  } catch (err) {
    showNotice(String(err));
  }
}

async function copyAnswer() {
  if (!state.answer.trim()) return;
  await invoke("copy_text", { text: state.messageDraft ? state.answer : state.answer.trim() });
  flash("Copied");
}

// Switch the notch to its text field and take keyboard focus.
async function focusPrompt() {
  if (state.busy && !state.quiet) return;
  if (state.phase !== "idle") setPhase("idle", contextLine());
  await invoke("focus");
  el.prompt.focus();
}

/* ---------- settings ---------- */

async function saveSettings(next) {
  const before = state.settings;
  const result = await invoke("save_settings", { settings: next });
  state.settings = result.settings;
  const engineChanged = before.provider !== next.provider || before.claude_model !== next.claude_model || before.codex_model !== next.codex_model;
  if (engineChanged && el.thread.children.length) state.startFresh = true;
  applyLook();
  checkStatus();
  return result.warning;
}

async function checkStatus() {
  const st = await invoke("status");
  showNotice(st.cli_found ? "" : st.detail + " Local app commands and exact drafts are available.");
  for (const opt of el.settings.elements.wake_mode.options) {
    if (opt.value !== "shortcut") opt.disabled = !st.hook_supported;
  }
}

async function openSettings() {
  el.history.hidden = true;
  const f = el.settings.elements;
  const s = state.settings;
  for (const name of TEXT_FIELDS) f[name].value = s[name];
  f.keep_warm_minutes.value = String(s.keep_warm_minutes);
  if (!f.keep_warm_minutes.value) f.keep_warm_minutes.value = "5";
  if (!f.pointer_speed.value) f.pointer_speed.value = "normal";
  f.opacity.value = s.opacity;
  showOpacity();
  for (const name of TOGGLES) f[name].checked = Boolean(s[name]);
  state.draft = { allow: [...(s.always_allow || [])], commands: (s.commands || []).map((c) => ({ ...c })), profiles: { ...(s.browser_profiles || {}) }, sequences: (s.sequences || []).map((seq) => ({ ...seq, inputs: { ...(seq.inputs || {}) } })) };
  renderAllowed();
  renderProfiles();
  renderCommands();
  renderSequences();
  closeScheduleEditor();
  loadSchedules();
  closePhonePair();
  loadPhones();
  el.settingsMsg.hidden = true;
  el.settings.hidden = false;
  showProviderFields();
  refreshPanel();
  await invoke("focus");
}

function closeSettings() {
  el.settings.hidden = true;
  // Undo an unsaved transparency preview.
  applyLook();
  refreshPanel();
}

function showProviderFields() {
  const provider = el.settings.elements.provider.value;
  el.settings.querySelectorAll("[data-for]").forEach((n) => (n.hidden = n.dataset.for !== provider));
}

function showOpacity() {
  const v = Number(el.settings.elements.opacity.value);
  el.opacityOut.textContent = `${Math.round((1 - v) * 100)}% see-through`;
  document.documentElement.style.setProperty("--alpha", v); // live preview
}

// Turn a key press into an accelerator such as "Ctrl+Alt+Space".
function acceleratorFrom(e) {
  const mods = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  const code = e.code;
  let key = null;
  if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
  else if (/^Digit\d$/.test(code)) key = code.slice(5);
  else if (/^F\d{1,2}$/.test(code)) key = code;
  else if (/^Arrow/.test(code)) key = code.slice(5);
  else if (["Space", "Tab", "Backquote", "Minus", "Equal", "Comma", "Period", "Slash", "Semicolon", "Home", "End", "PageUp", "PageDown", "Insert"].includes(code)) key = code;
  if (!key || mods.length === 0) return null;
  return [...mods, key].join("+");
}

/* ---------- first-run setup ---------- */

// The setup screen asks the app (and through it the CLIs) for the facts:
// is the tool installed, who is signed in, which models, which speech
// models are downloaded. Nothing is saved until "Start using Agent Desk".
const setup = { info: null, models: {}, provider: "claude", modelPick: {}, page: 0 };

/* ---------- after a crash ---------- */

// If the app closed in the middle of a request, it offers to continue it
// once it is running again. It asks rather than redoing it, because some
// steps (opening a page, typing) may already have happened.
async function offerRecovery() {
  const r = await invoke("take_recovery").catch(() => null);
  if (!r) return;
  state.recovering = r.prompt;
  const mins = Math.round(r.seconds_ago / 60);
  const when = mins < 1 ? "just now" : mins === 1 ? "a minute ago" : `${mins} minutes ago`;
  $("recover-go").hidden = !!r.check_before_retry || !!r.send_check;
  $("recover-text").textContent = r.send_check
    ? `A message to ${r.recipient || "that person"} may have been sent. Check the conversation. It will not be sent again automatically.`
    : r.check_before_retry
      ? "A desktop step may already have happened. Check its destination before starting a new request."
      : `Agent Desk closed unexpectedly ${when} while working on this. Continue where it left off?`;
  el.recover.hidden = false;
  setPhase("interrupted", r.prompt);
  refreshPanel();
}

function hideRecovery() {
  state.recovering = null;
  el.recover.hidden = true;
  refreshPanel();
}

function dismissRecovery() {
  hideRecovery();
  invoke("dismiss_recovery");
}

async function resumeTask() {
  const prompt = state.recovering;
  if (!prompt) return;
  hideRecovery();
  beginTurn(prompt);
  state.turn = Infinity; // hold events until the id is known
  try {
    adoptTurn(await invoke("resume_task"));
  } catch (err) {
    state.turn = 0;
    fail(String(err));
  }
}

$("recover-go").addEventListener("click", resumeTask);
$("recover-no").addEventListener("click", () => {
  dismissRecovery();
  rest();
  invoke("hide");
});

function closeOverlays() {
  if (!el.history.hidden) closeHistory();
  if (!el.settings.hidden) closeSettings();
  if (!el.setup.hidden) closeSetup();
}

async function openSetup() {
  el.history.hidden = true;
  if (!el.settings.hidden) closeSettings();
  const s = state.settings;
  setup.provider = s.provider;
  setup.modelPick = { claude: s.claude_model, codex: s.codex_model };
  setup.page = 0;
  $("setup-provider").value = s.provider;
  $("setup-actions").checked = s.actions_enabled;
  $("setup-independent").checked = Boolean(s.independent);
  $("setup-screen").checked = s.include_screen;
  $("setup-autostart").checked = s.autostart;
  $("setup-msg").hidden = true;
  showAccountField();
  el.setup.hidden = false;
  showSetupPage();
  refreshPanel();
  await invoke("focus");
  checkSetup();
}

function showSetupPage() {
  const titles = ["Welcome to Agent Desk", "Set up voice", "Choose what Agent Desk can do"];
  const intros = [
    "Use voice, type a request, or ask it to carry out a task on your computer. Set up the parts you want; you can change them later in Settings.",
    "Voice is optional. Choose a speech model and download it once; typed requests work without a download.",
    "Review what Agent Desk can access, then finish setup. You can change these choices later in Settings."
  ];
  el.setup.querySelectorAll("[data-setup-page]").forEach((page) => {
    page.hidden = Number(page.dataset.setupPage) !== setup.page;
  });
  $("setup-progress").textContent = `Step ${setup.page + 1} of 3`;
  $("setup-title").textContent = titles[setup.page];
  $("setup-intro").textContent = intros[setup.page];
  $("setup-title").focus({ preventScroll: true });
  $("setup-back").hidden = setup.page === 0;
  $("setup-next").hidden = setup.page === 2;
  $("setup-done").hidden = setup.page !== 2;
  $("setup-later").textContent = setup.page === 0 ? "Later" : "Skip setup";
  $("setup-msg").hidden = true;
  $("setup-done").textContent = setup.info?.[setup.provider]?.signed_in ? "Finish setup" : "Finish without AI";
}

function closeSetup() {
  el.setup.hidden = true;
  refreshPanel();
}

function showAccountField() {
  const s = state.settings;
  const codex = setup.provider === "codex";
  $("setup-account").value = codex ? s.codex_home : s.claude_config_dir;
  $("setup-account").placeholder = codex ? "Your usual Codex sign-in (~/.codex)" : "Your usual Claude sign-in (~/.claude)";
}

function setCheck(id, ok, title, detail) {
  const row = $(id);
  row.dataset.ok = ok;
  row.querySelector("b").textContent = title;
  row.querySelector("small").textContent = detail || "";
}

async function checkSetup() {
  $("setup-checking").textContent = "Checking…";
  setCheck("check-cli", "wait", "Command-line tool", "Looking for it…");
  setCheck("check-account", "wait", "Signed in", "Asking the tool…");
  try {
    setup.info = await invoke("setup_info");
  } catch (err) {
    setup.info = null;
    $("setup-checking").textContent = String(err);
    return;
  }
  $("setup-checking").textContent = "";
  renderSetupChecks();
  renderSpeech();
  loadModels(setup.provider);
}

function renderSetupChecks() {
  if (!setup.info) return;
  const cli = setup.info[setup.provider];
  const name = setup.provider === "codex" ? "Codex CLI" : "Claude Code";
  const version = (cli.version || "").replace(/\(.*?\)/g, "").replace(/^codex-cli\s*/i, "").trim();
  if (cli.found) setCheck("check-cli", "yes", `${name} ${version}`.trim(), cli.path);
  else setCheck("check-cli", "no", `${name} is not installed`, cli.problem);
  if (!cli.found) setCheck("check-account", "no", "Signed in", "Install it first.");
  else if (cli.signed_in) {
    const plan = cli.plan ? ` · ${cli.plan} plan` : "";
    setCheck("check-account", "yes", `Signed in${cli.account ? " as " + cli.account : ""}${plan}`, `Sign-in kept in ${cli.config_dir}`);
  } else setCheck("check-account", "no", "Not signed in", `Copy the sign-in command, run it in a terminal, then press Check again.`);
  $("copy-signin").hidden = !cli.found || cli.signed_in;
  $("copy-signin").dataset.command = cli.sign_in_command;
  if (!cli.found) $("check-cli").querySelector("small").textContent = `${cli.problem} Install ${name} from its publisher, then check again. You can still finish setup without AI.`;
  $("setup-done").textContent = cli.signed_in ? "Finish setup" : "Finish without AI";
}

async function loadModels(provider) {
  const select = $("setup-model");
  if (!setup.models[provider]) {
    select.innerHTML = "<option>Loading models from the CLI…</option>";
    select.disabled = true;
    try { setup.models[provider] = await invoke("list_models", { provider }); } catch { setup.models[provider] = []; }
    select.disabled = false;
  }
  if (provider !== setup.provider) return;
  const list = setup.models[provider];
  select.innerHTML = "";
  if (provider === "codex") select.add(new Option("Your Codex default", ""));
  for (const m of list) select.add(new Option(m.name, m.id));
  select.value = setup.modelPick[provider] ?? "";
  if (select.selectedIndex < 0) select.selectedIndex = 0;
  showModelDesc();
}

function showModelDesc() {
  const id = $("setup-model").value;
  const m = (setup.models[setup.provider] || []).find((x) => x.id === id);
  $("model-desc").textContent = m ? m.description : id ? "" : "Whatever your Codex CLI is set to use.";
}

function renderSpeech() {
  const box = $("speech-list");
  box.innerHTML = "";
  const current = setup.voicePick || state.settings.voice_model;
  for (const m of setup.info?.speech || []) {
    const row = document.createElement("label");
    row.className = "speech-row";
    row.dataset.model = m.id;
    const radio = Object.assign(document.createElement("input"), { type: "radio", name: "setup-voice", value: m.id, checked: m.id === current });
    radio.addEventListener("change", () => (setup.voicePick = m.id));
    const text = document.createElement("div");
    text.innerHTML = `<div></div><div class="bar" hidden><i></i></div>`;
    text.firstChild.textContent = `${m.label} · ${m.size_mb} MB`;
    const stateBox = document.createElement("div");
    stateBox.className = "state";
    row.append(radio, text, stateBox);
    box.appendChild(row);
    const downloading = setup.info.downloading === m.id;
    setSpeechState(m.id, m.downloaded ? "done" : downloading ? setup.info.download_pct : m.partial ? `paused:${m.partial}` : "none");
  }
}

// One speech model row: downloaded, downloading (a number), paused, or not yet.
function setSpeechState(id, st) {
  const row = $("speech-list").querySelector(`[data-model="${id}"]`);
  if (!row) return;
  const box = row.querySelector(".state");
  const bar = row.querySelector(".bar");
  box.className = "state";
  box.innerHTML = "";
  bar.hidden = true;
  if (st === "done") {
    box.textContent = "Downloaded";
    box.classList.add("ok");
  } else if (typeof st === "number") {
    box.textContent = `Downloading ${st}%`;
    bar.hidden = false;
    bar.firstChild.style.width = st + "%";
  } else {
    const pct = String(st).startsWith("paused:") ? Number(String(st).slice(7)) : 0;
    const b = Object.assign(document.createElement("button"), { type: "button", className: "small", textContent: pct ? `Resume (${pct}%)` : "Download" });
    b.addEventListener("click", async (e) => {
      e.preventDefault();
      try {
        await invoke("download_speech", { model: id });
        setSpeechState(id, pct);
      } catch (err) {
        box.textContent = String(err);
      }
    });
    box.appendChild(b);
  }
}

async function finishSetup(save) {
  const next = { ...state.settings, setup_done: save };
  if (save) {
    next.provider = setup.provider;
    const model = $("setup-model").value;
    if (setup.provider === "codex") {
      next.codex_model = model;
      next.codex_home = $("setup-account").value.trim();
    } else {
      if (model) next.claude_model = model;
      next.claude_config_dir = $("setup-account").value.trim();
    }
    next.voice_model = setup.voicePick || next.voice_model;
    next.actions_enabled = $("setup-actions").checked;
    next.independent = $("setup-independent").checked;
    next.include_screen = $("setup-screen").checked;
    next.autostart = $("setup-autostart").checked;
  }
  try {
    const warning = await saveSettings(next);
    if (warning) {
      $("setup-msg").textContent = warning;
      $("setup-msg").hidden = false;
      return;
    }
    closeSetup();
    focusPrompt();
  } catch (err) {
    $("setup-msg").textContent = String(err);
    $("setup-msg").hidden = false;
  }
}

/* ---------- actions and schedules in settings ---------- */

function describeAllow(key) {
  const names = { press_keys: "Pressing keys", type_text: "Typing with Enter", schedule_task: "Adding schedules", open_url: "Opening links", open_app: "Opening apps" };
  if (key.startsWith("run_command:")) return `Running “${key.slice(12)}”`;
  return names[key] || key;
}

function renderAllowed() {
  const box = $("allowed-list");
  box.innerHTML = "";
  if (!state.draft.allow.length) return void (box.textContent = state.settings.independent ? "Nothing yet." : "Nothing yet. Every risky step asks first.");
  state.draft.allow.forEach((key, i) => {
    const chip = document.createElement("span");
    chip.className = "chip";
    chip.textContent = describeAllow(key);
    const x = document.createElement("button");
    x.type = "button";
    x.title = "Ask first again";
    x.setAttribute("aria-label", `Ask again before ${describeAllow(key)}`);
    x.textContent = "×";
    x.addEventListener("click", () => { state.draft.allow.splice(i, 1); renderAllowed(); });
    chip.appendChild(x);
    box.appendChild(chip);
  });
}

function renderProfiles() {
  const box = $("profiles-list");
  box.innerHTML = "";
  const entries = Object.entries(state.draft.profiles);
  if (!entries.length) return void (box.textContent = "None yet. You are asked once per browser when it matters.");
  for (const [browser, profile] of entries) {
    const chip = document.createElement("span");
    chip.className = "chip";
    chip.textContent = `${browser[0].toUpperCase()}${browser.slice(1)}: ${profile}`;
    const x = Object.assign(document.createElement("button"), { type: "button", title: "Ask again next time", textContent: "\u00d7" });
    x.setAttribute("aria-label", `Forget the ${browser} profile`);
    x.addEventListener("click", () => { delete state.draft.profiles[browser]; renderProfiles(); });
    chip.appendChild(x);
    box.appendChild(chip);
  }
}

function renderSequences() {
  const box = $("sequences-list");
  if (!box) return;
  box.textContent = "";
  const list = state.draft.sequences || [];
  if (!list.length) {
    box.textContent = "None yet. After a plan finishes, Save steps keeps it here.";
    return;
  }
  for (const seq of list) {
    const row = document.createElement("div");
    row.className = "seq-row";
    const title = document.createElement("div");
    title.className = "what";
    title.textContent = seq.name;
    const fields = document.createElement("div");
    fields.className = "seq-fields";
    for (const key of ["app", "recipient", "text"]) {
      if (!(key in (seq.inputs || {}))) continue;
      const input = document.createElement("input");
      input.value = seq.inputs[key];
      input.setAttribute("aria-label", `${seq.name} ${key}`);
      input.addEventListener("input", () => (seq.inputs[key] = input.value));
      fields.append(input);
    }
    const run = document.createElement("button");
    run.type = "button";
    run.textContent = "Run";
    run.addEventListener("click", () => invoke("run_sequence", { sequence: seq }).catch((err) => showNotice(String(err))));
    const del = document.createElement("button");
    del.type = "button";
    del.textContent = "Remove";
    del.addEventListener("click", () => {
      state.draft.sequences = state.draft.sequences.filter((s) => s !== seq);
      renderSequences();
    });
    row.append(title, fields, run, del);
    box.append(row);
  }
}

function renderCommands() {
  const box = $("commands-list");
  box.innerHTML = "";
  state.draft.commands.forEach((c, i) => {
    const row = document.createElement("div");
    row.className = "cmd-row";
    const name = Object.assign(document.createElement("input"), { placeholder: "Name, e.g. Build site", value: c.name });
    const cmd = Object.assign(document.createElement("input"), { placeholder: "Command, e.g. npm run build", value: c.command });
    name.className = "cmd-name";
    cmd.className = "cmd-command";
    name.addEventListener("input", () => (c.name = name.value));
    cmd.addEventListener("input", () => (c.command = cmd.value));
    const del = Object.assign(document.createElement("button"), { type: "button", textContent: "Remove" });
    del.addEventListener("click", () => { state.draft.commands.splice(i, 1); renderCommands(); });
    row.append(name, cmd, del);
    box.appendChild(row);
  });
}

async function loadSchedules() {
  try { state.schedules = await invoke("list_schedules"); } catch { state.schedules = []; }
  renderSchedules();
}

function renderSchedules() {
  const box = $("schedule-list");
  box.innerHTML = "";
  for (const s of state.schedules) {
    const finished = s.when.kind === "once" && s.last_run != null;
    const row = document.createElement("div");
    row.className = "sched-row" + (s.paused ? " paused" : "") + (finished ? " finished" : "");
    row.dataset.id = s.id;
    const what = Object.assign(document.createElement("div"), { className: "what", textContent: s.name || s.prompt, title: s.prompt });
    const status = s.paused ? "Paused" : finished ? `Ran ${s.last}` : s.next ? `Next: ${s.next}` : "";
    const when = Object.assign(document.createElement("div"), { className: "when", textContent: [s.describe, status].filter(Boolean).join(" · ") });
    const tools = Object.assign(document.createElement("div"), { className: "tools" });
    const button = (label, fn) => {
      const b = Object.assign(document.createElement("button"), { type: "button", textContent: label });
      b.addEventListener("click", fn);
      tools.appendChild(b);
    };
    button("Run now", () => invoke("run_schedule_now", { id: s.id }).catch((e) => scheduleMsg(String(e))));
    if (!finished) button(s.paused ? "Resume" : "Pause", () => updateSchedule({ ...s, paused: !s.paused }));
    button("Edit", () => openScheduleEditor(s));
    button("Delete", async () => { state.schedules = await invoke("delete_schedule", { id: s.id }); renderSchedules(); });
    row.append(what, when, tools);
    box.appendChild(row);
  }
}

async function updateSchedule(s) {
  const { describe, next, last, ...plain } = s;
  try {
    state.schedules = await invoke("save_schedule", { schedule: plain });
    renderSchedules();
    return true;
  } catch (err) {
    scheduleMsg(String(err));
    return false;
  }
}

function scheduleMsg(text) {
  const m = $("sched-msg");
  m.textContent = text || "";
  m.hidden = !text;
  if (text) $("schedule-editor").hidden = false;
}

function today() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function openScheduleEditor(s) {
  state.editing = s || { id: 0, name: "", prompt: "", paused: false, when: { kind: "repeat", time: "09:00", days: [] } };
  const w = state.editing.when;
  $("sched-prompt").value = state.editing.prompt;
  $("sched-name").value = state.editing.name;
  $("sched-time").value = w.time;
  $("sched-date").value = w.kind === "once" ? w.date : today();
  const days = w.days || [];
  $("sched-repeat").value = w.kind === "once" ? "once" : !days.length ? "daily" : days.join() === "0,1,2,3,4" ? "weekdays" : days.join() === "5,6" ? "weekends" : "custom";
  $("sched-days").innerHTML = DAYS.map((d, i) => `<label><input type="checkbox" value="${i}"${days.includes(i) ? " checked" : ""}>${d}</label>`).join("");
  showRepeatFields();
  scheduleMsg("");
  $("schedule-editor").hidden = false;
  $("add-schedule").hidden = true;
  $("sched-prompt").focus();
}

function closeScheduleEditor() {
  state.editing = null;
  $("schedule-editor").hidden = true;
  $("add-schedule").hidden = false;
}

function showRepeatFields() {
  const r = $("sched-repeat").value;
  $("sched-days").hidden = r !== "custom";
  $("sched-date-label").hidden = r !== "once";
}

async function saveScheduleEditor() {
  const r = $("sched-repeat").value;
  const time = $("sched-time").value;
  const days = { daily: [], weekdays: [0, 1, 2, 3, 4], weekends: [5, 6] }[r] ?? [...$("sched-days").querySelectorAll("input:checked")].map((i) => Number(i.value));
  if (r === "custom" && !days.length) return scheduleMsg("Pick at least one day.");
  const when = r === "once" ? { kind: "once", date: $("sched-date").value, time } : { kind: "repeat", time, days };
  const next = { ...state.editing, name: $("sched-name").value.trim(), prompt: $("sched-prompt").value.trim(), when };
  if (await updateSchedule(next)) closeScheduleEditor();
}

/* ---------- wiring ---------- */

el.prompt.addEventListener("input", growPrompt);
el.stop.addEventListener("click", stop);
el.close.addEventListener("click", () => {
  stopSpeaking();
  invoke("hide");
});
el.newChat.addEventListener("click", newChat);
el.speak.addEventListener("click", toggleSpeaking);
el.pin.addEventListener("click", () => setPinned(!state.pinned));
el.historySearch.addEventListener("input", renderHistory);
el.insert.addEventListener("click", insertAnswer);
el.copy.addEventListener("click", copyAnswer);
el.openSettings.addEventListener("click", () => (el.settings.hidden ? openSettings() : closeSettings()));
el.openHistory.addEventListener("click", () => (el.history.hidden ? openHistory() : closeHistory()));
el.historyClear.addEventListener("click", () => {
  try {
    localStorage.removeItem(HISTORY_KEY);
  } catch {}
  renderHistory();
  morph();
});
el.settingsCancel.addEventListener("click", closeSettings);
$("open-setup").addEventListener("click", openSetup);
$("setup-provider").addEventListener("change", (e) => {
  setup.modelPick[setup.provider] = $("setup-model").value;
  setup.provider = e.target.value;
  showAccountField();
  renderSetupChecks();
  loadModels(setup.provider);
});
$("setup-model").addEventListener("change", () => {
  setup.modelPick[setup.provider] = $("setup-model").value;
  showModelDesc();
});
$("setup-check").addEventListener("click", () => {
  // A changed account folder only counts once saved, so save it first.
  const key = setup.provider === "codex" ? "codex_home" : "claude_config_dir";
  const value = $("setup-account").value.trim();
  if (value !== state.settings[key]) saveSettings({ ...state.settings, [key]: value }).then(checkSetup);
  else checkSetup();
});
$("copy-signin").addEventListener("click", async () => {
  await invoke("copy_text", { text: $("copy-signin").dataset.command || "" });
  $("setup-checking").textContent = "Sign-in command copied. Paste it into a terminal.";
});
$("setup-done").addEventListener("click", () => finishSetup(true));
$("setup-later").addEventListener("click", () => finishSetup(false));
$("setup-next").addEventListener("click", () => { setup.page = Math.min(2, setup.page + 1); showSetupPage(); });
$("setup-back").addEventListener("click", () => { setup.page = Math.max(0, setup.page - 1); showSetupPage(); });
el.settings.elements.provider.addEventListener("change", showProviderFields);
el.settings.elements.opacity.addEventListener("input", showOpacity);
$("open-log").addEventListener("click", async () => {
  $("log-msg").textContent = "";
  try {
    await invoke("open_action_log");
  } catch (err) {
    $("log-msg").textContent = String(err);
  }
});

$("add-command").addEventListener("click", () => {
  state.draft.commands.push({ name: "", command: "" });
  renderCommands();
  $("commands-list").querySelector(".cmd-row:last-child .cmd-name").focus();
});
$("add-schedule").addEventListener("click", () => openScheduleEditor(null));
$("sched-cancel").addEventListener("click", closeScheduleEditor);
$("sched-save").addEventListener("click", saveScheduleEditor);
$("sched-repeat").addEventListener("change", showRepeatFields);
// Enter in the schedule editor must not save the whole settings form.
$("schedule-editor").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.target.tagName !== "TEXTAREA") e.preventDefault();
});
$("commands-list").addEventListener("keydown", (e) => e.key === "Enter" && e.preventDefault());

// Allow / Always allow / Don't on an action.
el.thread.addEventListener("click", (e) => {
  const b = e.target.closest(".act-buttons button");
  if (!b) return;
  if (b.dataset.choice != null) {
    b.closest(".act-buttons").querySelectorAll("button").forEach((n) => (n.disabled = true));
    invoke("pick_local", { index: Number(b.dataset.choice) }).catch((err) => showNotice(String(err)));
    return;
  }
  answerAction(Number(b.closest(".msg.act").dataset.id), b.dataset.decision);
});

// Clicking the notch's status line switches to typing.
$("row").addEventListener("click", (e) => {
  if (e.target.closest("button")) return;
  if (el.notch.dataset.view === "status" || document.activeElement !== el.prompt) focusPrompt();
});

// Copy buttons on code blocks.
el.thread.addEventListener("click", async (e) => {
  const b = e.target.closest(".copy-code");
  if (!b) return;
  await invoke("copy_text", { text: b.closest(".code").querySelector("pre").textContent });
  flash("Code copied");
});

for (const input of el.settings.querySelectorAll("input.shortcut")) {
  input.addEventListener("keydown", (e) => {
    if (e.key === "Tab" || e.key === "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Backspace" || e.key === "Delete") return void (input.value = "");
    const acc = acceleratorFrom(e);
    if (acc) input.value = acc;
  });
}

el.settings.addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = el.settings.elements;
  const next = { ...state.settings };
  for (const name of TEXT_FIELDS) next[name] = f[name].value.trim();
  next.keep_warm_minutes = Number(f.keep_warm_minutes.value) || 5;
  next.opacity = Number(f.opacity.value);
  for (const name of TOGGLES) next[name] = f[name].checked;
  next.always_allow = [...state.draft.allow];
  next.browser_profiles = { ...state.draft.profiles };
  next.commands = state.draft.commands.map((c) => ({ name: c.name.trim(), command: c.command.trim() })).filter((c) => c.name || c.command);
  next.sequences = (state.draft.sequences || []).map((seq) => ({ name: seq.name, steps: seq.steps, inputs: { ...seq.inputs } }));
  if (next.dock_edge !== state.settings.dock_edge) next.dock_along = 0.5;
  const warn = (text) => {
    el.settingsMsg.textContent = text;
    el.settingsMsg.hidden = false;
  };
  if (next.wake_mode === "shortcut" && !next.shortcut) return warn("Set a shortcut, or choose wake keys, so you can open Agent Desk.");
  if (next.shortcut && next.shortcut === next.live_shortcut) return warn("The talk shortcut and the live-mode shortcut must be different.");
  const keys = [next.shortcut, next.live_shortcut, next.hands_free_shortcut].filter(Boolean);
  if (new Set(keys).size < keys.length) return warn("Each shortcut must be different.");
  if (next.commands.some((c) => !c.name || !c.command)) return warn("Each saved command needs a name and the command to run.");
  const names = next.commands.map((c) => c.name.toLowerCase());
  if (new Set(names).size !== names.length) return warn("Give each saved command a different name.");
  try {
    const warning = await saveSettings(next);
    if (warning) warn(warning);
    else closeSettings();
  } catch (err) {
    warn(String(err));
  }
});

document.addEventListener("keydown", (e) => {
  const ctrl = e.ctrlKey || e.metaKey;
  // A list of apps is not an Allow / Don't question. Escape stops it.
  if (state.choice && e.key === "Escape" && !ctrl && el.settings.hidden) {
    e.preventDefault();
    state.choice = false;
    return void stop();
  }
  // A step waiting for the user's OK: Enter allows it, Escape refuses it.
  if (state.asking && !state.choice && el.settings.hidden && el.notch.dataset.view !== "input" && (e.key === "Enter" || e.key === "Escape") && !ctrl) {
    e.preventDefault();
    // A held or doubled Enter must not approve a step the user has not read.
    if (e.key === "Enter" && (e.repeat || performance.now() - (state.askedStepAt || 0) < 400)) return;
    return void answerAction(state.asking, e.key === "Enter" ? "allow" : "deny");
  }
  if (e.key === "Escape") {
    e.preventDefault();
    if (!el.setup.hidden) closeSetup();
    else if (!el.history.hidden) closeHistory();
    else if (!el.settings.hidden) closeSettings();
    else if (state.busy && !state.quiet) stop();
    else invoke("hide");
  } else if (e.key === "Enter" && ctrl) {
    e.preventDefault();
    insertAnswer();
  } else if (e.key === "Enter" && !e.shiftKey && e.target === el.prompt) {
    e.preventDefault();
    send();
  } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "c") {
    e.preventDefault();
    copyAnswer();
  } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "r") {
    e.preventDefault();
    toggleSpeaking();
  } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "p") {
    e.preventDefault();
    setPinned(!state.pinned);
  } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "h") {
    e.preventDefault();
    el.history.hidden ? openHistory() : closeHistory();
  } else if (ctrl && e.key.toLowerCase() === "n") {
    e.preventDefault();
    newChat();
  } else if (ctrl && e.key === ",") {
    e.preventDefault();
    el.settings.hidden ? openSettings() : closeSettings();
  }
});

/* ---------- morphing ---------- */

// The notch is one shape. Its content is laid out at full size inside it,
// and the shape animates to fit: small while working, larger when there is
// something to read. The native window grows before the shape does and
// shrinks after, so the animation is never cut off.
const windowSize = { w: 0, h: 0 };
let shrinkTimer;

function margins() {
  const cs = getComputedStyle(el.shell);
  return { x: parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight), y: parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom) };
}

function setWindow(w, h) {
  if (w === windowSize.w && h === windowSize.h) return;
  windowSize.w = w;
  windowSize.h = h;
  el.shell.style.width = w + "px";
  el.shell.style.height = h + "px";
  invoke("resize", { width: w, height: h }).catch(() => {
    // Not delivered: forget it so the next morph sends it again.
    windowSize.w = windowSize.h = 0;
  });
}

function morph() {
  const w = Math.ceil(el.content.offsetWidth);
  const h = Math.ceil(el.content.offsetHeight);
  el.notch.style.width = w + "px";
  el.notch.style.height = h + "px";
  const m = margins();
  const need = { w: w + m.x, h: h + m.y };
  // While an answer streams in, the shape grows line by line. Resizing the
  // native window for every line is what made it stutter, so the window
  // grows in steps ahead of the shape and fits exactly once it is done.
  if (state.busy && need.h > windowSize.h) need.h = Math.ceil(need.h / 96) * 96;
  clearTimeout(shrinkTimer);
  setWindow(Math.max(windowSize.w, need.w), Math.max(windowSize.h, need.h));
  if (!state.busy && (need.w < windowSize.w || need.h < windowSize.h)) shrinkTimer = setTimeout(() => setWindow(need.w, need.h), 460);
  sendRegions();
}
new ResizeObserver(morph).observe(el.content);

listen("ai", ({ payload }) => onAiEvent(payload));
listen("action", ({ payload }) => onAction(payload));
listen("schedules-changed", () => !el.settings.hidden && loadSchedules());

/* ---------- phone link ---------- */

async function loadPhones() {
  const box = $("phone-list");
  let info = { devices: [] };
  try { info = (await invoke("phone_info")) || info; } catch {}
  box.innerHTML = "";
  if (!info.devices.length) return void (box.textContent = "None yet.");
  for (const d of info.devices) {
    const chip = document.createElement("span");
    chip.className = "chip";
    chip.textContent = d.name;
    const x = document.createElement("button");
    x.type = "button";
    x.title = "Unlink";
    x.setAttribute("aria-label", `Unlink ${d.name}`);
    x.textContent = "×";
    x.addEventListener("click", async () => { await invoke("phone_unlink", { id: d.id }); loadPhones(); });
    chip.appendChild(x);
    box.appendChild(chip);
  }
}

function phoneMessage(text) {
  const m = $("phone-msg");
  m.textContent = text;
  m.hidden = !text;
  refreshPanel();
}

function closePhonePair() {
  $("phone-pair").hidden = true;
  $("phone-add").hidden = false;
  $("phone-code").hidden = true;
  $("phone-ask").hidden = true;
  $("phone-buttons").hidden = false;
  $("phone-form").hidden = false;
  $("phone-show").hidden = false;
  $("phone-pass").value = "";
  $("phone-pass2").value = "";
  $("phone-qr").removeAttribute("src");
  phoneMessage("");
}

$("phone-add").addEventListener("click", () => {
  if (!state.settings.phone_link) {
    el.settingsMsg.textContent = "Turn on Phone link and save first.";
    el.settingsMsg.hidden = false;
    refreshPanel();
    return;
  }
  $("phone-pair").hidden = false;
  $("phone-add").hidden = true;
  refreshPanel();
  $("phone-pass").focus();
});

$("phone-show").addEventListener("click", async () => {
  const pass = $("phone-pass").value;
  if (pass.length < 8) return phoneMessage("Use at least 8 characters.");
  if (pass !== $("phone-pass2").value) return phoneMessage("The two passwords are different.");
  try {
    const code = await invoke("phone_pair_start", { password: pass });
    $("phone-qr").src = "data:image/svg+xml;base64," + btoa(code.svg);
    $("phone-form").hidden = true;
    $("phone-show").hidden = true;
    $("phone-code").hidden = false;
    $("phone-pass").value = "";
    $("phone-pass2").value = "";
    phoneMessage("");
  } catch (e) {
    phoneMessage(String(e));
  }
});

$("phone-cancel").addEventListener("click", async () => {
  await invoke("phone_pair_cancel").catch(() => {});
  closePhonePair();
});

async function answerPhone(allow) {
  try {
    await invoke("phone_pair_answer", { allow });
    closePhonePair();
    el.settingsMsg.textContent = allow ? "Linked. You can send tasks from the phone now." : "Not linked.";
    el.settingsMsg.hidden = false;
    refreshPanel();
  } catch (e) {
    phoneMessage(String(e));
  }
  loadPhones();
}
$("phone-allow").addEventListener("click", () => answerPhone(true));
$("phone-deny").addEventListener("click", () => answerPhone(false));

// A phone with the right password wants to link: ask here, at the computer.
listen("phone-pair", async ({ payload }) => {
  if (el.settings.hidden) await openSettings();
  $("phone-pair").hidden = false;
  $("phone-add").hidden = true;
  $("phone-form").hidden = true;
  $("phone-show").hidden = true;
  $("phone-section").scrollIntoView({ block: "nearest" });
  $("phone-ask-text").textContent = `Link “${payload.name}” to this computer?`;
  $("phone-ask").hidden = false;
  $("phone-code").hidden = true;
  $("phone-buttons").hidden = true; // Don't is the way out now
  refreshPanel();
});

// The overlay was opened (by a tap, a hold, or the tray).
listen("wake", ({ payload }) => {
  // The AI session is closed after it has been idle for a while, so an old
  // conversation cannot be continued; start clean instead of pretending.
  const idleMs = Date.now() - state.lastActivity;
  if (!state.busy && !state.live && idleMs >= state.settings.keep_warm_minutes * 60000) clearThread();
  state.lastActivity = Date.now();
  state.context = payload;
  if (!el.settings.hidden) closeSettings();
  if (payload.typing) untuck();
  if (payload.typing && (!state.busy || state.quiet)) {
    setPhase("idle", contextLine());
    el.prompt.focus();
    el.prompt.select();
  }
});
listen("refocus", ({ payload }) => {
  if (payload) untuck();
  if (payload && (!state.busy || state.quiet)) {
    setPhase("idle", contextLine());
    el.prompt.focus();
  }
});

// Push-to-talk progress from the Rust side.
listen("phase", ({ payload }) => {
  const { phase, text } = payload;
  if (phase === "listening") {
    showNotice("");
    closeOverlays();
    setPhase("listening", contextLine());
  } else if (phase === "transcribing") {
    setPhase("transcribing", "");
  } else if (phase === "preparing") {
    setPhase("preparing", text);
  } else if (phase === "cancelled") {
    // The keys turned out to be an ordinary shortcut. Go back to how it was.
    if (state.live || state.handsFree) rest();
    else if (el.panel.hidden) invoke("hide");
    else setPhase(state.busy ? "thinking" : state.answer ? "done" : "idle", "");
  } else if (phase === "error") {
    state.busy = false;
    setPhase("error", "");
    showNotice(text);
  }
});

// Speech was understood and sent as a question.
listen("asked", ({ payload }) => {
  // A scheduled task is a conversation of its own.
  if (payload.scheduled) {
    closeOverlays();
    clearThread();
    showNotice("");
  }
  beginTurn(payload.text, payload.quiet);
  state.spoken = !payload.quiet && !payload.scheduled; // said, not typed
  adoptTurn(payload.turn);
});

// "Work with me" was switched on or off.
listen("live", ({ payload }) => {
  if (payload === state.live) return void (payload && state.phase === "preparing" && rest("Listening to you and your screen"));
  state.live = payload;
  if (payload) {
    closeOverlays();
    clearThread();
    showNotice("");
    setPhase("live", "Listening to you and your screen");
  } else {
    // The live conversation ends with the mode.
    state.startFresh = el.thread.children.length > 0;
    state.quiet?.userNode.remove();
    state.quiet = null;
    state.busy = false;
    if (el.panel.hidden) invoke("hide");
    else rest("");
  }
});
// Hands-free was switched on or off. Every sentence said is a request; the
// latest answer stays until the next one, and the notch never tucks away.
listen("hands-free", ({ payload }) => {
  if (payload === state.handsFree) return void (payload && !state.busy && rest());
  state.handsFree = payload;
  if (payload) {
    closeOverlays();
    showNotice("");
    untuck();
    if (!state.busy) rest(HANDS_FREE_HINT);
  } else if (!state.busy) {
    if (el.panel.hidden) invoke("hide");
    else rest(contextLine());
  }
});
// A sentence was heard; the AI at work gets it with its next step.
listen("hands-free-heard", ({ payload }) => {
  if (state.handsFree && state.busy) el.topLine.textContent = `You: ${payload}`;
});
// Show the latest thing heard, so it is clear the app is following along.
listen("live-heard", ({ payload }) => {
  if (state.live && state.phase === "live") el.topLine.textContent = `${payload.who}: ${payload.text}`;
});
listen("live-note", ({ payload }) => showNotice(payload));
listen("notice", ({ payload }) => showNotice(payload));

listen("insert-request", insertAnswer);
// Escape twice, anywhere: the app has already stopped; show it.
listen("stop-request", () => stop());
listen("open-settings", openSettings);
listen("open-setup", openSetup);
listen("speech-progress", ({ payload }) => {
  const { model, pct, done, error } = payload;
  if (!setup.info) return;
  if (done) {
    const m = setup.info.speech.find((x) => x.id === model);
    if (m && !error) m.downloaded = true;
    setSpeechState(model, error ? "none" : "done");
    if (error) $("setup-checking").textContent = error;
  } else setSpeechState(model, pct);
});
listen("sequence", ({ payload }) => {
  state.sequence = payload.steps || null;
});
listen("settings-changed", ({ payload }) => {
  state.settings = payload;
  applyLook();
});

(async function init() {
  // The page can load before the app has finished starting, and then its
  // commands fail. Keep asking until the app answers.
  for (let wait = 50; ; wait = Math.min(wait * 2, 1000)) {
    try {
      state.settings = await invoke("get_settings");
      break;
    } catch {
      await new Promise((r) => setTimeout(r, wait));
    }
  }
  // A window size sent during start-up may have been lost the same way.
  windowSize.w = windowSize.h = 0;
  morph();
  applyLook();
  setPhase("idle", "");
  refreshPanel();
  growPrompt();
  checkStatus();
  offerRecovery();
})();
