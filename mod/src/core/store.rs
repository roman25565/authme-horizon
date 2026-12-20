//! The whitelist, `config/authme/players.json`, and the players held in limbo,
//! `config/authme/limbo.json` (their game mode before the mod made them spectators, so it
//! comes back even after a crash). Both are written whole to a temporary file and renamed
//! over the old one, so a crash mid-write never leaves half a file.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One player of the whitelist.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Player {
    /// The name as issued, with its letter case: a join must match it exactly.
    pub name: String,
    /// SHA-256 (hex) of the player's key. The key itself is never kept.
    pub key_hash: String,
    /// The device hash the client sends (SHA-256 of its device secret, as hex), bound at the
    /// first successful join; `None` until then (and after `/authme reset-device` or a
    /// re-issue).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Unix seconds.
    #[serde(default)]
    pub issued: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_login: Option<u64>,
    /// The address of the last successful join, for `/authme list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ip: Option<String>,
    /// Every device the nick was let in from (12 hex digits), for `/device history`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Seen>,
}

/// One device a nick was let in from.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Seen {
    /// The first 12 hex digits of the device hash.
    pub device: String,
    /// Unix seconds of the first and the last join from it.
    pub first: u64,
    pub last: u64,
    /// How many joins from it.
    #[serde(default)]
    pub joins: u32,
}

/// The short form of a device hash kept in history and attempts.
pub fn short(device: &str) -> String {
    device[..device.len().min(12)].to_owned()
}

impl Player {
    /// Notes a join from `device` in the history.
    pub fn seen(&mut self, device: &str, now: u64) {
        let d = short(device);
        match self.history.iter_mut().find(|s| s.device == d) {
            Some(s) => {
                s.last = now;
                s.joins = s.joins.saturating_add(1);
            }
            None => self.history.push(Seen { device: d, first: now, last: now, joins: 1 }),
        }
    }
}

/// `config/authme/players.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Players {
    #[serde(default = "one")]
    pub version: u32,
    /// By lower-case name.
    #[serde(default)]
    pub players: BTreeMap<String, Player>,
    /// `/authme allow <nick>`: the next join of the nick (lower-case) from a new device re-binds
    /// it, until these Unix seconds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub allows: BTreeMap<String, u64>,
}

/// A refused join, for `/authme attempts` (`config/authme/attempts.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attempt {
    /// Unix seconds.
    pub time: u64,
    /// The nick that was tried.
    pub name: String,
    /// Why it was refused: "other_device" or "too_many".
    pub reason: String,
    /// The first 12 hex digits of the device hash (enough to tell devices apart).
    pub device: String,
    /// The nicks that device is bound to.
    pub device_nicks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
}

/// `config/authme/attempts.json`: the last refused joins, newest last.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attempts {
    #[serde(default)]
    pub attempts: Vec<Attempt>,
}

fn one() -> u32 {
    1
}

impl Players {
    pub fn get(&self, name: &str) -> Option<&Player> {
        self.players.get(&name.to_ascii_lowercase())
    }
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Player> {
        self.players.get_mut(&name.to_ascii_lowercase())
    }
    pub fn insert(&mut self, player: Player) {
        self.players
            .insert(player.name.to_ascii_lowercase(), player);
    }
    pub fn remove(&mut self, name: &str) -> Option<Player> {
        self.players.remove(&name.to_ascii_lowercase())
    }
    /// The nicks bound to the device hash `device` (as issued, sorted).
    pub fn nicks_of_device(&self, device: &str) -> Vec<String> {
        self.players
            .values()
            .filter(|p| p.device.as_deref() == Some(device))
            .map(|p| p.name.clone())
            .collect()
    }
    /// The nicks that were ever let in from a device (12 hex digits), current binding or history.
    pub fn nicks_ever_on(&self, short_device: &str) -> Vec<String> {
        self.players
            .values()
            .filter(|p| {
                p.device.as_deref().is_some_and(|d| short(d) == short_device)
                    || p.history.iter().any(|s| s.device == short_device)
            })
            .map(|p| p.name.clone())
            .collect()
    }
}

/// A player the mod made a spectator: the mode to give back, by UUID (hex).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Limbo {
    #[serde(default)]
    pub game_modes: BTreeMap<String, i32>,
}

pub fn uuid_key(uuid: u128) -> String {
    format!("{uuid:032x}")
}

/// Reads JSON at `path`: the default when the file is missing; an error (never an empty
/// store over a broken file) when it can't be read or parsed.
pub fn load<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes `value` as JSON to `path`, through `path.tmp` and a rename.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = tmp_path(path);
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("authme-store-{}", std::process::id()));
        let path = dir.join("players.json");
        let mut a = Players::default();
        a.insert(Player {
            name: "Roman".into(),
            key_hash: "00".into(),
            device: None,
            issued: 1,
            last_login: None,
            last_ip: None,
            history: Vec::new(),
        });
        save(&path, &a).unwrap();
        let b: Players = load(&path).unwrap();
        assert_eq!(a, b);
        assert!(b.get("ROMAN").is_some());
        assert!(!tmp_path(&path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_is_empty_broken_is_error() {
        let dir = std::env::temp_dir().join(format!("authme-store2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let a: Players = load(&dir.join("none.json")).unwrap();
        assert!(a.players.is_empty());
        fs::write(dir.join("bad.json"), "{not json").unwrap();
        assert!(load::<Players>(&dir.join("bad.json")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
