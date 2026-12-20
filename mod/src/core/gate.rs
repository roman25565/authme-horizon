//! The rules: who is held, the key check, the admin commands, the timeout. No game types: the
//! glue (`lib.rs`) feeds it the hooks and carries out the [`Effect`]s it returns.
//!
//! A joining player is held (spectator, blindness, frozen, no chat, commands or clicks) until
//! their client's `authme:hello` brings a key whose SHA-256 is theirs in `players.json`, from
//! the device bound to it (the first device that joins with the key is bound). A player not in
//! `players.json` is refused at login; a wrong key, another device or no hello in time kicks.

use super::config::Config;
use super::crypto;
use super::store::{self, Attempt, Attempts, Limbo, Player, Players, uuid_key};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The mod's texts, in Ukrainian; `i18n_table.rs` has them in English and Russian too.
pub mod msg {
    pub const NOT_LISTED: &str =
        "Вас немає в списку гравців цього сервера. Зверніться до адміністрації.";
    pub const NAME_CASE: &str = "Нік треба писати так, як його видано:";
    pub const BAD_NAME: &str = "Недопустимий нік.";
    pub const ALREADY_ONLINE: &str = "Гравець з цим ніком уже на сервері.";
    pub const NO_HELLO: &str = "Клієнт не надіслав ключ доступу. Встановіть збірку сервера з файлом config/horizon-auth.key і зайдіть знову.";
    pub const BAD_KEY: &str = "Невірний ключ доступу. Зверніться до адміністрації.";
    pub const OTHER_DEVICE: &str =
        "Цей ключ прив'язаний до іншого пристрою, зверніться до адміністрації";
    pub const REVOKED: &str = "Ваш доступ змінено адміністрацією. Зверніться до адміністрації.";
    pub const NO_HELLO_DEVICE: &str = "Сюди заходять лише з клієнтом Horizon і збіркою сервера (моди authme і serverkeys). Ванільний клієнт не пускається.";
    pub const OTHER_DEVICE_NICK: &str =
        "Цей нік прив'язаний до іншого комп'ютера. Якщо це ваш нік, напишіть адміністрації.";
    pub const TOO_MANY: &str = "З цього комп'ютера вже зареєстровано забагато ніків. Зверніться до адміністрації.";
    pub const WAIT: &str = "Зачекайте: перевіряється ключ доступу...";
    pub const BROKEN: &str =
        "Сервер не може прочитати список гравців. Зверніться до адміністрації.";
}

/// How a line to a player looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Bad,
}

/// What the glue does for the rules.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// A chat line to one player.
    Tell(u128, String, Tone),
    /// A line on the server console (and the log). Never holds a key.
    Console(String),
    /// A line only for whoever ran the admin command (a player or the console's command
    /// feedback), never written to the log: it holds a key.
    Secret(Option<u128>, String),
    /// A line to whoever ran the admin command (`None`: the console).
    Reply(Option<u128>, String),
    /// A command run as the server, at the next server tick.
    Command(String),
    /// Disconnect the player with this reason (Ukrainian; the glue adds the translation).
    Kick(u128, String),
    /// A line to every operator online (admin_level and up) and the console.
    NotifyOps(String),
}

/// A player on the server, as the server tick sees them.
#[derive(Clone, Debug, PartialEq)]
pub struct Online {
    pub uuid: u128,
    pub name: String,
    pub dimension: String,
    pub position: [f64; 3],
    pub game_mode: i32,
    pub entity_id: i32,
}

#[derive(Debug)]
struct Session {
    name: String,
    authed: bool,
    /// When the wait for the hello started (ms, the tick clock); `None` until the first tick.
    since: Option<u64>,
    limbo_applied: bool,
    anchor: Option<(String, [f64; 3])>,
    kicked: bool,
}

pub struct Gate {
    dir: PathBuf,
    pub config: Config,
    players: Players,
    limbo: Limbo,
    attempts: Attempts,
    /// `players.json` could not be read: nothing is written over it, nobody gets in.
    broken: Option<String>,
    sessions: HashMap<u128, Session>,
    /// Entity ids of the players held: their damage is refused both ways.
    protected: HashSet<i32>,
}

/// A name that may go into a server command and a file name: letters, digits and `_`, 1 to 16.
pub fn safe_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn safe_dimension(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= 128
        && d.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_:./-".contains(c))
}

