//! Phone link: send a task from your phone to this computer, from anywhere.
//!
//! There is still no server of our own. Messages go through a public
//! publish/subscribe relay (ntfy, https://ntfy.sh by default, or the user's
//! own), and the relay only ever sees ciphertext:
//!
//! * Pairing is two factors at the computer. Settings shows a QR code that
//!   holds random topic names and a 256-bit pairing secret (in the URL's
//!   `#fragment`, which browsers never send to a server), and the user picks
//!   a pairing password. The phone needs both: the pairing key is
//!   PBKDF2-SHA256(password, secret). Its first message must then be allowed
//!   in the notch, by someone at this computer. The code expires after
//!   [`PAIR_SECONDS`].
//! * The hello carries a one-time P-256 key; on Allow the computer makes
//!   its own and sends the phone's key sealed under HKDF(ECDH, secret).
//!   So someone who later learns the password and finds the pairing
//!   messages cached on the relay still cannot recover the phone's key.
//! * The computer then gives that phone its own random 256-bit key. Every
//!   message after that is AES-256-GCM under it, bound to the phone's id
//!   and direction, with a counter that must always increase (no replays)
//!   and a time stamp that must be recent.
//! * The phone page keeps its key wrapped by the password, so the password
//!   is asked again whenever the page opens.
//! * A task from the phone runs like a scheduled task: every step asks
//!   first, and "Always allow" is never offered. The question goes to the
//!   phone and shows in the notch too.
//!
//! The pure part ([`Core`]) knows nothing of Tauri so it can be tested on
//! its own; the glue at the bottom connects it to the app.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use ring::{
    aead, agreement, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// PBKDF2 rounds for the pairing password (OWASP's figure for SHA-256).
pub const ROUNDS: u32 = 600_000;
/// How long a pairing code works.
pub const PAIR_SECONDS: u64 = 600;
/// ntfy turns a body over 4 KB into an attachment, so a message is sent
/// in parts of at most this many base64 characters.
pub const CHUNK: usize = 3000;
/// The longest message either side accepts, once reassembled.
pub const MAX_MESSAGE: usize = 64 * 1024;
/// Clocks may differ this much (seconds).
pub const SKEW: u64 = 600;
/// Messages accepted from one phone per minute.
pub const PER_MINUTE: usize = 30;
/// The longest answer sent back. Long answers are cut, with a note.
pub const MAX_ANSWER: usize = 12_000;
pub const DEFAULT_RELAY: &str = "https://ntfy.sh";
pub const DEFAULT_PAGE: &str = "https://kedhareswer.github.io/Agent-desk/remote/";

/* ---------------- crypto ---------------- */

pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    SystemRandom::new()
        .fill(&mut out)
        .map_err(|_| "This computer could not produce random numbers.".to_string())?;
    Ok(out)
}

pub fn derive(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(ROUNDS).expect("rounds"),
        salt,
        password.as_bytes(),
        &mut key,
    );
    key
}

/// nonce (12 bytes) ‖ ciphertext ‖ tag (16 bytes).
pub fn seal(key: &[u8; 32], aad: &str, plain: &[u8], nonce: [u8; 12]) -> Vec<u8> {
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).expect("key"));
    let mut data = plain.to_vec();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(aad.as_bytes()),
        &mut data,
    )
    .expect("seal");
    let mut out = nonce.to_vec();
    out.extend(data);
    out
}

pub fn open(key: &[u8; 32], aad: &str, sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 12 + 16 {
        return None;
    }
    let (nonce, rest) = sealed.split_at(12);
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).ok()?);
    let mut data = rest.to_vec();
    let plain = key
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).ok()?,
            aead::Aad::from(aad.as_bytes()),
            &mut data,
        )
        .ok()?;
    Some(plain.to_vec())
}

/// Additional data: which key, which way. A message cannot be replayed in
/// the other direction or as another phone's.
pub fn aad(device: &str, up: bool) -> String {
    format!("agent-desk/1/{device}/{}", if up { "up" } else { "down" })
}

/* ---------------- envelopes ---------------- */

/// What is published on the relay: one part of one sealed message.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Part {
    pub v: u8,
    /// The phone's id, or "pair" while pairing.
    pub d: String,
    /// Message id, so parts can be put back together.
    pub m: String,
    pub i: usize,
    pub c: usize,
    pub x: String,
}

