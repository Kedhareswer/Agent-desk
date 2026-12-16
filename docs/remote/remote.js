// Agent Desk phone page. Plain module, no framework, nothing from a CDN.
//
// The pairing code's #fragment holds the relay, two topic names and a
// pairing secret. Browsers never send a fragment to a server. With the
// password typed here, it opens the pairing; the computer then gives this
// phone its own key, which is kept here wrapped by the password.
import * as c from "./crypto.js";

const $ = (id) => document.getElementById(id);
const STORE = "agentdesk.link.v1";
const now = () => Math.floor(Date.now() / 1000);

const state = {
  link: null, // saved link, see save()
  key: null, // this phone's key, only in memory once unlocked
  source: null, // EventSource on the relay
  joiner: new c.Joiner(),
  task: null, // { asks: Set } for the task running now
  pingTimer: 0,
  pairing: null, // { pairKey, name, password } while linking
  slowTimer: 0,
};

/* ---------- views ---------- */

function show(view) {
  for (const v of ["none", "link", "lock", "main"]) $("view-" + v).hidden = v !== view;
  $("status").hidden = view !== "main";
}

function message(id, text, info = false) {
  const m = $(id);
  m.textContent = text;
  m.classList.toggle("info", info);
  m.classList.toggle("waiting", info && text.endsWith("…") === false && text !== "");
  m.hidden = !text;
}

function setStatus(kind, text) {
  const s = $("status");
  s.className = "status " + kind;
  $("status-text").textContent = text;
}

/* ---------- storage ---------- */

function load() {
  try {
    const l = JSON.parse(localStorage.getItem(STORE) || "null");
    return l && l.v === 1 && l.id && l.wrapped ? l : null;
  } catch {
    return null;
  }
}

function save() {
  localStorage.setItem(STORE, JSON.stringify(state.link));
}

/* ---------- relay ---------- */

async function publish(parts) {
  for (const part of parts) {
    let ok = false;
    for (let attempt = 0; attempt < 3 && !ok; attempt++) {
      try {
        const r = await fetch(`${state.link.relay}/${state.link.up}`, { method: "POST", body: part, referrerPolicy: "no-referrer" });
        ok = r.ok;
      } catch {}
      if (!ok) await new Promise((res) => setTimeout(res, 600 * (attempt + 1)));
    }
    if (!ok) throw new Error("The relay could not be reached. Check this phone's connection.");
  }
}

/** Listen on the computer-to-phone topic. `handle(device, bytes)` gets whole messages. */
function listen(relay, down, handle) {
  state.source?.close();
  const since = Math.max(now() - 120, 0);
  const es = new EventSource(`${relay}/${down}/sse?since=${since}`);
  es.onmessage = (e) => {
    let ev;
    try { ev = JSON.parse(e.data); } catch { return; }
    if (ev.event !== "message" || typeof ev.message !== "string" || ev.message.length > c.CHUNK + 200) return;
    let part;
    try { part = JSON.parse(ev.message); } catch { return; }
    // Only parts for this phone, or for a pairing in progress.
    if (!part || (part.d !== "pair" && part.d !== state.link?.id)) return;
    if (part.d === "pair" && !state.pairing) return;
    const whole = state.joiner.add(part);
    if (whole) handle(whole.d, whole.bytes);
  };
  es.onerror = () => { if (state.key) setStatus("offline", "Reconnecting…"); };
  es.onopen = () => { if (state.key) ping(); };
  state.source = es;
}

/* ---------- pairing ---------- */

function fragment() {
  const raw = location.hash.slice(1);
  if (!raw) return null;
  try {
    const info = JSON.parse(c.text(c.unb64(raw)));
    if (info.v !== 1 || !info.r || !info.u || !info.d || !info.s) return null;
    if (!/^https:\/\/|^http:\/\/(127\.0\.0\.1|localhost):/.test(info.r)) return null;
    return info;
  } catch {
    return null;
  }
}

function guessName() {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  if (/Android/.test(ua)) return "Android phone";
  return "Phone";
}

