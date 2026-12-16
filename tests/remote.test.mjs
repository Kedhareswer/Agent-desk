// The phone link, end to end without a real phone or relay:
//   1. docs/remote/crypto.js produces the same bytes as remote.rs
//      (tests/fixtures, which the Rust test checks too);
//   2. the phone page, in a phone-sized browser, pairs with a computer
//      through a stand-in relay that speaks ntfy's protocol, sends a task,
//      answers a confirmation, gets the answer, locks and unlocks;
//   3. its layout holds at several screen sizes.
//   node tests/remote.test.mjs [screenshot-dir]
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import assert from "node:assert/strict";
import * as c from "../docs/remote/crypto.js";

const { chromium } = createRequire(import.meta.url)("playwright");
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const shots = process.argv[2];

/* ----- 1. known answers, shared with the Rust test ----- */
{
  const key = await c.derive("correct horse", new TextEncoder().encode("0123456789abcdef0123456789abcdef"));
  assert.equal(c.hex(key), readFileSync(path.join(root, "tests/fixtures/remote-key.txt"), "utf8").trim());
  const sealed = await c.seal(key, c.aad("pair", true), '{"t":"hello"}', new Uint8Array(12).fill(7));
  assert.equal(c.b64(sealed), readFileSync(path.join(root, "tests/fixtures/remote-sealed.txt"), "utf8").trim());
  assert.equal(c.text(await c.open(key, c.aad("pair", true), sealed)), '{"t":"hello"}');
  assert.equal(await c.open(key, c.aad("pair", false), sealed), null, "the direction is bound in");
  const parts = c.split("abc", c.random(20000));
  assert.ok(parts.length > 3 && parts.every((p) => p.length < 4000));
}

/* ----- a stand-in relay: ntfy's POST, /json and /sse, plus the page ----- */
const topics = new Map(); // topic -> [{ id, time, event, topic, message }]
const waiting = new Map(); // topic -> Set of (msg) => void
let ids = 0;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  const cors = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Allow-Methods": "GET, POST" };
  if (req.method === "OPTIONS") return res.writeHead(204, cors).end();
  if (url.pathname.startsWith("/remote/")) {
    const file = url.pathname.slice("/remote/".length) || "index.html";
    try {
      const body = readFileSync(path.join(root, "docs/remote", path.basename(file)));
      return res.writeHead(200, { "Content-Type": types[path.extname(file)] || "text/plain" }).end(body);
    } catch {
      return res.writeHead(404).end();
    }
  }
  const [, topic, kind] = url.pathname.split("/");
  if (req.method === "POST") {
    let body = "";
    req.on("data", (d) => (body += d));
    req.on("end", () => {
      const msg = { id: "m" + ++ids, time: Math.floor(Date.now() / 1000), event: "message", topic, message: body };
      if (!topics.has(topic)) topics.set(topic, []);
      topics.get(topic).push(msg);
      for (const fn of waiting.get(topic) || []) fn(msg);
      res.writeHead(200, { ...cors, "Content-Type": "application/json" }).end(JSON.stringify(msg));
    });
    return;
  }
  if (kind === "json" || kind === "sse") {
    const since = Number(url.searchParams.get("since") || 0);
    const sse = kind === "sse";
    res.writeHead(200, { ...cors, "Content-Type": sse ? "text/event-stream" : "application/x-ndjson", "Cache-Control": "no-cache" });
    // Like ntfy: messages are plain `data:`; open and keepalive carry an `event:` line.
    const write = (m) => res.write(sse ? `${m.event === "message" ? "" : `event: ${m.event}\n`}data: ${JSON.stringify(m)}\n\n` : JSON.stringify(m) + "\n");
    write({ id: "open", time: 0, event: "open", topic });
    for (const m of topics.get(topic) || []) if (m.time >= since) write(m);
    if (!waiting.has(topic)) waiting.set(topic, new Set());
    waiting.get(topic).add(write);
    req.on("close", () => waiting.get(topic).delete(write));
    return;
  }
  res.writeHead(404, cors).end();
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const relay = `http://127.0.0.1:${server.address().port}`;