pub fn split(device: &str, sealed: &[u8]) -> Result<Vec<String>, String> {
    let text = B64.encode(sealed);
    let id = hex(&random::<8>()?);
    let pieces: Vec<&str> = text
        .as_bytes()
        .chunks(CHUNK)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let count = pieces.len().max(1);
    Ok(pieces
        .iter()
        .enumerate()
        .map(|(i, x)| {
            serde_json::to_string(&Part {
                v: 1,
                d: device.into(),
                m: id.clone(),
                i,
                c: count,
                x: (*x).into(),
            })
            .unwrap_or_default()
        })
        .collect())
}

/// Puts parts back together. Incomplete messages are dropped after a
/// minute, and only a few may be open at once.
/// Parts received so far, and when the first one came.
type Pending = (Vec<Option<String>>, Instant);

#[derive(Default)]
pub struct Joiner {
    open: HashMap<(String, String), Pending>,
}

impl Joiner {
    pub fn add(&mut self, part: Part, now: Instant) -> Option<(String, Vec<u8>)> {
        self.open
            .retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(60));
        let max_parts = MAX_MESSAGE * 4 / 3 / CHUNK + 2;
        if part.v != 1 || part.c == 0 || part.c > max_parts || part.i >= part.c {
            return None;
        }
        if part.x.len() > CHUNK || part.d.len() > 40 || part.m.len() > 40 {
            return None;
        }
        if part.c == 1 {
            return Some((part.d, B64.decode(part.x).ok()?));
        }
        if self.open.len() >= 16 && !self.open.contains_key(&(part.d.clone(), part.m.clone())) {
            return None;
        }
        let key = (part.d.clone(), part.m.clone());
        let (slots, _) = self
            .open
            .entry(key.clone())
            .or_insert_with(|| (vec![None; part.c], now));
        if slots.len() != part.c {
            return None;
        }
        // First arrival wins: a copy posted later cannot spoil a message.
        if slots[part.i].is_none() {
            slots[part.i] = Some(part.x);
        }
        if slots.iter().all(Option::is_some) {
            let text: String = slots.iter().flatten().map(String::as_str).collect();
            self.open.remove(&key);
            return Some((part.d, B64.decode(text).ok()?));
        }
        None
    }
}

/* ---------------- stored link ---------------- */

/// `<config>/phone.json`: the relay topics and the linked phones.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Link {
    /// Phones publish here and this computer listens.
    pub up: String,
    /// This computer publishes here and the phones listen.
    pub down: String,
    pub devices: Vec<Device>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// The phone's key, protected for this Windows user (DPAPI).
    pub key: String,
    pub added: u64,
    /// The last counter accepted from the phone.
    pub last_up: u64,
    /// The last counter sent to the phone.
    pub last_down: u64,
}

fn link_path(dir: &Path) -> PathBuf {
    dir.join("phone.json")
}

pub fn load(dir: &Path) -> Link {
    std::fs::read_to_string(link_path(dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, link: &Link) -> Result<(), String> {
    let tmp = dir.join("phone.json.tmp");
    let text = serde_json::to_string_pretty(link).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, link_path(dir)).map_err(|e| e.to_string())
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Keys on disk are protected for this Windows user with DPAPI, so copying
/// phone.json to another account or computer does not copy the link.
#[cfg(windows)]
pub fn protect(key: &[u8; 32]) -> String {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: key.len() as u32,
        pbData: key.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .is_ok();
    if !ok || output.pbData.is_null() {
        return format!("plain:{}", B64.encode(key));
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
    let text = format!("dpapi:{}", B64.encode(bytes));
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
    }
    text
}

#[cfg(windows)]
pub fn unprotect(text: &str) -> Option<[u8; 32]> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    if let Some(plain) = text.strip_prefix("plain:") {
        return B64.decode(plain).ok()?.try_into().ok();
    }
    let data = B64.decode(text.strip_prefix("dpapi:")?).ok()?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .ok()?;
    if output.pbData.is_null() {
        return None;
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
    }
    bytes.try_into().ok()
}

#[cfg(not(windows))]
pub fn protect(key: &[u8; 32]) -> String {
    format!("plain:{}", B64.encode(key))
}

#[cfg(not(windows))]
pub fn unprotect(text: &str) -> Option<[u8; 32]> {
    B64.decode(text.strip_prefix("plain:")?)
        .ok()?
        .try_into()
        .ok()
}

/* ---------------- the protocol ---------------- */

/// A pairing code on screen.
pub struct Pairing {
    pub key: [u8; 32],
    /// The QR code's secret: also the HKDF salt for the key exchange.
    pub secret: [u8; 32],
    pub until: u64,
    /// The phone that answered, waiting for the user's OK at the computer.
    pub asking: Option<String>,
    /// That phone's one-time P-256 public key (65 bytes, uncompressed).
    pub phone_pub: Option<Vec<u8>>,
}

/// HKDF label for the key that seals the phone's own key at pairing.
pub const PAIR_INFO: &str = "agent-desk/1/pair-ecdh";
/// Additional data of that inner box.
pub const BOX_AAD: &str = "agent-desk/1/pair/key";

/// The inner pairing key: HKDF-SHA256 of the ECDH shared secret, salted
/// with the QR code's secret. Only the two ends of the exchange have it;
/// the pairing password alone (or a cached hello) does not give it.
pub fn box_key(shared: &[u8], secret: &[u8]) -> [u8; 32] {
    use ring::hkdf;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, secret).extract(shared);
    let mut out = [0u8; 32];
    prk.expand(&[PAIR_INFO.as_bytes()], hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut out))
        .expect("32 bytes is HKDF-SHA256's output size");
    out
}