async function onLink(e) {
  e.preventDefault();
  const info = fragment();
  const name = $("link-name").value.trim() || guessName();
  const password = $("link-pass").value;
  if (!info) return message("link-msg", "This pairing code is not complete. Scan it again.");
  if (password.length < 8) return message("link-msg", "The pairing password has at least 8 characters.");
  $("link-go").disabled = true;
  try {
    const secret = c.unb64(info.s);
    const pairKey = await c.derive(password, secret);
    // A one-time key: the computer seals this phone's key to it, so the
    // password alone never reveals it.
    const ecdh = await c.pairKeys();
    state.pairing = { pairKey, name, password, secret, ecdh };
    state.link = { v: 1, relay: info.r, up: info.u, down: info.d };
    listen(info.r, info.d, onPairMessage);
    // Give the listener a moment to connect so the reply is not missed.
    await new Promise((r) => setTimeout(r, 400));
    const hello = JSON.stringify({ t: "hello", name, ts: now(), pub: c.b64(ecdh.pub) });
    await publish(c.split("pair", await c.seal(pairKey, c.aad("pair", true), hello)));
    message("link-msg", "Now allow it on your computer", true);
    // A wrong password gets no answer at all (the computer cannot read
    // it), so say what to check if nothing happens.
    clearTimeout(state.slowTimer);
    state.slowTimer = setTimeout(() => {
      if (state.pairing) message("link-msg", "Nothing from the computer yet. If it is not asking you to allow this phone, check the password and tap Link again.");
    }, 30000);
  } catch (err) {
    message("link-msg", String(err.message || err));
  } finally {
    $("link-go").disabled = false;
  }
}

/** The computer's answer to the newest hello: this phone's key, or no. */
async function onPairMessage(device, bytes) {
  const p = state.pairing;
  if (!p || device !== "pair") return;
  const plain = await c.open(p.pairKey, c.aad("pair", false), bytes);
  if (!plain || state.pairing !== p) return; // another phone's pairing, or an older try
  let msg;
  try { msg = JSON.parse(c.text(plain)); } catch { return; }
  if (Math.abs(now() - msg.ts) > 600) return;
  clearTimeout(state.slowTimer);
  if (msg.t === "refused") {
    state.pairing = null;
    return message("link-msg", "It was not allowed on the computer.");
  }
  if (msg.t !== "welcome" || typeof msg.pub !== "string" || typeof msg.box !== "string") return;
  let inner;
  try {
    const boxKey = await c.boxKey(p.ecdh.priv, c.unb64(msg.pub), p.secret);
    const opened = await c.open(boxKey, c.BOX_AAD, c.unb64(msg.box));
    inner = opened && JSON.parse(c.text(opened));
  } catch {}
  if (!inner || !inner.id || !inner.key || state.pairing !== p) return;
  state.pairing = null;
  msg.id = inner.id;
  const key = c.unb64(inner.key);
  const salt = c.random(16);
  const wrapKey = await c.derive(p.password, salt);
  const wrapped = await c.seal(wrapKey, "agent-desk/1/wrap", key);
  state.link = { ...state.link, id: msg.id, name: p.name, salt: c.b64(salt), wrapped: c.b64(wrapped), n: 0, last: 0 };
  save();
  state.key = key;
  history.replaceState(null, "", location.pathname); // drop the code from the address
  $("link-pass").value = "";
  message("link-msg", "");
  openMain();
}

/* ---------- unlock ---------- */

async function onUnlock(e) {
  e.preventDefault();
  const password = $("lock-pass").value;
  $("lock-go").disabled = true;
  message("lock-msg", "Unlocking", true);
  try {
    const wrapKey = await c.derive(password, c.unb64(state.link.salt));
    const key = await c.open(wrapKey, "agent-desk/1/wrap", c.unb64(state.link.wrapped));
    if (!key) return message("lock-msg", "That is not the pairing password.");
    state.key = key;
    $("lock-pass").value = "";
    message("lock-msg", "");
    openMain();
  } finally {
    $("lock-go").disabled = false;
  }
}

/* ---------- linked ---------- */

async function send(msg) {
  state.link.n = (state.link.n || 0) + 1;
  save(); // before sending, so a counter is never reused
  const body = JSON.stringify({ ...msg, n: state.link.n, ts: now() });
  const sealed = await c.seal(state.key, c.aad(state.link.id, true), body);
  await publish(c.split(state.link.id, sealed));
}

function ping() {
  clearTimeout(state.pingTimer);
  send({ t: "ping" }).catch(() => {});
  state.pingTimer = setTimeout(() => setStatus("offline", "Computer not reachable"), 10000);
}

