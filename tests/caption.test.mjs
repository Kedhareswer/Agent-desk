// The caption beside Agent Desk's pointer, at the size of its real window,
// with the Rust side faked.
//   node tests/caption.test.mjs [screenshot-dir]
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import assert from "node:assert/strict";

const { chromium } = createRequire(import.meta.url)("playwright");
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const shots = process.argv[2];
if (shots) mkdirSync(shots, { recursive: true });
const { width, height } = JSON.parse(readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"))
  .app.windows.find((w) => w.label === "caption");

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
await page.addInitScript(() => {
  const listeners = {};
  window.__calls = [];
  window.__emit = (name, payload) => (listeners[name] || []).forEach((fn) => fn({ payload }));
  window.__TAURI__ = {
    core: { invoke: async (cmd, args) => { window.__calls.push([cmd, args]); return cmd === "caption_view" ? { text: "", you: "", state: "working" } : null; } },
    event: { listen: async (name, fn) => { (listeners[name] ||= []).push(fn); return () => {}; } },
  };
});
await page.goto(pathToFileURL(path.join(root, "ui/caption.html")).href);
await page.addStyleTag({ content: "html { background: linear-gradient(90deg, #f4f4f4 50%, #26282c 50%) !important; }" });

const emit = (name, payload) => page.evaluate(([n, p]) => window.__emit(n, p), [name, payload]);
const calls = (cmd) => page.evaluate((c) => window.__calls.filter(([n]) => n === c).map(([, a]) => a), cmd);
const rect = (sel) => page.locator(sel).evaluate((n) => { const r = n.getBoundingClientRect(); return { x: r.x, y: r.y, right: r.right, bottom: r.bottom, w: r.width, h: r.height, cy: r.y + r.height / 2 }; });
async function check(name) {
  const pill = await rect("#pill");
  assert.ok(pill.x >= 2 && pill.y >= 2 && pill.right <= width - 2 && pill.bottom <= height - 2, `${name}: the pill fits its window (${JSON.stringify(pill)})`);
  for (const sel of ["#you", "#text", ".tools", "#dot", "#box"]) {
    if (!(await page.locator(sel).isVisible())) continue;
    const r = await rect(sel);
    assert.ok(r.x >= pill.x + 6 && r.right <= pill.right - 6 && r.y >= pill.y + 6 && r.bottom <= pill.bottom - 6, `${name}: ${sel} is inside the pill`);
  }
  const [dot, tools, text] = [await rect("#dot"), await rect(".tools"), await rect("#text")];
  assert.ok(Math.abs(dot.cy - tools.cy) <= 1, `${name}: dot and buttons share a centre line`);
  if (text.w) assert.ok(text.right <= dot.x && Math.abs(text.cy - dot.cy) <= 1, `${name}: words, then the dot, on one line`);
  if (shots) await page.screenshot({ path: path.join(shots, `caption-${name}.png`) });
}
const view = (v) => emit("caption", { text: "", you: "", state: "working", up: false, left: false, ...v });

assert.equal(await page.isVisible("#pill"), false, "nothing to say, nothing shown");
await view({ text: "On it, opening Paint" });
await check("1-short");
assert.ok((await rect("#pill")).h < 48, "one line is one line high");
const layout = (await calls("caption_layout")).at(-1).layout;
assert.equal(layout.controls.length, 2, "only the two buttons take the mouse");
assert.ok(layout.pill[2] > 100);

const long = "The search found four flights and the cheapest one leaves at six in the morning, so I am opening that one…";
await view({ text: long, you: "what are you doing right now, and why is it taking so long to finish?" });
await check("2-long");
await view({ text: long, you: "is it the cheapest?", up: true, left: true });
await check("3-flipped");
const flipped = await rect("#pill");
assert.ok(width - flipped.right <= 8 && height - flipped.bottom <= 8, "flipped, it hugs the corner by the pointer");

// Text from the AI is never treated as markup.
await view({ text: "<img src=x onerror=alert(1)> done" });
assert.equal(await page.locator("#text img").count(), 0);

await view({ text: "Now the colours", state: "asking" });
assert.match(await page.textContent("#text"), /Needs your OK in the notch/, "approval stays in the notch");
assert.equal(await page.locator("button", { hasText: /allow/i }).count(), 0);
await check("4-asking");

// Reply: the app is asked for the keyboard, then the box opens.
await view({ text: "Now the colours", you: "", state: "working" });
await page.click("#reply");
assert.equal((await calls("caption_open")).length, 1);
await emit("caption-reply", null);
await page.fill("#input", "make the roof blue");
assert.ok((await calls("caption_typing")).length >= 1);
await check("5-reply");
await view({ text: long, you: "is it the cheapest?" });
await check("6-reply-long");
await page.keyboard.press("Enter");
assert.deepEqual((await calls("caption_reply")).at(-1), { text: "make the roof blue", back: true });
assert.equal(await page.isVisible("#box"), false);
// Escape sends nothing; the app closing the box sends nothing either.
await emit("caption-reply", null);
await page.fill("#input", "never mind");
await page.keyboard.press("Escape");
assert.equal((await calls("caption_reply")).at(-1).text, "");
const before = (await calls("caption_reply")).length;
await emit("caption-reply", null);
await emit("caption-close", null);
assert.equal(await page.isVisible("#box"), false);
assert.equal((await calls("caption_reply")).length, before);

await page.click("#stop");
assert.equal((await calls("caption_stop")).length, 1);
await view({ text: "Done, the house is drawn", state: "done" });
assert.equal(await page.isVisible("#stop"), false, "nothing left to stop");
assert.equal(await page.isVisible("#reply"), true, "but a follow-up can be asked");
await check("7-done");

assert.deepEqual(errors, []);
await browser.close();
console.log("caption tests passed");
