// The real computer side (remote.rs, through curl) against the real phone
// page (docs/remote, in a phone-sized browser), through a stand-in relay
// that speaks ntfy's protocol. Needs cargo; slow the first time it builds.
//   node tests/remote-e2e.mjs
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { readFileSync, existsSync, rmSync } from "node:fs";
import { spawn } from "node:child_process";
import os from "node:os";
import http from "node:http";
import path from "node:path";
import assert from "node:assert/strict";

const { chromium } = createRequire(import.meta.url)("playwright");
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));

const topics = new Map();
const waiting = new Map();
let ids = 0;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  const cors = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Allow-Methods": "GET, POST" };
  if (req.method === "OPTIONS") return res.writeHead(204, cors).end();
  if (url.pathname.startsWith("/remote/")) {
    const file = path.basename(url.pathname.slice(8) || "index.html");
    try {
      return res.writeHead(200, { "Content-Type": types[path.extname(file)] || "text/plain" }).end(readFileSync(path.join(root, "docs/remote", file)));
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
    res.writeHead(200, { ...cors, "Content-Type": sse ? "text/event-stream" : "application/x-ndjson" });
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
// AGENT_DESK_REAL_RELAY=https://ntfy.sh runs the same exchange through the
// real relay (the page is still served from here). Only encrypted test
// messages on random topics are sent.
const through = process.env.AGENT_DESK_REAL_RELAY || relay;
const fragmentFile = path.join(os.tmpdir(), `agent-desk-fragment-${process.pid}.txt`);
rmSync(fragmentFile, { force: true });

const pc = spawn("cargo", ["test", "--manifest-path", path.join(root, "src-tauri/Cargo.toml"), "pc_side_for_phone_page", "--", "--ignored", "--nocapture"], {
  env: { ...process.env, AGENT_DESK_RELAY: through, AGENT_DESK_FRAGMENT: fragmentFile },
  stdio: ["ignore", "pipe", "pipe"],
});
let pcOut = "";
pc.stdout.on("data", (d) => (pcOut += d));
pc.stderr.on("data", (d) => (pcOut += d));
const pcDone = new Promise((resolve) => pc.on("exit", resolve));

const started = Date.now();
while (!existsSync(fragmentFile)) {
  if (Date.now() - started > 15 * 60 * 1000) throw new Error("the Rust side never started:\n" + pcOut.slice(-3000));
  await new Promise((r) => setTimeout(r, 250));
}
await new Promise((r) => setTimeout(r, 300));
const fragment = readFileSync(fragmentFile, "utf8").trim();

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
await page.goto(`${relay}/remote/#${fragment}`);
await page.waitForSelector("#view-link:not([hidden])");
await page.fill("#link-name", "Pixel 8");
await page.fill("#link-pass", "river-stone-42");
await page.click("#link-go");
await page.waitForSelector("#view-main:not([hidden])", { timeout: 60000 });
await page.waitForFunction(() => document.getElementById("status-text").textContent === "RUST-PC · ready", null, { timeout: 30000 });
await page.fill("#task", "open github.com");
await page.click("#send");
await page.waitForSelector("#card-confirm:not([hidden])", { timeout: 30000 });
assert.equal(await page.textContent("#confirm-what"), "Open https://github.com");
await page.click("#confirm-yes");
await page.waitForSelector("#card-answer:not([hidden])", { timeout: 30000 });
assert.match(await page.textContent("#card-answer"), /^Opened github\.com from Rust\./);
assert.ok((await page.textContent("#card-answer")).length > 8000, "a long answer arrives whole, in several parts");
const code = await pcDone;
assert.equal(code, 0, "the Rust side passed:\n" + pcOut.slice(-3000));
assert.deepEqual(errors, []);
await browser.close();
server.close();
rmSync(fragmentFile, { force: true });
console.log(`remote end-to-end passed (Rust computer side + phone page, relay ${through === relay ? "stand-in" : through})`);
process.exit(0);