async function received(device, bytes) {
  if (device !== state.link.id || !state.key) return;
  const plain = await c.open(state.key, c.aad(state.link.id, false), bytes);
  if (!plain) return;
  let msg;
  try { msg = JSON.parse(c.text(plain)); } catch { return; }
  if (!(msg.n > (state.link.last || 0)) || Math.abs(now() - msg.ts) > 600) return; // replayed or stale
  state.link.last = msg.n;
  save();
  if (msg.t === "status") {
    clearTimeout(state.pingTimer);
    setStatus(msg.busy ? "busy" : "online", `${msg.computer || "Computer"} · ${msg.busy ? "busy" : "ready"}`);
    return;
  }
  const card = state.task;
  if (!card) return;
  if (msg.t === "started") {
    setStep("Working on it");
  } else if (msg.t === "step") {
    if (msg.status === "ask") {
      card.asks.add(msg.id);
      $("confirm-what").textContent = msg.summary || "A step";
      $("confirm-detail").textContent = msg.detail || "";
      $("confirm-yes").dataset.id = msg.id;
      $("confirm-no").dataset.id = msg.id;
      $("card-confirm").hidden = false;
      $("card-step").hidden = true;
    } else {
      $("card-confirm").hidden = true;
      const verb = { running: "", done: "Done: ", denied: "Not done: ", failed: "Failed: " }[msg.status] ?? "";
      setStep(verb + (msg.summary || "") + (msg.status === "failed" && msg.result ? ` (${msg.result})` : ""));
    }
  } else if (msg.t === "done") {
    finish();
    $("card-answer").textContent = msg.text || "Done.";
    $("card-answer").hidden = false;
  } else if (msg.t === "error") {
    finish();
    $("card-error").textContent = msg.text || "Something went wrong.";
    $("card-error").hidden = false;
  }
}

function setStep(text) {
  $("card-step").textContent = text;
  $("card-step").hidden = !text;
}

function finish() {
  state.task = null;
  $("card-confirm").hidden = true;
  $("card-step").hidden = true;
  $("stop").hidden = true;
  $("send").disabled = false;
}

async function onAsk(e) {
  e.preventDefault();
  const text = $("task").value.trim();
  if (!text || state.task) return;
  state.task = { asks: new Set() };
  $("task-card").hidden = false;
  $("card-asked").textContent = text;
  $("card-answer").hidden = true;
  $("card-error").hidden = true;
  $("card-confirm").hidden = true;
  setStep("Sending");
  $("stop").hidden = false;
  $("send").disabled = true;
  try {
    await send({ t: "task", text });
    $("task").value = "";
  } catch (err) {
    finish();
    $("card-error").textContent = String(err.message || err);
    $("card-error").hidden = false;
  }
}

async function answer(allow) {
  const id = Number($("confirm-yes").dataset.id);
  if (!state.task?.asks.has(id)) return;
  $("card-confirm").hidden = true;
  setStep(allow ? "Allowed" : "Not allowed");
  await send({ t: "answer", id, allow }).catch(() => {});
}

function openMain() {
  show("main");
  setStatus("", "Connecting…");
  listen(state.link.relay, state.link.down, received);
}

function lock() {
  state.source?.close();
  state.key = null;
  state.task = null;
  $("task-card").hidden = true;
  show("lock");
}

function unlink() {
  if (!confirm("Unlink this phone? You will need a new pairing code from the computer.")) return;
  state.source?.close();
  localStorage.removeItem(STORE);
  state.link = null;
  state.key = null;
  show("none");
}

/* ---------- start ---------- */

$("view-link").addEventListener("submit", onLink);
$("view-lock").addEventListener("submit", onUnlock);
$("ask").addEventListener("submit", onAsk);
$("task").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) $("ask").requestSubmit();
});
$("confirm-yes").addEventListener("click", () => answer(true));
$("confirm-no").addEventListener("click", () => answer(false));
$("stop").addEventListener("click", () => {
  send({ t: "stop" }).catch(() => {});
  setStep("Stopping");
});
$("lock").addEventListener("click", lock);
$("unlink").addEventListener("click", unlink);
// Locked again when the page has been in the background for a while.
let hiddenAt = 0;
document.addEventListener("visibilitychange", () => {
  if (document.hidden) hiddenAt = Date.now();
  else if (state.key && hiddenAt && Date.now() - hiddenAt > 15 * 60 * 1000) lock();
  else if (state.key) ping();
});

function route() {
  state.link = load();
  const code = fragment();
  if (code && (!state.link || state.link.up !== code.u)) {
    state.source?.close();
    state.key = null;
    $("link-name").value = guessName();
    $("link-pass").value = "";
    message("link-msg", "");
    show("link");
  } else if (state.link) {
    if (code) history.replaceState(null, "", location.pathname);
    if (!state.key) show("lock");
  } else {
    show("none");
  }
}
// A new code scanned while the page is open only changes the #fragment.
window.addEventListener("hashchange", route);
route();