/// What an incoming message asks the app to do.
#[derive(Debug, PartialEq)]
pub enum Effect {
    /// A phone with the right password wants to link: ask at the computer.
    PairRequest {
        name: String,
    },
    Task {
        device: String,
        text: String,
    },
    Answer {
        device: String,
        id: u64,
        allow: bool,
    },
    Stop {
        device: String,
    },
    Ping {
        device: String,
    },
}

#[derive(Default)]
pub struct Core {
    pub link: Link,
    pub pairing: Option<Pairing>,
    joiner: Joiner,
    recent: HashMap<String, Vec<Instant>>,
}

impl Core {
    pub fn new(link: Link) -> Self {
        Core {
            link,
            ..Default::default()
        }
    }

    /// Start pairing: new topics the first time, and a fresh secret. The
    /// returned string is the QR code's `#fragment`.
    pub fn pair_start(&mut self, password: &str, relay: &str) -> Result<String, String> {
        if password.chars().count() < 8 {
            return Err("Use a pairing password of at least 8 characters.".into());
        }
        if self.link.up.is_empty() || self.link.down.is_empty() {
            self.link.up = format!("ad-{}", hex(&random::<16>()?));
            self.link.down = format!("ad-{}", hex(&random::<16>()?));
        }
        let secret = random::<32>()?;
        self.pairing = Some(Pairing {
            key: derive(password, &secret),
            secret,
            until: now_secs() + PAIR_SECONDS,
            asking: None,
            phone_pub: None,
        });
        let info = json!({
            "v": 1,
            "r": relay,
            "u": self.link.up,
            "d": self.link.down,
            "s": B64.encode(secret),
        });
        Ok(B64.encode(info.to_string()))
    }

    fn pairing_live(&self) -> Option<&Pairing> {
        self.pairing.as_ref().filter(|p| now_secs() < p.until)
    }

    /// One line from the relay (an ntfy JSON event). Anything that does
    /// not decrypt, repeats, or comes too fast is dropped without a word.
    pub fn incoming(&mut self, line: &str, now: Instant) -> Option<Effect> {
        let event: Value = serde_json::from_str(line).ok()?;
        if event.get("event").and_then(Value::as_str) != Some("message") {
            return None;
        }
        let body = event.get("message").and_then(Value::as_str)?;
        if body.len() > CHUNK + 200 {
            return None;
        }
        let part: Part = serde_json::from_str(body).ok()?;
        // Only parts from a linked phone, or a pairing that is open, are
        // kept, so strangers on the topic cannot fill the joiner.
        let known = if part.d == "pair" {
            self.pairing_live().is_some()
        } else {
            self.link.devices.iter().any(|d| d.id == part.d)
        };
        if !known {
            return None;
        }
        let (device, sealed) = self.joiner.add(part, now)?;
        if device == "pair" {
            let pairing = self.pairing_live()?;
            if pairing.asking.is_some() {
                return None; // one phone at a time
            }
            let plain = open(&pairing.key, &aad("pair", true), &sealed)?;
            let msg: Value = serde_json::from_slice(&plain).ok()?;
            if msg.get("t").and_then(Value::as_str) != Some("hello") || !fresh(&msg) {
                return None;
            }
            // A hello without a one-time key (an older page) is refused:
            // the phone's key is only ever sent through the exchange.
            let phone_pub = B64.decode(msg.get("pub").and_then(Value::as_str)?).ok()?;
            if phone_pub.len() != 65 || phone_pub[0] != 4 {
                return None;
            }
            let name = clean_name(msg.get("name").and_then(Value::as_str).unwrap_or(""));
            let pairing = self.pairing.as_mut()?;
            pairing.asking = Some(name.clone());
            pairing.phone_pub = Some(phone_pub);
            return Some(Effect::PairRequest { name });
        }
        let index = self.link.devices.iter().position(|d| d.id == device)?;
        let key = unprotect(&self.link.devices[index].key)?;
        let plain = open(&key, &aad(&device, true), &sealed)?;
        let msg: Value = serde_json::from_slice(&plain).ok()?;
        let n = msg.get("n").and_then(Value::as_u64)?;
        if n <= self.link.devices[index].last_up || !fresh(&msg) {
            return None;
        }
        let times = self.recent.entry(device.clone()).or_default();
        times.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        if times.len() >= PER_MINUTE {
            return None;
        }
        times.push(now);
        self.link.devices[index].last_up = n;
        match msg.get("t").and_then(Value::as_str)? {
            "task" => {
                let text = msg.get("text").and_then(Value::as_str)?.trim();
                if text.is_empty() || text.chars().count() > 4000 {
                    return None;
                }
                Some(Effect::Task {
                    device,
                    text: text.to_string(),
                })
            }
            "answer" => Some(Effect::Answer {
                device,
                id: msg.get("id").and_then(Value::as_u64)?,
                allow: msg.get("allow").and_then(Value::as_bool)?,
            }),
            "stop" => Some(Effect::Stop { device }),
            "ping" => Some(Effect::Ping { device }),
            _ => None,
        }
    }

