//! AuthMe for Horizon: whitelist + per-player key + device binding.
//! Copyright (C) 2026 the port's authors. GPL-3.0-or-later (it grew out of a port of
//! AuthMeReloaded, https://github.com/AuthMe/AuthMeReloaded, GPL-3.0, by the AuthMe team).
//!
//! - **Server** (dedicated: a folder with `server.properties`): a player must be in
//!   `config/authme/players.json`. On joining they are held (spectator, blindness, frozen, no
//!   chat, commands, clicks, damage) until their client's `authme:hello` brings a key whose
//!   SHA-256 matches, from the device bound to that key. The first device to join with a key
//!   is bound to it. A wrong key, another device or no hello within `hello_timeout_secs`
//!   kicks. Admins: `/authme issue|revoke|reset-device|list|reload`.
//! - **Client**: when it joins a server it sends one `authme:hello` with the key shipped in
//!   the modpack (`config/horizon-auth.key`) and the SHA-256 of a device secret kept outside
//!   the game folder (`client.rs`).
//!
//! The rules are in `core/` (no game types). The API calls were checked against the 0b14f8a
//! source; what could not be is listed in PORT-NOTES.md.

mod client;
mod core;
mod i18n;
mod i18n_table;

use crate::core::crypto;
use crate::core::gate::{Effect, Gate, Online, Tone, msg};
use mod_api::text::TextStyle;
use mod_api::{
    AttackEntityEvent, Authority, ClientDisconnectingEvent, ClientHost,
    ClientInformationUpdatedEvent, ClientPlayerLoggingInEvent, ClientTickPostEvent, Command,
    CommandArgumentError, CommandArgumentKind, CommandArgumentType, CommandArgumentValue,
    CommandSender, CommandSource, CommandSuggestion, ContainerOpenedEvent, EntityInteractEvent,
    Flow, GameMode, HostSide, IPayloadContext, IPayloadHandler, InteractionResult,
    ItemPickedUpEvent, ItemTossEvent, LeftClickBlockEvent, LevelRandomHost,
    LivingIncomingDamageEvent, PayloadBytes, PayloadHandleError, PayloadId, PlayerCommandEvent,
    PlayerGameModeChangedEvent, PlayerLoggedInEvent, PlayerLoggedOutEvent, PlayerLoginEvent,
    PlayerRef, PlayerSwapHandsEvent, RegisterCommandsEvent, Registrar, RegistrationContext,
    RightClickBlockEvent, RightClickItemEvent, RunModCommandEvent, ServerChatEvent, ServerHost,
    ServerTickEvent, ServerTickPhase, Text, TriState,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// The one payload: client to server, sent once per join.
pub const HELLO: &str = "hub_authme:hello";
/// `[PROTOCOL][key: KEY_LEN ASCII bytes][device hash: 32 bytes]`.
pub const PROTOCOL: u8 = 1;
pub const HELLO_LEN: usize = 1 + crypto::KEY_LEN + 32;

/// While someone is held, the tick's pass (timeout, freeze, limbo) runs once every this many
/// server ticks (200 ms), or at the next tick when a hello or a command waits. With nobody
/// held the tick does nothing.
const TICK_EVERY: u32 = 4;

/// The kind id of the `/authme` argument (`register_command_argument("args", ...)`).
const ARGS_KIND: &str = "hub_authme:args";

/// A hello that came in, checked at the next server tick: who sent it, SHA-256 (hex) of the
/// key (the key itself is dropped in the handler), the device hash (hex) and how many ticks it
/// waited for its player to show in the player list.
type Hello = (u128, String, String, u8);

#[derive(Default)]
struct Mod {
    /// Opened at the first server tick of a dedicated server.
    gate: Mutex<Option<Gate>>,
    /// Hellos from the payload handler (network side), for the next tick.
    hellos: Arc<Mutex<Vec<Hello>>>,
    /// Server commands waiting for the next tick (they can't run inside a player's hook).
    commands: Mutex<Vec<String>>,
    /// Disconnects waiting for the next tick.
    kicks: Mutex<Vec<(u128, String)>>,
    /// A dedicated server's world is open and the rules are loaded.
    active: AtomicBool,
    /// Not a dedicated server (single player, a LAN host): the server side stays off.
    off: AtomicBool,
    /// The mod itself is running a command (its `gamemode` must not be refused by its own
    /// game-mode guard).
    own_command: AtomicBool,
    /// Something waits for the next tick (a hello, a command, a kick, a join).
    pending: Arc<AtomicBool>,
    /// Someone is held: the gated pass runs every TICK_EVERY ticks.
    holding: AtomicBool,
    ticks: AtomicU32,
    /// Each player's entity id (`Entity.getId`), learnt from the events that carry it: the
    /// damage hook names entities by id.
    entity_ids: Mutex<HashMap<u128, i32>>,
    clock: Clock,
}

struct Clock(Instant);

impl Default for Clock {
    fn default() -> Self {
        Clock(Instant::now())
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while the lock was held must not take every later hook down with it.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

thread_local! {
    /// `item_toss` is giving a stack back: a toss that comes of it is let through.
    static GIVING_BACK: Cell<bool> = const { Cell::new(false) };
}

/// One line to a player, coloured by its tone as in 0.2 (`TextStyle::color`, `#RRGGBB`).
fn line(text: &str, tone: Tone) -> Text {
    let color = match tone {
        Tone::Info => "#55FFFF",
        Tone::Good => "#55FF55",
        Tone::Bad => "#FF5555",
    };
    let mut style = TextStyle::default();
    style.color = Some(color.to_owned());
    Text::literal(text.to_owned()).with_style(style)
}

/// The texts in uk/en/ru (`i18n_table.rs`), keyed by the Ukrainian the rules write.
static TR: i18n::Tr = i18n::Tr::new(i18n::Lang::Uk, i18n_table::TABLE.as_bytes());
/// The config's language code, for players whose client language is not known.
static CONFIG_LANG: Mutex<String> = Mutex::new(String::new());

/// `text` (Ukrainian) in the player's language.
fn tr(uuid: u128, text: &str) -> String {
    TR.tr_for(uuid, text)
}

/// A kick reason: in the player's language, with the English below when that differs (at
/// `player_login` the client's language is not known yet).
fn kick_text(uuid: u128, reason: &str) -> Text {
    let own = tr(uuid, reason);
    let en = TR.tr(i18n::Lang::En, reason);
    if own == en {
        Text::literal(own)
    } else {
        Text::literal(format!("{own}\n\n{en}"))
    }
}

/// A player's language before their client's is known: the config's.
fn default_lang(uuid: u128) {
    if !i18n::known(uuid) {
        let code = lock(&CONFIG_LANG).clone();
        if !code.is_empty() {
            i18n::set_lang(uuid, &code);
        }
    }
}

/// The game mode as the core keeps it (vanilla's ids).
fn mode_id(mode: GameMode) -> i32 {
    match mode {
        GameMode::Creative => 1,
        GameMode::Adventure => 2,
        GameMode::Spectator => 3,
        _ => 0,
    }
}

/// `config/authme/` of the server: the game folder's `config/` (`Host::instance_dir`), beside
/// `server.properties` on a dedicated server.
fn config_dir(host: &dyn mod_api::Host) -> std::path::PathBuf {
    host.instance_dir().join("config").join("authme")
}

/// The operator level `/authme` needs, from `config.toml` (the default when it is missing or
/// broken), for the command tree.
fn admin_level(host: &dyn mod_api::Host) -> u8 {
    std::fs::read_to_string(config_dir(host).join("config.toml"))
        .ok()
        .and_then(|t| crate::core::config::AuthConfig::parse(&t).ok())
        .unwrap_or_default()
        .admin_level
}

/// The `/authme` arguments: the rest of the line, passed on as typed.
struct Args;

impl CommandArgumentType for Args {
    fn kind(&self) -> CommandArgumentKind {
        CommandArgumentKind::Greedy
    }

    fn parse(&self, input: &str) -> Result<String, CommandArgumentError> {
        Ok(input.to_owned())
    }

    fn suggest(&self, sender: Option<&CommandSender>, prefix: &str) -> Vec<CommandSuggestion> {
        let _ = sender;
        if prefix.contains(' ') {
            return Vec::new();
        }
        [
            "issue",
            "revoke",
            "reset-device",
            "list",
            "reload",
            "version",
        ]
        .into_iter()
        .filter(|w| w.starts_with(prefix))
        .map(CommandSuggestion::new)
        .collect()
    }
}

/// `authme:hello` (client to server). Runs on the network side: it checks the shape, hashes
/// the key at once (only the hash is kept) and queues the rest for the next server tick.
struct HelloIn {
    hellos: Arc<Mutex<Vec<Hello>>>,
    pending: Arc<AtomicBool>,
}

impl IPayloadHandler for HelloIn {
    fn handle(
        &self,
        data: PayloadBytes,
        cx: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        let Ok(player) = cx.player() else {
            return Ok(());
        };
        let bytes = &data.0;
        if bytes.len() != HELLO_LEN || bytes[0] != PROTOCOL {
            // A bad hello is no hello: the timeout kicks.
            return Ok(());
        }
        let key = std::str::from_utf8(&bytes[1..1 + crypto::KEY_LEN]).unwrap_or("");
        let key_hash = if crypto::valid_key(key) {
            crypto::sha256_hex(key.as_bytes())
        } else {
            // Kept the same length so it simply doesn't match.
            "-".repeat(64)
        };
        let device = hex::encode(&bytes[1 + crypto::KEY_LEN..]);
        let mut q = lock(&self.hellos);
        if q.len() < 256 {
            q.push((player.uuid(), key_hash, device, 0));
        }
        self.pending.store(true, Ordering::Relaxed);
        Ok(())
    }
}

impl Mod {
    fn lock(&self) -> MutexGuard<'_, Option<Gate>> {
        lock(&self.gate)
    }

    fn active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    fn may_act(&self, uuid: u128) -> bool {
        if !self.active() {
            return true;
        }
        self.lock().as_ref().is_none_or(|g| g.is_authed(uuid))
    }

    /// The player whose turn it is, when they may not act. No acting player: the world itself.
    fn acting_held(&self, host: &dyn ServerHost) -> Option<PlayerRef> {
        if !self.active() {
            return None;
        }
        let p = host.players().acting_player()?;
        if self.may_act(p.uuid()) {
            None
        } else {
            Some(p)
        }
    }

    /// Tells a held player why (over the hotbar).
    fn deny(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let uuid = player.uuid();
        let _ = player.action_bar(host, line(&tr(uuid, msg::WAIT), Tone::Info));
    }

    fn remember_id(&self, uuid: u128, entity_id: i32) {
        if entity_id != 0 {
            lock(&self.entity_ids).insert(uuid, entity_id);
        }
    }

    /// Carries out `effects`. `feedback` collects the lines for the console when the console
    /// ran the command; `replies` the lines for a player inside `player_command`.
    fn apply(
        &self,
        host: &mut dyn ServerHost,
        effects: Vec<Effect>,
        mut replies: Option<(u128, &mut Vec<Text>)>,
        feedback: &mut Vec<String>,
    ) {
        for effect in effects {
            match effect {
                Effect::Tell(uuid, text, tone) => {
                    if let Some(p) = host.player(uuid) {
                        let _ = p.tell(host, line(&tr(uuid, &text), tone));
                    }
                }
                Effect::Console(text) => log::info!("{text}"),
                Effect::Reply(None, text) | Effect::Secret(None, text) => feedback.push(text),
                Effect::Reply(Some(uuid), text) | Effect::Secret(Some(uuid), text) => {
                    match &mut replies {
                        Some((who, lines)) if *who == uuid => lines.push(line(&text, Tone::Info)),
                        _ => {
                            if let Some(p) = host.player(uuid) {
                                let _ = p.tell(host, line(&text, Tone::Info));
                            }
                        }
                    }
                }
                Effect::Run(c) => {
                    lock(&self.commands).push(c);
                    self.pending.store(true, Ordering::Relaxed);
                }
                Effect::Kick(uuid, reason) => {
                    lock(&self.kicks).push((uuid, reason));
                    self.pending.store(true, Ordering::Relaxed);
                }
                Effect::NotifyOps(text) => {
                    log::info!("{text}");
                    let level = self.lock().as_ref().map_or(3, |g| g.config.admin_level);
                    let players = host.players().server_players();
                    for p in players {
                        if p.permission_level(&*host).unwrap_or(0) >= level {
                            let _ = p.tell(host, line(&text, Tone::Bad));
                        }
                    }
                }
            }
        }
    }

    fn run_queued(&self, host: &mut dyn ServerHost) {
        let kicks = std::mem::take(&mut *lock(&self.kicks));
        for (uuid, reason) in kicks {
            if let Some(p) = host.player(uuid) {
                let _ = p.disconnect(host, kick_text(uuid, &reason));
            }
        }
        let commands = std::mem::take(&mut *lock(&self.commands));
        if commands.is_empty() {
            return;
        }
        self.own_command.store(true, Ordering::Relaxed);
        for c in commands {
            if !host.commands().run_command(&c) {
                log::warn!("[AuthMe] the server refused: {c}");
            }
        }
        self.own_command.store(false, Ordering::Relaxed);
    }

    /// The players on the server, as the rules see them.
    fn online(&self, host: &dyn ServerHost) -> Vec<Online> {
        let ids = lock(&self.entity_ids).clone();
        host.players()
            .server_players()
            .into_iter()
            .filter_map(|p| {
                let uuid = p.uuid();
                Some(Online {
                    uuid,
                    name: p.name(host)?,
                    dimension: p.dimension(host).map(|d| d.to_string()).unwrap_or_default(),
                    position: p.entity().position(host).unwrap_or([0.0; 3]),
                    game_mode: p.game_mode(host).map_or(0, mode_id),
                    // 0 until an event told the player's id: protection then rests on
                    // spectator mode.
                    entity_id: ids.get(&uuid).copied().unwrap_or(0),
                })
            })
            .collect()
    }

    /// `/authme ...` from an operator (`actor`) or the console (`None`).
    fn admin(&self, actor: Option<u128>, args: &[&str]) -> Option<Vec<Effect>> {
        let mut guard = self.lock();
        let g = guard.as_mut()?;
        let effects = g.admin(actor, args);
        self.holding.store(g.any_pending(), Ordering::Relaxed);
        Some(effects)
    }
}

mod stderr_log;

#[mod_api::horizon_mod]
impl mod_api::Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        crate::stderr_log::init();
        r.register_command_argument("args", Args);
        let mut payloads = r.payload_handlers();
        // Optional: a client without the mod still connects, sends no hello and is kicked with
        // a clear message when the timeout runs out (a required payload would refuse it with
        // the game's own generic text).
        let mut view = payloads.registrar("1").optional();
        view.play_to_server(
            PayloadId(HELLO.into()),
            Arc::new(HelloIn {
                hellos: Arc::clone(&self.hellos),
                pending: Arc::clone(&self.pending),
            }),
        );
    }

    // ---- server: the gate -------------------------------------------------------------------

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        crate::stderr_log::init();
        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. })
            || self.off.load(Ordering::Relaxed)
        {
            return;
        }
        let n = self.ticks.fetch_add(1, Ordering::Relaxed);
        let pending = self.pending.swap(false, Ordering::Relaxed);
        if self.active()
            && !pending
            && !(self.holding.load(Ordering::Relaxed) && n % TICK_EVERY == 0)
        {
            // Nobody held and nothing waiting: no work at all.
            return;
        }
        let mut effects = Vec::new();
        {
            let mut guard = self.lock();
            if guard.is_none() {
                // The mod is `side = "both"` (the client half sends the key), so an integrated
                // server (single player, a LAN host) runs these hooks too and must stay open.
                if !matches!(event.context.authority, Authority::DedicatedServer) {
                    self.off.store(true, Ordering::Relaxed);
                    log::info!("[AuthMe] not a dedicated server: the gate stays off");
                    return;
                }
                let (g, opened) = Gate::open(&config_dir(&*host));
                effects.extend(opened);
                *guard = Some(g);
                self.active.store(true, Ordering::Relaxed);
            }
            if let Some(g) = guard.as_ref() {
                *lock(&CONFIG_LANG) = g.config.language.clone();
            }
        }
        let players = self.online(host);
        for p in &players {
            default_lang(p.uuid);
        }
        let queued = std::mem::take(&mut *lock(&self.hellos));
        let mut hellos: Vec<(Hello, String, Option<String>)> = Vec::new();
        for h in queued {
            match players.iter().find(|p| p.uuid == h.0) {
                Some(p) => {
                    let ip = host
                        .player(h.0)
                        .and_then(|p| p.address(host))
                        .filter(|ip| !ip.is_empty());
                    hellos.push((h, p.name.clone(), ip));
                }
                // Not in the player list yet: wait a little (at most 100 ticks).
                None if h.3 < 100 => {
                    lock(&self.hellos).push((h.0, h.1, h.2, h.3 + 1));
                    self.pending.store(true, Ordering::Relaxed);
                }
                None => {}
            }
        }
        let now = self.clock.0.elapsed().as_millis() as u64;
        {
            let mut guard = self.lock();
            let Some(g) = guard.as_mut() else { return };
            for ((uuid, key_hash, device, _), name, ip) in hellos {
                effects.extend(g.hello(uuid, &name, &key_hash, &device, ip));
            }
            effects.extend(g.tick(now, &players));
            self.holding.store(g.any_pending(), Ordering::Relaxed);
        }
        let mut feedback = Vec::new();
        self.apply(host, effects, None, &mut feedback);
        for l in feedback {
            log::info!("{l}");
        }
        self.run_queued(host);
    }

    /// `/authme` at the config's `admin_level` (`Command::op`), so other players neither see nor
    /// run it; the mod checks the level again in `player_command`.
    fn register_commands(&self, host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        let level = admin_level(&*host);
        // `/device ...` is the same as `/authme ...` (allow, info, attempts, reset).
        for word in ["authme", "device"] {
            event.commands.push(Command::op(word, level));
            event
                .commands
                .push(Command::op(&format!("{word} <args:{ARGS_KIND}>"), level));
        }
    }

    fn player_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerCommandEvent<'_>,
    ) -> Flow {
        if !self.active() {
            return Flow::Continue;
        }
        let uuid = event.player;
        if !self.may_act(uuid) {
            // Held: no command at all until the key is checked.
            event.replies.push(line(&tr(uuid, msg::WAIT), Tone::Info));
            return Flow::Cancel;
        }
        let mut words = event.command.split_whitespace();
        let head = words.next().unwrap_or("");
        if !head
            .rsplit(':')
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("authme") || w.eq_ignore_ascii_case("device"))
        {
            return Flow::Continue;
        }
        let args: Vec<&str> = words.collect();
        let level = host
            .player(uuid)
            .and_then(|p| p.permission_level(host))
            .unwrap_or(0);
        let allowed = self.lock().as_ref().map(|g| level >= g.config.admin_level);
        match allowed {
            None => event
                .replies
                .push(line("[AuthMe] not ready yet", Tone::Bad)),
            Some(false) => event
                .replies
                .push(line("[AuthMe] немає прав / no permission", Tone::Bad)),
            Some(true) => {
                if let Some(effects) = self.admin(Some(uuid), &args) {
                    let mut feedback = Vec::new();
                    self.apply(
                        host,
                        effects,
                        Some((uuid, &mut *event.replies)),
                        &mut feedback,
                    );
                }
            }
        }
        Flow::Cancel
    }

    /// `/authme ...` from the console. A player's `/authme` is answered in `player_command`.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let ours = event
            .command
            .literals
            .first()
            .is_some_and(|l| l == "authme" || l == "device");
        if !ours {
            return Flow::Continue;
        }
        let text: String = match event.command.argument("args") {
            Some(CommandArgumentValue::Custom { kind, value }) if kind.as_str() == ARGS_KIND => {
                value.as_str().to_owned()
            }
            _ => String::new(),
        };
        let args: Vec<&str> = text.split_whitespace().collect();
        if !matches!(event.source, CommandSource::Console { .. }) {
            let _ = host
                .commands()
                .feedback(Text::literal("[AuthMe] console or operators only"));
            return Flow::Cancel;
        }
        let Some(effects) = self.admin(None, &args) else {
            let _ = host
                .commands()
                .feedback(Text::literal("[AuthMe] not ready yet"));
            return Flow::Cancel;
        };
        let mut feedback = Vec::new();
        self.apply(host, effects, None, &mut feedback);
        for l in feedback {
            let _ = host.commands().feedback(Text::literal(l));
        }
        Flow::Cancel
    }

    fn player_login(&self, _: &mut dyn ServerHost, event: &mut PlayerLoginEvent<'_>) -> Flow {
        if !self.active() {
            return Flow::Continue;
        }
        let refused = self
            .lock()
            .as_ref()
            .and_then(|g| g.check_login(event.player, event.name).err());
        match refused {
            Some(reason) => {
                log::info!("[AuthMe] {} refused: {reason}", event.name);
                *event.reason = Some(kick_text(event.player, &reason));
                Flow::Cancel
            }
            None => Flow::Continue,
        }
    }

    /// The player's entity id and client language (`ClientInfo::language`), once just before
    /// `player_logged_in` and on each client information change.
    fn client_information_updated(
        &self,
        _: &mut dyn ServerHost,
        event: &mut ClientInformationUpdatedEvent<'_>,
    ) {
        self.remember_id(event.player, event.player_entity_id);
        if !event.new.language.is_empty() {
            i18n::set_lang(event.player, &event.new.language);
        }
    }

    fn player_logged_in(&self, _: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if !self.active() {
            return;
        }
        default_lang(event.player);
        if let Some(g) = self.lock().as_mut() {
            g.joined(event.player, event.name);
        }
        self.holding.store(true, Ordering::Relaxed);
        self.pending.store(true, Ordering::Relaxed);
    }

    fn player_logged_out(&self, _: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        i18n::forget(event.player);
        lock(&self.entity_ids).remove(&event.player);
        if let Some(g) = self.lock().as_mut() {
            g.left(event.player);
            self.holding.store(g.any_pending(), Ordering::Relaxed);
        }
    }

    // ---- server: what a held player may not do ----------------------------------------------

    fn server_chat(&self, _: &mut dyn ServerHost, event: &mut ServerChatEvent<'_>) -> Flow {
        self.remember_id(event.player, event.player_id);
        if self.may_act(event.player) {
            Flow::Continue
        } else {
            event
                .replies
                .push(line(&tr(event.player, msg::WAIT), Tone::Info));
            Flow::Cancel
        }
    }

    /// A cancelled toss loses the items, so the stack is given back first; if that fails it
    /// drops, kept for that player alone.
    fn item_toss(&self, host: &mut dyn ServerHost, event: &mut ItemTossEvent) -> Flow {
        if self.may_act(event.player) || GIVING_BACK.with(Cell::get) {
            return Flow::Continue;
        }
        let item = event.item;
        let given = match (item.stack(host), host.player(event.player)) {
            (Some(stack), Some(p)) => {
                GIVING_BACK.with(|g| g.set(true));
                let ok = p.give_stack(host, stack).is_ok();
                GIVING_BACK.with(|g| g.set(false));
                ok
            }
            _ => false,
        };
        if given {
            Flow::Cancel
        } else {
            item.set_target(host, Some(event.player));
            Flow::Continue
        }
    }

    fn player_game_mode_changed(
        &self,
        _: &mut dyn ServerHost,
        event: &mut PlayerGameModeChangedEvent<'_>,
    ) -> Flow {
        if self.own_command.load(Ordering::Relaxed) || self.may_act(event.player) {
            Flow::Continue
        } else {
            Flow::Cancel
        }
    }

    fn left_click_block(&self, host: &mut dyn ServerHost, _: &mut LeftClickBlockEvent) -> Flow {
        match self.acting_held(host) {
            None => Flow::Continue,
            Some(p) => {
                self.deny(host, p);
                Flow::Cancel
            }
        }
    }

    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let uuid = event.click.player;
        self.remember_id(uuid, event.click.player_entity_id);
        if self.may_act(uuid) {
            return Flow::Continue;
        }
        if let Some(p) = host.player(uuid) {
            self.deny(host, p);
        }
        *event.cancellation_result = InteractionResult::Fail;
        Flow::Cancel
    }

    fn right_click_item(&self, host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let uuid = event.click.player;
        self.remember_id(uuid, event.click.player_entity_id);
        if self.may_act(uuid) {
            return Flow::Continue;
        }
        if let Some(p) = host.player(uuid) {
            self.deny(host, p);
        }
        *event.cancellation_result = InteractionResult::Fail;
        Flow::Cancel
    }

    fn attack_entity(&self, host: &mut dyn ServerHost, _: &mut AttackEntityEvent<'_>) -> Flow {
        match self.acting_held(host) {
            None => Flow::Continue,
            Some(p) => {
                self.deny(host, p);
                Flow::Cancel
            }
        }
    }

    /// `Fail` and `Pass` fall through on this path, so the click is spent with `Consume`.
    fn entity_interact(
        &self,
        host: HostSide,
        _: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return None;
        };
        let p = self.acting_held(host)?;
        self.deny(host, p);
        Some(InteractionResult::Consume)
    }

    fn item_picked_up(&self, _: &mut dyn ServerHost, event: &mut ItemPickedUpEvent<'_>) {
        if !self.may_act(event.player) {
            *event.can_pickup = TriState::False;
        }
    }

    fn container_opened(
        &self,
        host: &mut dyn ServerHost,
        event: &mut ContainerOpenedEvent<'_>,
    ) -> Flow {
        if self.may_act(event.player) {
            return Flow::Continue;
        }
        if let Some(p) = host.player(event.player) {
            self.deny(host, p);
        }
        Flow::Cancel
    }

    fn player_swap_hands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut PlayerSwapHandsEvent<'_>,
    ) -> Flow {
        if self.may_act(event.player) {
            Flow::Continue
        } else {
            Flow::Cancel
        }
    }

    fn living_incoming_damage(
        &self,
        _: &mut dyn LevelRandomHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        if !self.active() {
            return Flow::Continue;
        }
        let guard = self.lock();
        let Some(g) = guard.as_ref() else {
            return Flow::Continue;
        };
        // Neither hurt nor hurting before the check.
        if g.is_protected(event.entity)
            || g.is_protected(event.source.causing)
            || g.is_protected(event.source.direct)
        {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    // ---- client: send the key once per join ---------------------------------------------------

    fn client_player_logging_in(
        &self,
        host: &mut dyn ClientHost,
        _: &mut ClientPlayerLoggingInEvent,
    ) {
        client::joined(host);
    }

    /// Only does anything while a hello could not be sent yet (one atomic load otherwise).
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        client::retry(host);
    }

    fn client_disconnecting(&self, _: &dyn ClientHost, _: &mut ClientDisconnectingEvent) {
        client::forget();
    }
}
