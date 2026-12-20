//! The client half: once per join, send `authme:hello` with the key shipped in the modpack and
//! the hash of this device's secret. No work per tick, except a few retries while a hello could
//! not be sent yet.
//!
//! - The key: `<game dir>/config/horizon-auth.key` (the file `/authme issue` wrote on the
//!   server, renamed), found through `Host::instance_dir`. The API's `config_files()` service
//!   only reaches `config/authme*` names, so `std::fs` reads it.
//! - The device secret: 32 random bytes, made on the first run, kept OUTSIDE the game folder
//!   so copying the modpack to another computer doesn't copy it: `%APPDATA%/horizon-auth/
//!   device.id` on Windows, `$HOME/.horizon-auth/device.id` elsewhere. Only its SHA-256 is
//!   sent.

use crate::core::crypto;
use crate::{HELLO, PROTOCOL, lock};
use mod_api::{ClientHost, Host, PayloadBytes, PayloadId};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// A hello that could not be sent yet: the bytes, ticks to the next try, tries left.
static RETRY: Mutex<Option<(Vec<u8>, u32, u32)>> = Mutex::new(None);
static RETRYING: AtomicBool = AtomicBool::new(false);
const RETRY_EVERY: u32 = 20;
const RETRIES: u32 = 10;

fn key_path(host: &dyn Host) -> PathBuf {
    host.instance_dir().join("config").join("horizon-auth.key")
}

fn device_path() -> Option<PathBuf> {
    if cfg!(windows) {
        let appdata = std::env::var_os("APPDATA")?;
        Some(
            PathBuf::from(appdata)
                .join("horizon-auth")
                .join("device.id"),
        )
    } else {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join(".horizon-auth").join("device.id"))
    }
}

/// This device's secret (hex in the file), made on the first run.
fn device_secret() -> Result<Vec<u8>, String> {
    let path = device_path().ok_or("no APPDATA/HOME folder")?;
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(bytes) = hex::decode(text.trim())
        && bytes.len() >= 16
    {
        return Ok(bytes);
    }
    let secret = crypto::random_bytes()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&path, hex::encode(secret)).map_err(|e| format!("{}: {e}", path.display()))?;
    log::info!("[AuthMe] a new device id was made in {}", path.display());
    Ok(secret.to_vec())
}

/// The key sent when the game folder has none (32 zeros: a valid shape no issued key has).
const NO_KEY: &str = "00000000000000000000000000000000";

/// The hello's bytes, or why there is none. Never logs the key.
fn hello(host: &dyn Host) -> Result<Vec<u8>, String> {
    let path = key_path(host);
    // No key file: a server in "device" mode (the default since 0.5) needs none, so the hello
    // carries a placeholder key and only the device counts there.
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let key = match text.trim() {
        k if crypto::valid_key(k) => k,
        "" => NO_KEY,
        _ => return Err(format!("{}: not a key", path.display())),
    };
    let device = crypto::sha256(&device_secret()?);
    let mut bytes = Vec::with_capacity(crate::HELLO_LEN);
    bytes.push(PROTOCOL);
    bytes.extend_from_slice(key.as_bytes());
    bytes.extend_from_slice(&device);
    Ok(bytes)
}

fn send(host: &mut dyn ClientHost, bytes: Vec<u8>) -> Result<(), Vec<u8>> {
    match host.send_payload_to_server(&PayloadId(HELLO.into()), PayloadBytes(bytes.clone())) {
        Ok(_) => Ok(()),
        Err(_) => Err(bytes),
    }
}

/// The client joined a server (or a world): send the hello. A server without the mod
/// (or single player) simply doesn't take it.
pub fn joined(host: &mut dyn ClientHost) {
    forget();
    let bytes = match hello(&*host) {
        Ok(b) => b,
        Err(e) => {
            // Not an error in single player or on a server without AuthMe.
            log::info!("[AuthMe] no hello sent: {e}");
            return;
        }
    };
    if let Err(bytes) = send(host, bytes) {
        *lock(&RETRY) = Some((bytes, RETRY_EVERY, RETRIES));
        RETRYING.store(true, Ordering::Relaxed);
    }
}

/// A client tick: one atomic load unless a hello waits for another try.
pub fn retry(host: &mut dyn ClientHost) {
    if !RETRYING.load(Ordering::Relaxed) {
        return;
    }
    let mut g = lock(&RETRY);
    let Some((bytes, wait, left)) = g.as_mut() else {
        RETRYING.store(false, Ordering::Relaxed);
        return;
    };
    if *wait > 0 {
        *wait -= 1;
        return;
    }
    let (bytes, left) = (std::mem::take(bytes), *left);
    *g = None;
    drop(g);
    match send(host, bytes) {
        Ok(()) => RETRYING.store(false, Ordering::Relaxed),
        Err(bytes) if left > 1 => *lock(&RETRY) = Some((bytes, RETRY_EVERY, left - 1)),
        Err(_) => {
            // The server doesn't take it (no AuthMe there, or an old version).
            RETRYING.store(false, Ordering::Relaxed);
        }
    }
}

/// Leaving: drop a hello not sent.
pub fn forget() {
    *lock(&RETRY) = None;
    RETRYING.store(false, Ordering::Relaxed);
}
