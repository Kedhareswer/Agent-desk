// The caption beside Agent Desk's pointer: shows what it says, and takes a
// reply. What it says comes from the AI, so it is only ever set as text.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const pill = $("pill"), box = $("box"), input = $("input");

const rect = (node) => {
  const r = node.getBoundingClientRect();
  return [r.x, r.y, r.width, r.height];
};
// The app lets the mouse through everywhere but over the controls.
let sent = "";
function sendLayout() {
  const controls = [...document.querySelectorAll("button")].filter((b) => b.offsetParent).map(rect);
  const layout = { pill: pill.hidden ? [0, 0, 0, 0] : rect(pill), controls };
  const key = JSON.stringify(layout);
  if (key === sent) return;
  sent = key;
  invoke("caption_layout", { layout }).catch(() => {});
}

function draw(view) {
  if (!view) return;
  const asking = view.state === "asking";
  document.body.classList.toggle("up", !!view.up);
  document.body.classList.toggle("left", !!view.left);
  document.body.dataset.state = view.state || "working";
  $("you").hidden = !view.you;
  $("you").textContent = view.you ? `You: ${view.you}` : "";
  const text = asking ? "Needs your OK in the notch" : view.text || "";
  if ($("text").textContent !== text) $("text").textContent = text;
  $("text").hidden = !text;
  $("stop").hidden = view.state === "done";
  pill.hidden = !text && !view.you;
  sendLayout();
}

function openBox() {
  box.hidden = false;
  sendLayout();
  input.focus();
}
function closeBox() {
  box.hidden = true;
  input.value = "";
  sendLayout();
}
// `back`: return the keyboard to the app the user came from.
function finish(text, back = true) {
  if (box.hidden) return;
  closeBox();
  invoke("caption_reply", { text, back }).catch(() => {});
}

$("reply").addEventListener("click", () => (box.hidden ? invoke("caption_open").catch(() => {}) : finish("")));
$("stop").addEventListener("click", () => invoke("caption_stop").catch(() => {}));
box.addEventListener("submit", (e) => {
  e.preventDefault();
  finish(input.value.trim());
});
input.addEventListener("input", () => invoke("caption_typing").catch(() => {}));
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") finish("");
});
// The keyboard arrives a moment after the box (the step in progress ends
// first); from then on, clicking elsewhere closes it.
window.addEventListener("focus", () => !box.hidden && input.focus());
window.addEventListener("blur", () => finish("", false));

listen("caption", ({ payload }) => draw(payload));
listen("caption-reply", openBox);
listen("caption-close", closeBox);
invoke("caption_view").then(draw).catch(() => {});