    /// The user allowed the phone at the computer: give it its own key.
    /// Returns the parts to publish (sealed with the pairing key).
    pub fn pair_accept(&mut self) -> Result<Vec<String>, String> {
        let pairing = self
            .pairing
            .take()
            .filter(|p| now_secs() < p.until)
            .ok_or("The pairing code expired. Start again.")?;
        let name = pairing.asking.clone().ok_or("No phone is waiting.")?;
        let phone_pub = pairing.phone_pub.clone().ok_or("No phone is waiting.")?;
        // A fresh key exchange: the phone's key goes inside a box only the
        // phone can open, so the pairing password protects nothing lasting.
        let rng = SystemRandom::new();
        let mine = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
            .map_err(|_| "Could not make a pairing key.")?;
        let my_pub = mine
            .compute_public_key()
            .map_err(|_| "Could not make a pairing key.")?;
        let inner_key = agreement::agree_ephemeral(
            mine,
            &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &phone_pub),
            |shared| box_key(shared, &pairing.secret),
        )
        .map_err(|_| "The phone's pairing key was not valid. Start again.")?;
        let key = random::<32>()?;
        let id = hex(&random::<8>()?);
        self.link.devices.push(Device {
            id: id.clone(),
            name,
            key: protect(&key),
            added: now_secs(),
            last_up: 0,
            last_down: 0,
        });
        let inner = json!({"id": id, "key": B64.encode(key)});
        let sealed_box = seal(&inner_key, BOX_AAD, inner.to_string().as_bytes(), random()?);
        let welcome = json!({
            "t": "welcome",
            "pub": B64.encode(my_pub.as_ref()),
            "box": B64.encode(sealed_box),
            "ts": now_secs(),
        });
        let sealed = seal(
            &pairing.key,
            &aad("pair", false),
            welcome.to_string().as_bytes(),
            random()?,
        );
        split("pair", &sealed)
    }

    /// The user said no: tell the phone, and end pairing.
    pub fn pair_refuse(&mut self) -> Result<Vec<String>, String> {
        let Some(pairing) = self.pairing.take() else {
            return Ok(Vec::new());
        };
        let msg = json!({"t": "refused", "ts": now_secs()});
        let sealed = seal(
            &pairing.key,
            &aad("pair", false),
            msg.to_string().as_bytes(),
            random()?,
        );
        split("pair", &sealed)
    }

    /// A message to one phone, sealed with its key and the next counter.
    pub fn seal_for(&mut self, device: &str, mut msg: Value) -> Result<Vec<String>, String> {
        let d = self
            .link
            .devices
            .iter_mut()
            .find(|d| d.id == device)
            .ok_or("That phone is no longer linked.")?;
        let key = unprotect(&d.key).ok_or("This phone's key could not be read.")?;
        d.last_down += 1;
        msg["n"] = json!(d.last_down);
        msg["ts"] = json!(now_secs());
        let sealed = seal(
            &key,
            &aad(device, false),
            msg.to_string().as_bytes(),
            random()?,
        );
        split(device, &sealed)
    }

    pub fn unlink(&mut self, device: &str) {
        self.link.devices.retain(|d| d.id != device);
        if self.link.devices.is_empty() {
            // Nobody is left: new topics next time, so old traffic is moot.
            self.link.up.clear();
            self.link.down.clear();
        }
    }
}