/* ----- a computer, speaking the same protocol as remote.rs ----- */
const pc = {
  up: "ad-" + c.hex(c.random(16)),
  down: "ad-" + c.hex(c.random(16)),
  secret: c.random(32),
  password: "river-stone-42",
  joiner: new c.Joiner(),
  device: null,
  inbox: [],
  n: 0,
  async publish(parts) {
    for (const p of parts) await fetch(`${relay}/${this.down}`, { method: "POST", body: p });
  },
  async toPhone(msg) {
    this.n += 1;
    const sealed = await c.seal(this.device.key, c.aad(this.device.id, false), JSON.stringify({ ...msg, n: this.n, ts: Math.floor(Date.now() / 1000) }));
    await this.publish(c.split(this.device.id, sealed));
  },
  next(t) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("the computer heard no " + t)), 15000);
      const check = () => {
        const i = this.inbox.findIndex((m) => m.t === t);
        if (i >= 0) { clearTimeout(timer); resolve(this.inbox.splice(i, 1)[0]); } else setTimeout(check, 50);
      };
      check();
    });
  },
};
pc.pairKey = await c.derive(pc.password, pc.secret);
if (!waiting.has(pc.up)) waiting.set(pc.up, new Set());
let lastUp = 0;
waiting.get(pc.up).add(async (m) => {
  const whole = pc.joiner.add(JSON.parse(m.message));
  if (!whole) return;
  if (whole.d === "pair") {
    const plain = await c.open(pc.pairKey, c.aad("pair", true), whole.bytes);
    if (plain) pc.inbox.push({ ...JSON.parse(c.text(plain)), wrongPassword: false });
    else pc.inbox.push({ t: "hello-undecryptable" });
    return;
  }
  if (!pc.device || whole.d !== pc.device.id) return;
  const plain = await c.open(pc.device.key, c.aad(pc.device.id, true), whole.bytes);
  const msg = JSON.parse(c.text(plain));
  assert.ok(msg.n > lastUp, "the phone's counter always increases");
  lastUp = msg.n;
  pc.inbox.push(msg);
});
const fragment = c.b64(new TextEncoder().encode(JSON.stringify({ v: 1, r: relay, u: pc.up, d: pc.down, s: c.b64(pc.secret) })));

/* ----- 2. the phone ----- */
const browser = await chromium.launch();
const ctx = await browser.newContext({
  viewport: { width: 390, height: 844 }, deviceScaleFactor: shots ? 3 : 1, isMobile: true, hasTouch: true,
  userAgent: "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36",
});
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
const snap = async (name) => shots && (await page.waitForTimeout(300), page.screenshot({ path: path.join(shots, name + ".png") }));

// Opened without a code: how to get one.
await page.goto(`${relay}/remote/`);
await page.waitForSelector("#view-none:not([hidden])");
await snap("phone-0-none");

// Opened from the code: a wrong password never reaches the computer as a hello.
await page.goto(`${relay}/remote/#${fragment}`);
await page.waitForSelector("#view-link:not([hidden])");
assert.equal(await page.inputValue("#link-name"), "Android phone", "a sensible default name");
await snap("phone-1-link");
await page.fill("#link-name", "Pixel 8");
await page.fill("#link-pass", "wrong-password-1");
await page.click("#link-go");
assert.equal((await pc.next("hello-undecryptable")).t, "hello-undecryptable");
assert.match(await page.textContent("#link-msg"), /allow it on your computer/);
await snap("phone-2-waiting");

// The right password, tapped again: the computer hears the hello and gives the phone its key.
await page.fill("#link-pass", pc.password);
await page.click("#link-go");
const hello = await pc.next("hello");
assert.equal(hello.name, "Pixel 8");
assert.equal(c.unb64(hello.pub).length, 65, "the hello carries a one-time P-256 key");
pc.device = { id: c.hex(c.random(8)), key: c.random(32) };
const mine = await c.pairKeys();
const boxKey = await c.boxKey(mine.priv, c.unb64(hello.pub), pc.secret);
const inner = JSON.stringify({ id: pc.device.id, key: c.b64(pc.device.key) });
const welcome = JSON.stringify({ t: "welcome", pub: c.b64(mine.pub), box: c.b64(await c.seal(boxKey, c.BOX_AAD, inner)), ts: Math.floor(Date.now() / 1000) });
assert.ok(!welcome.includes(c.b64(pc.device.key)), "the phone's key never travels under the password's key alone");
await pc.publish(c.split("pair", await c.seal(pc.pairKey, c.aad("pair", false), welcome)));
await page.waitForSelector("#view-main:not([hidden])");
assert.equal(new URL(page.url()).hash, "", "the pairing code is dropped from the address");
const stored = await page.evaluate(() => localStorage.getItem("agentdesk.link.v1"));
assert.ok(!stored.includes(c.b64(pc.device.key)), "the key is never stored in the clear");
assert.ok(!stored.includes(pc.password), "the password is never stored");

// The page pings on connect; the computer says it is ready.
await pc.next("ping");
await pc.toPhone({ t: "status", busy: false, computer: "KEDHAR-PC" });
await page.waitForFunction(() => document.getElementById("status-text").textContent.includes("ready"));
await snap("phone-3-ready");