fn mode_name(mode: i32) -> &'static str {
    match mode {
        1 => "creative",
        2 => "adventure",
        3 => "spectator",
        _ => "survival",
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `YYYY-MM-DD hh:mm UTC`.
pub fn format_time(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}

impl Gate {
    /// Loads `dir/config.toml` (writing the defaults when missing), `players.json` and
    /// `limbo.json`.
    pub fn open(dir: &Path) -> (Self, Vec<Effect>) {
        let mut gate = Gate {
            dir: dir.to_owned(),
            config: Config::default(),
            players: Players::default(),
            limbo: Limbo::default(),
            attempts: Attempts::default(),
            broken: None,
            sessions: HashMap::new(),
            protected: HashSet::new(),
        };
        let effects = gate.reload();
        (gate, effects)
    }

    /// Reads the files again (`/authme reload`). Sessions stay as they are.
    pub fn reload(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        let config_path = self.dir.join("config.toml");
        match std::fs::read_to_string(&config_path) {
            Ok(text) => match Config::parse(&text) {
                Ok(c) => self.config = c,
                Err(e) => out.push(Effect::Console(format!(
                    "[AuthMe] {}: {e}; keeping the previous settings",
                    config_path.display()
                ))),
            },
            Err(_) => {
                let _ = std::fs::create_dir_all(&self.dir);
                if let Err(e) = std::fs::write(&config_path, self.config.to_toml()) {
                    out.push(Effect::Console(format!(
                        "[AuthMe] {}: {e}",
                        config_path.display()
                    )));
                }
            }
        }
        match store::load::<Players>(&self.dir.join("players.json")) {
            Ok(p) => {
                self.players = p;
                self.broken = None;
            }
            Err(e) => {
                out.push(Effect::Console(format!(
                    "[AuthMe] CANNOT READ players.json ({e}). Nobody can join until it is fixed and /authme reload is run."
                )));
                self.broken = Some(e);
            }
        }
        if let Ok(a) = store::load::<Attempts>(&self.dir.join("attempts.json")) {
            self.attempts = a;
        }
        match store::load::<Limbo>(&self.dir.join("limbo.json")) {
            Ok(l) => self.limbo = l,
            Err(e) => out.push(Effect::Console(format!("[AuthMe] {e}"))),
        }
        out.push(Effect::Console(format!(
            "[AuthMe] AuthMe for Horizon {VERSION} ({}): {} players",
            if self.config.by_device() { "nick bound to a device" } else { "key + device" },
            self.players.players.len()
        )));
        out
    }

    fn save_players(&mut self, out: &mut Vec<Effect>) -> bool {
        if self.broken.is_some() {
            out.push(Effect::Console(
                "[AuthMe] players.json not saved: the file could not be read".into(),
            ));
            return false;
        }
        match store::save(&self.dir.join("players.json"), &self.players) {
            Ok(()) => true,
            Err(e) => {
                out.push(Effect::Console(format!("[AuthMe] {e}")));
                false
            }
        }
    }

    fn save_limbo(&mut self, out: &mut Vec<Effect>) {
        if let Err(e) = store::save(&self.dir.join("limbo.json"), &self.limbo) {
            out.push(Effect::Console(format!("[AuthMe] {e}")));
        }
    }

    /// Whether `uuid` passed the check. Unknown players have not.
    pub fn is_authed(&self, uuid: u128) -> bool {
        self.sessions.get(&uuid).is_some_and(|s| s.authed)
    }

    /// Someone is waiting for their check: the tick has work.
    pub fn any_pending(&self) -> bool {
        self.sessions.values().any(|s| !s.authed)
    }

    /// Whether the entity with this id is a player not yet checked.
    pub fn is_protected(&self, entity: i32) -> bool {
        entity != 0 && self.protected.contains(&entity)
    }

    // ---- joining ---------------------------------------------------------------------------

    /// Before a player is placed: `Err(reason)` refuses them (Ukrainian).
    pub fn check_login(&self, uuid: u128, name: &str) -> Result<(), String> {
        if self.broken.is_some() {
            return Err(msg::BROKEN.into());
        }
        if !safe_name(name) {
            return Err(msg::BAD_NAME.into());
        }
        // A logged-in player keeps their place: a second login under the name is refused
        // (offline mode would let anyone kick anyone).
        if self.is_authed(uuid) {
            return Err(msg::ALREADY_ONLINE.into());
        }
        match self.players.get(name) {
            // Device mode: a new nick is bound by its first hello.
            None if self.config.by_device() => Ok(()),
            None => Err(msg::NOT_LISTED.into()),
            Some(p) if p.name != name => Err(format!("{} {}", msg::NAME_CASE, p.name)),
            Some(_) => Ok(()),
        }
    }

    /// The player joined: held until their hello.
    pub fn joined(&mut self, uuid: u128, name: &str) {
        if self.sessions.get(&uuid).is_some_and(|s| s.name == name) {
            return;
        }
        self.sessions.insert(
            uuid,
            Session {
                name: name.to_owned(),
                authed: false,
                since: None,
                limbo_applied: false,
                anchor: None,
                kicked: false,
            },
        );
    }

    pub fn left(&mut self, uuid: u128) {
        // A limbo record stays: the player's file was saved as a spectator, and the mode comes
        // back when they next pass the check.
        self.sessions.remove(&uuid);
    }

    /// Undoes the limbo of a player who passed.
    fn release(&mut self, uuid: u128, name: &str, out: &mut Vec<Effect>) {
        if !safe_name(name) {
            return;
        }
        if let Some(mode) = self.limbo.game_modes.remove(&uuid_key(uuid)) {
            out.push(Effect::Command(format!(
                "gamemode {} {name}",
                mode_name(mode)
            )));
            self.save_limbo(out);
        }
        if self.config.apply_blindness {
            out.push(Effect::Command(format!(
                "effect clear {name} minecraft:blindness"
            )));
        }
    }

    fn kick(&mut self, uuid: u128, reason: &str, out: &mut Vec<Effect>) {
        if let Some(s) = self.sessions.get_mut(&uuid) {
            if s.kicked {
                return;
            }
            s.kicked = true;
        }
        out.push(Effect::Kick(uuid, reason.to_owned()));
    }

    // ---- the hello -------------------------------------------------------------------------

    /// The client of `uuid` sent its key's hash and its device's hash (both hex SHA-256).
    /// `name` is the player's name now. `ip` is where they connect from.
    pub fn hello(
        &mut self,
        uuid: u128,
        name: &str,
        key_hash: &str,
        device: &str,
        ip: Option<String>,
    ) -> Vec<Effect> {
        let mut out = Vec::new();
        let Some(s) = self.sessions.get(&uuid) else {
            // Joined before the mod saw it: the tick adds the session; the client sends once,
            // so take it now.
            self.joined(uuid, name);
            return self.hello(uuid, name, key_hash, device, ip);
        };
        if s.authed || s.kicked {
            return out;
        }
        if self.broken.is_some() {
            self.kick(uuid, msg::BROKEN, &mut out);
            return out;
        }
        if self.config.by_device() {
            if !self.hello_device(uuid, name, device, ip, &mut out) {
                return out;
            }
            if let Some(s) = self.sessions.get_mut(&uuid) {
                s.authed = true;
                s.limbo_applied = false;
                s.anchor = None;
            }
            self.release(uuid, name, &mut out);
            out.push(Effect::Console(format!("[AuthMe] {name} checked")));
            return out;
        }
        let Some(p) = self.players.get(name).filter(|p| p.name == name) else {
            out.push(Effect::Console(format!(
                "[AuthMe] {name}: not in players.json, kicked"
            )));
            self.kick(uuid, msg::NOT_LISTED, &mut out);
            return out;
        };
        if !crypto::ct_eq(&p.key_hash, key_hash) {
            out.push(Effect::Console(format!(
                "[AuthMe] {name}: wrong key, kicked"
            )));
            self.kick(uuid, msg::BAD_KEY, &mut out);
            return out;
        }
        let bound = p.device.clone();
        match bound {
            Some(d) if !crypto::ct_eq(&d, device) => {
                self.report(name, "other_device", device, ip, &mut out);
                self.kick(uuid, msg::OTHER_DEVICE, &mut out);
                return out;
            }
            first => {
                let now = now_secs();
                if let Some(p) = self.players.get_mut(name) {
                    if first.is_none() {
                        p.device = Some(device.to_owned());
                    }
                    p.seen(device, now);
                    p.last_login = Some(now);
                    if ip.is_some() {
                        p.last_ip = ip;
                    }
                }
                self.save_players(&mut out);
                if first.is_none() {
                    out.push(Effect::Console(format!("[AuthMe] {name}: device bound")));
                }
            }
        }
        if let Some(s) = self.sessions.get_mut(&uuid) {
            s.authed = true;
            s.limbo_applied = false;
            s.anchor = None;
        }
        self.release(uuid, name, &mut out);
        out.push(Effect::Console(format!("[AuthMe] {name} checked")));
        out
    }

    /// Device mode: the nick's device check. `true` lets the player in (bound now or before).
    fn hello_device(
        &mut self,
        uuid: u128,
        name: &str,
        device: &str,
        ip: Option<String>,
        out: &mut Vec<Effect>,
    ) -> bool {
        let now = now_secs();
        let key = name.to_ascii_lowercase();
        let bound = match self.players.get(name) {
            Some(p) if p.name != name => {
                let why = format!("{} {}", msg::NAME_CASE, p.name);
                self.kick(uuid, &why, out);
                return false;
            }
            Some(p) => Some(p.device.clone()),
            None => None,
        };
        match bound {
            // A new nick: bound to this device, unless the device owns too many already.
            None => {
                let others = self.players.nicks_of_device(device);
                let max = self.config.max_accounts_per_device as usize;
                if max > 0 && others.len() >= max {
                    self.report(name, "too_many", device, ip, out);
                    self.kick(uuid, msg::TOO_MANY, out);
                    return false;
                }
                self.players.insert(Player {
                    name: name.to_owned(),
                    key_hash: String::new(),
                    device: Some(device.to_owned()),
                    issued: now,
                    last_login: Some(now),
                    last_ip: ip,
                    history: vec![store::Seen { device: store::short(device), first: now, last: now, joins: 1 }],
                });
                self.save_players(out);
                out.push(Effect::Console(format!("[AuthMe] {name}: new nick, bound to its device")));
                if !others.is_empty() {
                    out.push(Effect::NotifyOps(format!(
                        "[AuthMe] Новий нік {name} з пристрою, на якому вже є: {}",
                        others.join(", ")
                    )));
                }
                true
            }
            Some(d) => {
                let same = d.as_deref().is_some_and(|d| crypto::ct_eq(d, device));
                let allowed = self.players.allows.get(&key).is_some_and(|until| *until >= now);
                if !same && d.is_some() && !allowed {
                    self.report(name, "other_device", device, ip, out);
                    self.kick(uuid, msg::OTHER_DEVICE_NICK, out);
                    return false;
                }
                if let Some(p) = self.players.get_mut(name) {
                    if !same {
                        p.device = Some(device.to_owned());
                    }
                    p.seen(device, now);
                    p.last_login = Some(now);
                    if ip.is_some() {
                        p.last_ip = ip;
                    }
                }
                if !same {
                    self.players.allows.remove(&key);
                    out.push(Effect::Console(format!(
                        "[AuthMe] {name}: {}",
                        if d.is_some() { "re-bound to a new device (/authme allow)" } else { "device bound" }
                    )));
                }
                self.save_players(out);
                true
            }
        }
    }

    /// A refused join from a device that isn't the nick's: the console, the operators online and
    /// `attempts.json` (the last 500) learn which nick was tried and which nicks that device owns.
    fn report(&mut self, name: &str, reason: &str, device: &str, ip: Option<String>, out: &mut Vec<Effect>) {
        let nicks = self.players.nicks_of_device(device);
        let owner = if nicks.is_empty() {
            "пристрій без жодного ніка".to_owned()
        } else {
            format!("пристрій гравця {}", nicks.join(", "))
        };
        let why = if reason == "too_many" { "забагато ніків з одного пристрою" } else { "нік прив'язаний до іншого пристрою" };
        out.push(Effect::NotifyOps(format!("[AuthMe] Спроба входу як {name}: {owner} ({why}), не пущено")));
        out.push(Effect::Console(format!(
            "[AuthMe] {name}: refused ({reason}); device {} owns [{}]{}",
            &device[..device.len().min(12)],
            nicks.join(", "),
            ip.as_deref().map_or_else(String::new, |i| format!(", from {i}"))
        )));
        self.attempts.attempts.push(Attempt {
            time: now_secs(),
            name: name.to_owned(),
            reason: reason.to_owned(),
            device: device[..device.len().min(12)].to_owned(),
            device_nicks: nicks,
            ip,
        });
        let n = self.attempts.attempts.len();
        if n > 500 {
            self.attempts.attempts.drain(..n - 500);
        }
        if let Err(e) = store::save(&self.dir.join("attempts.json"), &self.attempts) {
            out.push(Effect::Console(format!("[AuthMe] {e}")));
        }
    }

    // ---- the tick (gated by the glue: only while someone is held) ----------------------------

    /// With the clock in ms and the players on the server.
    pub fn tick(&mut self, now_ms: u64, players: &[Online]) -> Vec<Effect> {
        let mut out = Vec::new();
        self.protected.clear();
        let c = self.config.clone();
        // Sessions of players no longer on (a leave the mod never heard).
        self.sessions
            .retain(|u, _| players.iter().any(|p| p.uuid == *u));
        for p in players {
            if !self.sessions.contains_key(&p.uuid) {
                self.joined(p.uuid, &p.name);
            }
            let Some(s) = self.sessions.get_mut(&p.uuid) else {
                continue;
            };
            if s.authed {
                continue;
            }
            self.protected.insert(p.entity_id);
            let since = *s.since.get_or_insert(now_ms);
            if !safe_name(&p.name) {
                continue;
            }
            let name = &p.name;
            if !s.limbo_applied {
                s.limbo_applied = true;
                s.anchor = Some((p.dimension.clone(), p.position));
                if c.limbo_spectator {
                    let key = uuid_key(p.uuid);
                    if !self.limbo.game_modes.contains_key(&key) {
                        self.limbo.game_modes.insert(key, p.game_mode);
                        if let Err(e) = store::save(&self.dir.join("limbo.json"), &self.limbo) {
                            out.push(Effect::Console(format!("[AuthMe] {e}")));
                        }
                    }
                    if p.game_mode != 3 {
                        out.push(Effect::Command(format!("gamemode spectator {name}")));
                    }
                }
                if c.apply_blindness {
                    out.push(Effect::Command(format!(
                        "effect give {name} minecraft:blindness infinite 0 true"
                    )));
                }
                continue;
            }
            if c.limbo_spectator && p.game_mode != 3 {
                out.push(Effect::Command(format!("gamemode spectator {name}")));
            }
            if c.freeze
                && let Some((dim, [x, y, z])) = &s.anchor
            {
                let [px, py, pz] = p.position;
                let far = (px - x).powi(2) + (py - y).powi(2) + (pz - z).powi(2)
                    > c.allowed_movement_radius.powi(2);
                if (far || *dim != p.dimension) && safe_dimension(dim) {
                    out.push(Effect::Command(format!(
                        "execute in {dim} run tp {name} {x:.3} {y:.3} {z:.3}"
                    )));
                }
            }
            if c.hello_timeout_secs > 0
                && now_ms.saturating_sub(since) >= u64::from(c.hello_timeout_secs) * 1000
            {
                out.push(Effect::Console(format!(
                    "[AuthMe] {name}: no key in time, kicked"
                )));
                let why = if c.by_device() { msg::NO_HELLO_DEVICE } else { msg::NO_HELLO };
                self.kick(p.uuid, why, &mut out);
            }
        }
        out
    }

    // ---- /authme ---------------------------------------------------------------------------

    /// The online player with this name, if any.
    fn online_uuid(&self, name: &str) -> Option<u128> {
        self.sessions
            .iter()
            .find(|(_, s)| s.name.eq_ignore_ascii_case(name))
            .map(|(u, _)| *u)
    }

    /// `/authme ...` from an operator (`actor`) or the console (`None`), `args` after `authme`.
    pub fn admin(&mut self, actor: Option<u128>, args: &[&str]) -> Vec<Effect> {
        let mut out = Vec::new();
        let reply = |out: &mut Vec<Effect>, s: String| out.push(Effect::Reply(actor, s));
        let sub = args
            .first()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let nick = args.get(1).copied().unwrap_or("");
        let sub = if sub == "reset" { "reset-device".to_owned() } else { sub };
        let needs_nick = matches!(sub.as_str(), "issue" | "revoke" | "reset-device" | "allow" | "info" | "history");
        if needs_nick && !safe_name(nick) {
            reply(
                &mut out,
                format!("[AuthMe] /authme {sub} <нік>: нік з 1-16 символів a-z, A-Z, 0-9, _"),
            );
            return out;
        }
        match sub.as_str() {
            "issue" => {
                let key = match crypto::new_key() {
                    Ok(k) => k,
                    Err(e) => {
                        reply(&mut out, format!("[AuthMe] {e}"));
                        return out;
                    }
                };
                let reissue = self.players.get(nick).is_some();
                let history = self.players.get(nick).map(|p| p.history.clone()).unwrap_or_default();
                self.players.insert(Player {
                    name: nick.to_owned(),
                    key_hash: crypto::sha256_hex(key.as_bytes()),
                    device: None,
                    issued: now_secs(),
                    last_login: None,
                    last_ip: None,
                    history,
                });
                if !self.save_players(&mut out) {
                    reply(
                        &mut out,
                        "[AuthMe] players.json не збережено, ключ не видано.".into(),
                    );
                    return out;
                }
                let dir = self.dir.join("issued");
                let path = dir.join(format!("{nick}.key"));
                let written = std::fs::create_dir_all(&dir)
                    .and_then(|()| std::fs::write(&path, format!("{key}\n")));
                match written {
                    Ok(()) => reply(
                        &mut out,
                        format!(
                            "[AuthMe] Ключ для {nick} записано у {}. Покладіть цей файл у збірку як config/horizon-auth.key.",
                            path.display()
                        ),
                    ),
                    Err(e) => reply(&mut out, format!("[AuthMe] {}: {e}", path.display())),
                }
                out.push(Effect::Secret(
                    actor,
                    format!("[AuthMe] Ключ {nick}: {key}"),
                ));
                out.push(Effect::Console(format!(
                    "[AuthMe] key {} for {nick}",
                    if reissue { "re-issued" } else { "issued" }
                )));
                if reissue && let Some(u) = self.online_uuid(nick) {
                    self.kick(u, msg::REVOKED, &mut out);
                }
            }
            "revoke" => {
                if self.players.remove(nick).is_some() {
                    self.save_players(&mut out);
                    let _ =
                        std::fs::remove_file(self.dir.join("issued").join(format!("{nick}.key")));
                    reply(&mut out, format!("[AuthMe] {nick}: доступ відкликано."));
                    out.push(Effect::Console(format!("[AuthMe] {nick}: revoked")));
                    if let Some(u) = self.online_uuid(nick) {
                        self.kick(u, msg::REVOKED, &mut out);
                    }
                } else {
                    reply(&mut out, format!("[AuthMe] {nick}: немає в списку."));
                }
            }
            "reset-device" => match self.players.get_mut(nick) {
                Some(p) => {
                    p.device = None;
                    self.save_players(&mut out);
                    reply(
                        &mut out,
                        format!(
                            "[AuthMe] {nick}: прив'язку до пристрою скинуто; наступний вхід прив'яже новий пристрій."
                        ),
                    );
                    out.push(Effect::Console(format!("[AuthMe] {nick}: device reset")));
                }
                None => reply(&mut out, format!("[AuthMe] {nick}: немає в списку.")),
            },
            "allow" => {
                let until = now_secs() + u64::from(self.config.allow_minutes) * 60;
                self.players.allows.insert(nick.to_ascii_lowercase(), until);
                self.save_players(&mut out);
                reply(
                    &mut out,
                    format!(
                        "[AuthMe] {nick}: наступний вхід з нового пристрою протягом {} хв прив'яже нік до нього.",
                        self.config.allow_minutes
                    ),
                );
                out.push(Effect::Console(format!("[AuthMe] {nick}: re-bind allowed")));
            }
            "info" => match self.players.get(nick) {
                Some(p) => {
                    let others = p
                        .device
                        .as_deref()
                        .map(|d| self.players.nicks_of_device(d))
                        .unwrap_or_default();
                    let line = format!(
                        "[AuthMe] {}: пристрій {}, з'явився {}, останній вхід {}{}; ніки цього пристрою: {}{}",
                        p.name,
                        p.device.as_deref().map_or("не прив'язано".to_owned(), |d| d[..d.len().min(12)].to_owned()),
                        format_time(p.issued),
                        p.last_login.map_or_else(|| "ніколи".to_owned(), format_time),
                        p.last_ip.as_deref().map_or_else(String::new, |ip| format!(" ({ip})")),
                        if others.is_empty() { "—".to_owned() } else { others.join(", ") },
                        if self.players.allows.contains_key(&nick.to_ascii_lowercase()) { "; дозволено перев'язати" } else { "" },
                    );
                    reply(&mut out, line);
                }
                None => reply(&mut out, format!("[AuthMe] {nick}: немає в списку.")),
            },
            "history" => match self.players.get(nick) {
                Some(p) => {
                    let name = p.name.clone();
                    let hist = p.history.clone();
                    reply(&mut out, format!("[AuthMe] {name}: пристроїв {}", hist.len()));
                    let mut devs: Vec<String> = Vec::new();
                    for s in &hist {
                        let others: Vec<String> =
                            self.players.nicks_ever_on(&s.device).into_iter().filter(|n| *n != name).collect();
                        reply(
                            &mut out,
                            format!(
                                "  {} — входів {}, перший {}, останній {}; інші ніки з нього: {}",
                                s.device,
                                s.joins,
                                format_time(s.first),
                                format_time(s.last),
                                if others.is_empty() { "—".to_owned() } else { others.join(", ") }
                            ),
                        );
                        devs.push(s.device.clone());
                    }
                    let tried: Vec<String> = self
                        .attempts
                        .attempts
                        .iter()
                        .rev()
                        .filter(|a| a.name.eq_ignore_ascii_case(&name) || devs.contains(&a.device))
                        .take(10)
                        .map(|a| {
                            format!(
                                "  {} — спроба як {} з пристрою {} ({})",
                                format_time(a.time),
                                a.name,
                                a.device,
                                if a.reason == "too_many" { "забагато ніків" } else { "чужий пристрій" }
                            )
                        })
                        .collect();
                    reply(&mut out, format!("[AuthMe] Відмовлені спроби з ним пов'язані: {}", tried.len()));
                    for l in tried {
                        reply(&mut out, l);
                    }
                }
                None => reply(&mut out, format!("[AuthMe] {nick}: немає в списку.")),
            },
            "attempts" => {
                let list = &self.attempts.attempts;
                reply(&mut out, format!("[AuthMe] Відмовлених входів: {} (останні 10)", list.len()));
                let lines: Vec<String> = list
                    .iter()
                    .rev()
                    .take(10)
                    .map(|a| {
                        format!(
                            "{} — {}: {} ({}){}",
                            format_time(a.time),
                            a.name,
                            if a.device_nicks.is_empty() { "невідомий пристрій".to_owned() } else { format!("пристрій {}", a.device_nicks.join(", ")) },
                            if a.reason == "too_many" { "забагато ніків" } else { "чужий пристрій" },
                            a.ip.as_deref().map_or_else(String::new, |ip| format!(", {ip}"))
                        )
                    })
                    .collect();
                for l in lines {
                    reply(&mut out, l);
                }
            }
            "list" => {
                reply(
                    &mut out,
                    format!("[AuthMe] Гравців: {}", self.players.players.len()),
                );
                let lines: Vec<String> = self
                    .players
                    .players
                    .values()
                    .map(|p| {
                        format!(
                            "{} — пристрій: {}, видано {}, останній вхід: {}{}",
                            p.name,
                            if p.device.is_some() {
                                "прив'язано"
                            } else {
                                "ще ні"
                            },
                            format_time(p.issued),
                            p.last_login
                                .map_or_else(|| "ніколи".to_owned(), format_time),
                            p.last_ip
                                .as_deref()
                                .map_or_else(String::new, |ip| format!(" ({ip})")),
                        )
                    })
                    .collect();
                for l in lines {
                    reply(&mut out, l);
                }
            }
            "reload" => {
                for e in self.reload() {
                    if let Effect::Console(s) = &e {
                        reply(&mut out, s.clone());
                    }
                    out.push(e);
                }
            }
            "version" => reply(
                &mut out,
                format!("[AuthMe] AuthMe for Horizon {VERSION} (ключ + пристрій)"),
            ),
            _ => {
                for l in [
                    "/authme issue <нік> — видати новий ключ (старий і прив'язка скидаються)",
                    "/authme revoke <нік> — відкликати доступ",
                    "/authme reset-device <нік> — скинути прив'язку до пристрою (наступний вхід прив'яже новий)",
                    "/authme allow <нік> — дозволити один вхід з нового пристрою (перев'язати нік)",
                    "/authme info <нік> — пристрій ніка і інші ніки цього пристрою",
                    "/authme attempts — останні відмовлені входи (чужий пристрій)",
                    "/authme history <нік> — усі пристрої гравця, інші ніки з них і пов'язані спроби",
                    "/authme list — список гравців",
                    "/authme reload — перечитати config.toml і players.json",
                    "/authme version",
                ] {
                    reply(&mut out, l.to_owned());
                }
            }
        }
        out
    }
}