fn fresh(msg: &Value) -> bool {
    msg.get("ts")
        .and_then(Value::as_u64)
        .is_some_and(|ts| now_secs().abs_diff(ts) <= SKEW)
}

fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let name = name.trim();
    if name.is_empty() {
        "Phone".into()
    } else {
        name.into()
    }
}

/// Only https relays, or a local one for development.
pub fn check_relay(relay: &str) -> Result<String, String> {
    let r = relay.trim().trim_end_matches('/');
    let local = r.starts_with("http://127.0.0.1:") || r.starts_with("http://localhost:");
    if (r.starts_with("https://") || local)
        && r.len() < 200
        && r.chars().all(|c| c.is_ascii_graphic())
        && !r.contains(['?', '#', '"', '\''])
    {
        Ok(r.to_string())
    } else {
        Err("The relay must be an https:// address.".into())
    }
}

/// The pairing code as SVG: black on white with its quiet zone, error
/// correction M (a phone camera reads it from a screen at arm's length).
pub fn qr_svg(url: &str) -> Result<String, String> {
    let code = qrcode::QrCode::with_error_correction_level(url.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build())
}

/* ---------------- the relay, through curl ---------------- */

/// curl ships with Windows 10 and later, so the link needs no HTTP or TLS
/// library of its own, and costs nothing while it is off.
fn curl() -> std::process::Command {
    let mut cmd = std::process::Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd
}

