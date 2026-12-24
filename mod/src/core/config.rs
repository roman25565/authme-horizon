//! `config/authme/config.toml`, beside `server.properties`. Written with its defaults the
//! first time the server opens a world with the mod.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AuthConfig {
    /// `uk` (Ukrainian, the default) or `en`: the language players read until their client's
    /// language is known, and of the console's lines.
    pub language: String,
    /// Seconds a joining player's client has to send its key (`authme:hello`) before being
    /// kicked. 0 never kicks (not advised: the player then waits in limbo forever).
    pub hello_timeout_secs: u32,
    /// Until checked, players are put in spectator mode (no inventory, no drops, no pick-ups,
    /// no damage) and given back their own mode afterwards.
    pub limbo_spectator: bool,
    /// Blindness until checked.
    pub apply_blindness: bool,
    /// Keep players where they joined until checked.
    pub freeze: bool,
    /// Blocks a frozen player may stray before being put back.
    pub allowed_movement_radius: f64,
    /// Operator level for `/authme`.
    pub admin_level: u8,
    /// "device": anyone may join; a nick is bound to the first device (computer) that joins
    /// with it and only that device gets in later (no keys to hand out). "key": only nicks in
    /// players.json, each with the key `/authme issue` made, from the device bound to it.
    pub mode: String,
    /// "device" mode: how many nicks one device may own (0 = no limit: a second nick from the
    /// same device is only reported to the operators).
    pub max_accounts_per_device: u32,
    /// Minutes `/authme allow <nick>` stays good for (the next join from a new device re-binds).
    pub allow_minutes: u32,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            language: "uk".into(),
            hello_timeout_secs: 15,
            limbo_spectator: true,
            apply_blindness: true,
            freeze: true,
            allowed_movement_radius: 0.5,
            admin_level: 3,
            mode: "device".into(),
            max_accounts_per_device: 0,
            allow_minutes: 30,
        }
    }
}

impl AuthConfig {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut c: AuthConfig = toml::from_str(text).map_err(|e| e.to_string())?;
        c.admin_level = c.admin_level.clamp(1, 4);
        c.allowed_movement_radius = c.allowed_movement_radius.clamp(0.0, 64.0);
        if c.mode != "device" && c.mode != "key" {
            return Err(format!("mode = {:?}: \"device\" or \"key\"", c.mode));
        }
        c.allow_minutes = c.allow_minutes.clamp(1, 10080);
        Ok(c)
    }

    /// Nicks bind to devices on their own (no keys).
    pub fn by_device(&self) -> bool {
        self.mode == "device"
    }

    pub fn to_toml(&self) -> String {
        let body = toml::to_string_pretty(self).unwrap_or_default();
        format!(
            "# AuthMe for Horizon: each nick is bound to a device (mode = \"device\", the default) or\n\
             # whitelist + per-player key + device (mode = \"key\", keys: /authme issue <nick>).\n\
             # Only Horizon clients with the server's modpack can join. After editing: /authme reload.\n\n{body}"
        )
    }
}