// A task with a step that needs an OK.
await page.fill("#task", "Open github.com and star Agent Desk");
await page.click("#send");
const task = await pc.next("task");
assert.equal(task.text, "Open github.com and star Agent Desk");
await pc.toPhone({ t: "started", text: task.text });
await pc.toPhone({ t: "step", id: 3, status: "done", summary: "Open https://github.com" });
await pc.toPhone({ t: "step", id: 4, status: "ask", summary: "Click “Star”", detail: "Kedhareswer/Agent-desk - GitHub (chrome.exe)\nStar" });
await page.waitForSelector("#card-confirm:not([hidden])");
assert.equal(await page.textContent("#confirm-what"), "Click “Star”");
await snap("phone-4-confirm");
await page.click("#confirm-yes");
const ok = await pc.next("answer");
assert.deepEqual([ok.id, ok.allow], [4, true]);
await pc.toPhone({ t: "step", id: 4, status: "done", summary: "Click “Star”" });
await pc.toPhone({ t: "done", text: "Starred Kedhareswer/Agent-desk.\nIt now has 1 more star." });
await page.waitForSelector("#card-answer:not([hidden])");
assert.equal(await page.textContent("#card-answer"), "Starred Kedhareswer/Agent-desk.\nIt now has 1 more star.");
assert.ok(await page.isHidden("#stop"));
await snap("phone-5-answer");

// An old message replayed by the relay is ignored.
const before = await page.textContent("#card-answer");
const replay = topics.get(pc.down).at(-1);
for (const fn of waiting.get(pc.down)) fn(replay);
await page.waitForTimeout(300);
assert.equal(await page.textContent("#card-answer"), before);

// Locking forgets the key; the password brings it back.
await page.click("#lock");
await page.waitForSelector("#view-lock:not([hidden])");
await page.fill("#lock-pass", "not-it-at-all");
await page.click("#lock-go");
await page.waitForFunction(() => /not the pairing password/.test(document.getElementById("lock-msg").textContent));
await snap("phone-6-locked");
await page.fill("#lock-pass", pc.password);
await page.click("#lock-go");
await page.waitForSelector("#view-main:not([hidden])");
await pc.next("ping");

// A long answer stays inside the card.
await page.fill("#task", "Summarise my inbox");
await page.click("#send");
await pc.next("task");
await pc.toPhone({ t: "done", text: "A very long line with no spaces " + "x".repeat(400) + "\n" + "word ".repeat(600) });
await page.waitForSelector("#card-answer:not([hidden])");

/* ----- 3. layout at several sizes ----- */
const audit = () => page.evaluate(() => {
  const bad = [];
  const W = innerWidth;
  if (document.documentElement.scrollWidth > W + 1) bad.push("page scrolls sideways: " + document.documentElement.scrollWidth);
  const vis = (e) => { const r = e.getBoundingClientRect(); return r.width > 1 && r.height > 1 && getComputedStyle(e).visibility !== "hidden"; };
  const els = [...document.querySelectorAll("h1, p, label, button, textarea, input, .brand, .status, pre")].filter(vis);
  for (const e of els) {
    const r = e.getBoundingClientRect();
    if (r.left < -0.5 || r.right > W + 0.5) bad.push(`${e.id || e.tagName} off screen ${r.left.toFixed(1)}..${r.right.toFixed(1)}`);
    if (e.tagName === "BUTTON" && !e.classList.contains("link") && r.height < 44) bad.push(`${e.id} too small to tap: ${r.height}`);
  }
  // One gutter: every top-level block starts at the same left edge.
  const main = document.querySelector("main").getBoundingClientRect();
  const gutter = parseFloat(getComputedStyle(document.querySelector("main")).paddingLeft);
  for (const e of [...document.querySelectorAll(".top, .view:not([hidden]) > *")].filter(vis)) {
    const r = e.getBoundingClientRect();
    if (Math.abs(r.left - (main.left + gutter)) > 2 && e.tagName !== "BUTTON") bad.push(`${e.id || e.className || e.tagName} left ${r.left} not on gutter`);
    if (Math.abs(main.right - gutter - r.right) > 2 && !["BUTTON", "P", "H1"].includes(e.tagName) && !e.classList.contains("top")) bad.push(`${e.id || e.tagName} right edge off`);
  }
  // Text must not overlap other visible text.
  const texts = els.filter((e) => e.children.length === 0 || e.tagName === "BUTTON");
  for (let i = 0; i < texts.length; i++) for (let j = i + 1; j < texts.length; j++) {
    const a = texts[i].getBoundingClientRect(), b = texts[j].getBoundingClientRect();
    if (texts[i].contains(texts[j]) || texts[j].contains(texts[i])) continue;
    if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) bad.push(`overlap ${texts[i].id || texts[i].tagName} / ${texts[j].id || texts[j].tagName}`);
  }
  for (const e of document.querySelectorAll(".card, .confirm")) if (vis(e) && e.scrollWidth > e.clientWidth + 1) bad.push("clipped sideways: " + e.className);
  return bad;
});
for (const [w, h] of [[390, 844], [360, 740], [430, 932], [768, 1024], [1280, 720], [1440, 900]]) {
  await page.setViewportSize({ width: w, height: h });
  await page.waitForTimeout(100);
  assert.deepEqual(await audit(), [], `layout at ${w}x${h}`);
}
await page.setViewportSize({ width: 390, height: 844 });
await snap("phone-7-long-answer");

assert.deepEqual(errors, []);
await browser.close();
server.close();
console.log("remote tests passed");
process.exit(0);