/// Publish one part. Bodies go through stdin, never the command line.
pub fn publish(relay: &str, topic: &str, body: &str) -> Result<(), String> {
    use std::io::Write;
    let mut child = curl()
        .args([
            "-sS",
            "-f",
            "-g",
            "--proto",
            "=https,http",
            "-m",
            "20",
            "-X",
            "POST",
            "--data-binary",
            "@-",
        ])
        .arg(format!("{relay}/{topic}"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(body.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("The relay did not accept the message.".into())
    }
}

/// Listen to a topic. Each line of the relay's JSON stream goes to
/// `line`. Returns when the connection ends or `keep` says stop; the
/// child is handed to `started` so it can be killed from outside.
pub fn listen(
    relay: &str,
    topic: &str,
    since: &str,
    started: impl FnOnce(std::process::Child),
    mut line: impl FnMut(&str) -> bool,
) -> Result<(), String> {
    use std::io::BufRead;
    let mut child = curl()
        .args([
            "-sS",
            "-N",
            "-g",
            "--proto",
            "=https,http",
            "--no-buffer",
            "--connect-timeout",
            "15",
        ])
        .arg(format!("{relay}/{topic}/json?since={since}"))
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl: {e}"))?;
    let out = child.stdout.take();
    started(child);
    let Some(out) = out else { return Ok(()) };
    for l in std::io::BufReader::new(out).lines() {
        let Ok(l) = l else { break };
        if !line(&l) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone page's WebCrypto must produce exactly this; see
    /// tests/remote.test.mjs and docs/remote/crypto.js, which made them.
    #[test]
    fn known_answer_vector() {
        let key = derive("correct horse", b"0123456789abcdef0123456789abcdef");
        assert_eq!(
            hex(&key),
            include_str!("../../tests/fixtures/remote-key.txt").trim()
        );
        let sealed = seal(&key, &aad("pair", true), b"{\"t\":\"hello\"}", [7u8; 12]);
        assert_eq!(
            B64.encode(&sealed),
            include_str!("../../tests/fixtures/remote-sealed.txt").trim()
        );
        assert_eq!(
            open(&key, &aad("pair", true), &sealed).unwrap(),
            b"{\"t\":\"hello\"}"
        );
        assert!(open(&key, &aad("pair", false), &sealed).is_none());
        let mut bad = sealed.clone();
        bad[20] ^= 1;
        assert!(open(&key, &aad("pair", true), &bad).is_none());
    }

    #[test]
    fn parts_join_in_any_order() {
        let data: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
        let parts = split("abc", &data).unwrap();
        assert!(parts.len() > 3);
        assert!(parts.iter().all(|p| p.len() < 4000));
        let mut j = Joiner::default();
        let now = Instant::now();
        let mut got = None;
        for p in parts.iter().rev() {
            let part: Part = serde_json::from_str(p).unwrap();
            if let Some(done) = j.add(part, now) {
                got = Some(done);
            }
        }
        assert_eq!(got, Some(("abc".to_string(), data)));
        // Nonsense parts are refused.
        let mut j = Joiner::default();
        let bad = Part {
            v: 1,
            d: "x".into(),
            m: "m".into(),
            i: 5,
            c: 2,
            x: "AA".into(),
        };
        assert!(j.add(bad, now).is_none());
    }

    /// A phone, simulated with the same primitives the page uses.
    struct Phone {
        key: [u8; 32],
        id: String,
        n: u64,
    }

    impl Phone {
        fn send(&mut self, msg: Value) -> Vec<String> {
            self.n += 1;
            let mut msg = msg;
            msg["n"] = json!(self.n);
            msg["ts"] = json!(now_secs());
            let sealed = seal(
                &self.key,
                &aad(&self.id, true),
                msg.to_string().as_bytes(),
                random().unwrap(),
            );
            split(&self.id, &sealed).unwrap()
        }
    }

    fn event(body: &str) -> String {
        json!({"event": "message", "message": body}).to_string()
    }

    fn pair(core: &mut Core, password_on_phone: &str) -> Option<Phone> {
        let fragment = core.pair_start("hunter2-long", "https://ntfy.sh").unwrap();
        let info: Value = serde_json::from_slice(&B64.decode(fragment).unwrap()).unwrap();
        let secret = B64.decode(info["s"].as_str().unwrap()).unwrap();
        let pair_key = derive(password_on_phone, &secret);
        let rng = SystemRandom::new();
        let phone_priv =
            agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
        let phone_pub = phone_priv.compute_public_key().unwrap();
        let hello = json!({"t": "hello", "name": "Pixel\u{7}", "ts": now_secs(),
            "pub": B64.encode(phone_pub.as_ref())});
        let sealed = seal(
            &pair_key,
            &aad("pair", true),
            hello.to_string().as_bytes(),
            random().unwrap(),
        );
        let mut effect = None;
        for p in split("pair", &sealed).unwrap() {
            effect = core.incoming(&event(&p), Instant::now()).or(effect);
        }
        if effect
            != Some(Effect::PairRequest {
                name: "Pixel".into(),
            })
        {
            return None;
        }
        let parts = core.pair_accept().unwrap();
        let mut j = Joiner::default();
        let (_, sealed) = parts
            .iter()
            .find_map(|p| j.add(serde_json::from_str(p).unwrap(), Instant::now()))
            .unwrap();
        let outer: Value =
            serde_json::from_slice(&open(&pair_key, &aad("pair", false), &sealed).unwrap())
                .unwrap();
        // The password's key alone does not reveal the phone's key.
        assert!(outer.get("key").is_none() && outer.get("id").is_none());
        let computer_pub = B64.decode(outer["pub"].as_str().unwrap()).unwrap();
        let inner_key = agreement::agree_ephemeral(
            phone_priv,
            &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &computer_pub),
            |shared| box_key(shared, &secret),
        )
        .unwrap();
        let sealed_box = B64.decode(outer["box"].as_str().unwrap()).unwrap();
        let welcome: Value =
            serde_json::from_slice(&open(&inner_key, BOX_AAD, &sealed_box).unwrap()).unwrap();
        Some(Phone {
            key: B64
                .decode(welcome["key"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap(),
            id: welcome["id"].as_str().unwrap().into(),
            n: 0,
        })
    }

    #[test]
    fn pairing_needs_the_password_and_then_tasks_flow() {
        let mut core = Core::default();
        assert!(core.pair_start("short", DEFAULT_RELAY).is_err());
        assert!(pair(&mut core, "wrong password").is_none());
        let mut phone = pair(&mut core, "hunter2-long").expect("paired");
        assert_eq!(core.link.devices.len(), 1);
        assert!(core.pairing.is_none(), "the code is used up");

        let parts = phone.send(json!({"t": "task", "text": "open github.com"}));
        let got = core.incoming(&event(&parts[0]), Instant::now());
        assert_eq!(
            got,
            Some(Effect::Task {
                device: phone.id.clone(),
                text: "open github.com".into()
            })
        );
        // The same message again is a replay.
        assert_eq!(core.incoming(&event(&parts[0]), Instant::now()), None);

        let parts = phone.send(json!({"t": "answer", "id": 7, "allow": true}));
        assert_eq!(
            core.incoming(&event(&parts[0]), Instant::now()),
            Some(Effect::Answer {
                device: phone.id.clone(),
                id: 7,
                allow: true
            })
        );

        // Replies decrypt on the phone, with increasing counters.
        let out = core
            .seal_for(&phone.id, json!({"t": "done", "text": "Opened"}))
            .unwrap();
        let mut j = Joiner::default();
        let (_, sealed) = j
            .add(serde_json::from_str(&out[0]).unwrap(), Instant::now())
            .unwrap();
        let msg: Value =
            serde_json::from_slice(&open(&phone.key, &aad(&phone.id, false), &sealed).unwrap())
                .unwrap();
        assert_eq!(msg["n"], 1);
        assert_eq!(msg["text"], "Opened");

        // A stranger with the topic but no key gets nowhere.
        let mut stranger = Phone {
            key: [9; 32],
            id: phone.id.clone(),
            n: 100,
        };
        let parts = stranger.send(json!({"t": "task", "text": "rm"}));
        assert_eq!(core.incoming(&event(&parts[0]), Instant::now()), None);

        // Unlinked phones are ignored.
        core.unlink(&phone.id);
        let parts = phone.send(json!({"t": "ping"}));
        assert_eq!(core.incoming(&event(&parts[0]), Instant::now()), None);
    }

    #[test]
    fn floods_are_cut_off() {
        let mut core = Core::default();
        let mut phone = pair(&mut core, "hunter2-long").unwrap();
        let now = Instant::now();
        let accepted = (0..PER_MINUTE + 5)
            .filter(|_| {
                let parts = phone.send(json!({"t": "ping"}));
                core.incoming(&event(&parts[0]), now).is_some()
            })
            .count();
        assert_eq!(accepted, PER_MINUTE);
    }

    #[test]
    fn keys_survive_storage() {
        let key = [42u8; 32];
        assert_eq!(unprotect(&protect(&key)), Some(key));
        assert_eq!(unprotect("dpapi:AAAA"), None);
        assert_eq!(unprotect("nonsense"), None);
    }

    /// publish and listen through the real curl, against a stand-in relay.
    #[test]
    fn curl_transport_round_trip() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        if std::process::Command::new("curl")
            .arg("--version")
            .output()
            .is_err()
        {
            return; // no curl on this machine
        }
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut got = Vec::new();
            for _ in 0..2 {
                let (s, _) = server.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let mut s = s;
                if first.starts_with("GET /up/json?since=123 ") {
                    let stream = "{\"id\":\"a1\",\"event\":\"open\"}\n{\"id\":\"a2\",\"event\":\"message\",\"message\":\"hi\"}\n";
                    write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{stream}").unwrap();
                } else {
                    got.push((first.clone(), String::from_utf8(body).unwrap()));
                    write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                    )
                    .unwrap();
                }
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            got
        });
        let relay = format!("http://127.0.0.1:{port}");
        let mut lines = Vec::new();
        listen(
            &relay,
            "up",
            "123",
            |_| {},
            |l| {
                lines.push(l.to_string());
                true
            },
        )
        .unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("\"message\":\"hi\""));
        publish(&relay, "down", "{\"v\":1}").unwrap();
        let got = handle.join().unwrap();
        assert!(got[0].0.starts_with("POST /down "), "{got:?}");
        assert_eq!(got[0].1, "{\"v\":1}");
    }

    /// The computer's side for tests/remote-e2e.mjs, which drives the real
    /// phone page in a browser against a stand-in relay: pairing, a ping,
    /// a task with a step that needs an OK, and the answer.
    #[test]
    #[ignore = "driven by tests/remote-e2e.mjs"]
    fn pc_side_for_phone_page() {
        let relay = std::env::var("AGENT_DESK_RELAY").expect("AGENT_DESK_RELAY");
        let out = std::env::var("AGENT_DESK_FRAGMENT").expect("AGENT_DESK_FRAGMENT");
        let mut core = Core::default();
        let fragment = core.pair_start("river-stone-42", &relay).unwrap();
        std::fs::write(&out, &fragment).unwrap();
        let (up, down) = (core.link.up.clone(), core.link.down.clone());
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let r = relay.clone();
        std::thread::spawn(move || {
            let _ = listen(
                &r,
                &up,
                &now_secs().to_string(),
                |_| {},
                |l| tx.send(l.to_string()).is_ok(),
            );
        });
        let send = |parts: Vec<String>| {
            for p in parts {
                publish(&relay, &down, &p).unwrap();
            }
        };
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let line = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("the phone page went quiet");
            match core.incoming(&line, Instant::now()) {
                Some(Effect::PairRequest { name }) => {
                    assert_eq!(name, "Pixel 8");
                    send(core.pair_accept().unwrap());
                }
                Some(Effect::Ping { device }) => send(
                    core.seal_for(
                        &device,
                        json!({"t": "status", "busy": false, "computer": "RUST-PC"}),
                    )
                    .unwrap(),
                ),
                Some(Effect::Task { device, text }) => {
                    assert_eq!(text, "open github.com");
                    send(
                        core.seal_for(&device, json!({"t": "started", "text": text}))
                            .unwrap(),
                    );
                    send(
                        core.seal_for(
                            &device,
                            json!({"t": "step", "id": 9, "status": "ask",
                                   "summary": "Open https://github.com", "detail": ""}),
                        )
                        .unwrap(),
                    );
                }
                Some(Effect::Answer { device, id, allow }) => {
                    assert_eq!((id, allow), (9, true));
                    let long = "Opened github.com from Rust. ".repeat(300); // several parts
                    send(
                        core.seal_for(&device, json!({"t": "done", "text": long.trim()}))
                            .unwrap(),
                    );
                    return;
                }
                Some(other) => panic!("unexpected {other:?}"),
                None => {}
            }
        }
    }

    /// A real pairing link fits a QR code. Set AGENT_DESK_QR_OUT to keep it.
    #[test]
    fn strangers_cannot_spoil_or_flood_the_relay() {
        let mut core = Core::default();
        // No pairing open and no phone linked: parts are not even kept.
        let junk = json!({"v":1,"d":"pair","m":"aa","i":0,"c":2,"x":"AAAA"}).to_string();
        assert!(core.incoming(&event(&junk), Instant::now()).is_none());
        assert!(core.joiner.open.is_empty());
        let other = json!({"v":1,"d":"abcd","m":"aa","i":0,"c":2,"x":"AAAA"}).to_string();
        assert!(core.incoming(&event(&other), Instant::now()).is_none());
        assert!(core.joiner.open.is_empty());
        // A later copy of a part cannot replace the first one.
        let mut j = Joiner::default();
        let part = |x: &str, i: usize| Part {
            v: 1,
            d: "p".into(),
            m: "m".into(),
            i,
            c: 2,
            x: x.into(),
        };
        assert!(j.add(part("QUJD", 0), Instant::now()).is_none());
        assert!(j.add(part("WFla", 0), Instant::now()).is_none());
        let (_, bytes) = j.add(part("REVG", 1), Instant::now()).unwrap();
        assert_eq!(bytes, b"ABCDEF");
    }

    #[test]
    fn a_hello_without_a_one_time_key_is_refused() {
        let mut core = Core::default();
        let fragment = core.pair_start("hunter2-long", DEFAULT_RELAY).unwrap();
        let info: Value = serde_json::from_slice(&B64.decode(fragment).unwrap()).unwrap();
        let secret = B64.decode(info["s"].as_str().unwrap()).unwrap();
        let key = derive("hunter2-long", &secret);
        let hello = json!({"t": "hello", "name": "Old page", "ts": now_secs()});
        let sealed = seal(
            &key,
            &aad("pair", true),
            hello.to_string().as_bytes(),
            random().unwrap(),
        );
        for p in split("pair", &sealed).unwrap() {
            assert!(core.incoming(&event(&p), Instant::now()).is_none());
        }
        assert!(core.pair_accept().is_err(), "nothing to allow");
    }

    #[test]
    fn pairing_code_renders() {
        let mut core = Core::default();
        let fragment = core.pair_start("hunter2-long", DEFAULT_RELAY).unwrap();
        let url = format!("{DEFAULT_PAGE}#{fragment}");
        let svg = qr_svg(&url).unwrap();
        assert!(svg.contains("<svg") && svg.contains("#000000") && svg.len() < 200_000);
        if let Ok(out) = std::env::var("AGENT_DESK_QR_OUT") {
            std::fs::write(&out, &svg).unwrap();
            std::fs::write(format!("{out}.url"), &url).unwrap();
        }
    }

    #[test]
    fn relays_must_be_https() {
        assert_eq!(check_relay("https://ntfy.sh/").unwrap(), "https://ntfy.sh");
        assert!(check_relay("http://ntfy.sh").is_err());
        assert!(check_relay("http://127.0.0.1:8080").is_ok());
        assert!(check_relay("https://x.y/?a").is_err());
        assert!(check_relay("file:///c:/").is_err());
    }
}
