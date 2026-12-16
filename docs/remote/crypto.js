// Agent Desk phone link: the phone's side of the encryption.
// Must match src-tauri/src/remote.rs exactly (checked by tests/remote.test.mjs).
// Works in browsers and in Node 22 (both have WebCrypto as globalThis.crypto).

const enc = new TextEncoder();
const dec = new TextDecoder();
const subtle = globalThis.crypto.subtle;

export const ROUNDS = 600000;
export const CHUNK = 3000;

export function random(n) {
  return globalThis.crypto.getRandomValues(new Uint8Array(n));
}

/** base64url without padding, like Rust's URL_SAFE_NO_PAD. */
export function b64(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function unb64(text) {
  const s = text.replace(/-/g, "+").replace(/_/g, "/");
  const bin = atob(s + "===".slice((s.length + 3) % 4));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

export const hex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

export const aad = (device, up) => `agent-desk/1/${device}/${up ? "up" : "down"}`;

/** PBKDF2-SHA256, 32 bytes. */
export async function derive(password, salt) {
  const base = await subtle.importKey("raw", enc.encode(password), "PBKDF2", false, ["deriveBits"]);
  const bits = await subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt, iterations: ROUNDS }, base, 256);
  return new Uint8Array(bits);
}

const aesKey = (raw) => subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt", "decrypt"]);

/** nonce (12) ‖ ciphertext ‖ tag (16). */
export async function seal(raw, additional, plain, nonce = random(12)) {
  const data = typeof plain === "string" ? enc.encode(plain) : plain;
  const ct = await subtle.encrypt({ name: "AES-GCM", iv: nonce, additionalData: enc.encode(additional) }, await aesKey(raw), data);
  const out = new Uint8Array(12 + ct.byteLength);
  out.set(nonce, 0);
  out.set(new Uint8Array(ct), 12);
  return out;
}

/** The plaintext, or null if it was not sealed with this key and label. */
export async function open(raw, additional, sealed) {
  if (sealed.length < 28) return null;
  try {
    const pt = await subtle.decrypt(
      { name: "AES-GCM", iv: sealed.slice(0, 12), additionalData: enc.encode(additional) },
      await aesKey(raw),
      sealed.slice(12),
    );
    return new Uint8Array(pt);
  } catch {
    return null;
  }
}

export const text = (bytes) => dec.decode(bytes);

/* Pairing key exchange: must match remote.rs (`box_key`, `PAIR_INFO`, `BOX_AAD`). */
export const PAIR_INFO = "agent-desk/1/pair-ecdh";
export const BOX_AAD = "agent-desk/1/pair/key";

/** A one-time P-256 key pair; `pub` is the 65-byte uncompressed point. */
export async function pairKeys() {
  const pair = await subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, false, ["deriveBits"]);
  const pub = new Uint8Array(await subtle.exportKey("raw", pair.publicKey));
  return { priv: pair.privateKey, pub };
}

/** HKDF-SHA256(ECDH(priv, peer), salt = the QR code's secret): 32 bytes. */
export async function boxKey(priv, peerPub, secret) {
  const peer = await subtle.importKey("raw", peerPub, { name: "ECDH", namedCurve: "P-256" }, false, []);
  const shared = await subtle.deriveBits({ name: "ECDH", public: peer }, priv, 256);
  const base = await subtle.importKey("raw", shared, "HKDF", false, ["deriveBits"]);
  const bits = await subtle.deriveBits({ name: "HKDF", hash: "SHA-256", salt: secret, info: enc.encode(PAIR_INFO) }, base, 256);
  return new Uint8Array(bits);
}

/** Parts of at most CHUNK characters, as published on the relay. */
export function split(device, sealed) {
  const all = b64(sealed);
  const m = hex(random(8));
  const pieces = [];
  for (let i = 0; i < all.length; i += CHUNK) pieces.push(all.slice(i, i + CHUNK));
  if (!pieces.length) pieces.push("");
  return pieces.map((x, i) => JSON.stringify({ v: 1, d: device, m, i, c: pieces.length, x }));
}

/** Puts parts back together; incomplete messages are dropped after a minute. */
export class Joiner {
  constructor() {
    this.open = new Map();
  }
  add(part, now = Date.now()) {
    for (const [k, v] of this.open) if (now - v.at > 60000) this.open.delete(k);
    if (!part || part.v !== 1 || !(part.c >= 1) || part.c > 40 || !(part.i >= 0) || part.i >= part.c) return null;
    if (typeof part.x !== "string" || part.x.length > CHUNK) return null;
    if (part.c === 1) return { d: part.d, bytes: unb64(part.x) };
    const key = `${part.d}/${part.m}`;
    let entry = this.open.get(key);
    if (!entry) {
      if (this.open.size >= 16) return null;
      entry = { slots: new Array(part.c).fill(null), at: now };
      this.open.set(key, entry);
    }
    if (entry.slots.length !== part.c) return null;
    // First arrival wins: a copy posted later cannot spoil a message.
    if (entry.slots[part.i] === null) entry.slots[part.i] = part.x;
    if (entry.slots.every((s) => s !== null)) {
      this.open.delete(key);
      return { d: part.d, bytes: unb64(entry.slots.join("")) };
    }
    return null;
  }
}
