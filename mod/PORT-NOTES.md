# AuthMe: port to Horizon 0b14f8a, redesigned (0.4.0)

## History

- **0.2.0** (Horizon fdc87ae): a password login, ported from AuthMeReloaded. It used three engine injections (chat, the drop key, admission).
- **0.3.0**: the same mod ported to the new native format, using `mod_api` hooks only.
- **0.4.0** (this version): redesigned at the user's request. Passwords are **removed** and replaced by a
  whitelist, a per-player key and device binding.
  - Version 0.3.0 -> 0.4.0.
  - `side = "both"`: the client half sends the key.
  - No mixins and no modules.

Before building, run `horizon-launcher native-lock authme` to generate `Cargo.lock`.
- Registry pins: serde, serde_json, toml, log and indexmap as in bettercombat; sha2 `=0.10.9`, hex `=0.4.3`, subtle `=2.6.1`, getrandom `=0.3.4`.
- scrypt and base64 are dropped.

## What was removed (on purpose, per the request)

- `/register`, `/login` (`/l`), `/logout`, `/changepassword`, `/unregister`.
- scrypt and SHA256 password hashing, hash threads, IP sessions, `accounts.json`.
- `/authme register|unregister|password|forcelogin|lastlogin`.
- Old files removed: `src/core/auth.rs`, `src/core/hash.rs`, `src/core/messages.rs`.
- The old config keys (passwords, nicknames, scrypt and so on) are gone. An old `config.toml` still loads: unknown keys are ignored.

## The new design

| Part | Where | What |
|---|---|---|
| Whitelist | `config/authme/players.json` (`core/store.rs`) | By lower-case name: `name` (exact case required at login), `key_hash` (SHA-256 hex of the key), `device` (hash bound at the first good join), `issued`, `last_login`, `last_ip` |
| Keys | `core/crypto.rs` | 32 characters `[A-Za-z0-9]` from `getrandom`, with rejection sampling (about 190 bits). Comparison is constant-time with `subtle`. Only hashes are stored |
| Admin | `core/gate.rs::admin` | `/authme issue <nick>` writes the key to `config/authme/issued/<nick>.key`, shows it only to the issuer (an `Effect::Secret`, never logged) and logs "key issued" without the key. A re-issue clears the device binding and kicks the player if online. Also `revoke` (deletes the issued file, kicks), `reset-device`, `list`, `reload`, `version` |
| Login | `player_login` | Refused when the name is not in the list, has a different case, or is already logged in (duplicate), or when `players.json` is broken |
| Holding | `core/gate.rs::tick` + glue hooks | The old locked state is reused: spectator (mode restored from `limbo.json`), blindness, freeze. While held: no chat, commands, clicks, attacks, pickups, drops, swaps, containers or damage (both ways) |
| Client | `src/client.rs` | `client_player_logging_in` sends one `authme:hello` = `[1][32-byte key][sha256(device secret)]`. The key is read from `<game dir>/config/horizon-auth.key` (`Host::instance_dir`). The device secret (32 random bytes, hex) lives in `%APPDATA%/horizon-auth/device.id` (Windows) or `$HOME/.horizon-auth/device.id`, made on first run. If a send fails, it retries every 20 ticks, at most 10 times. With no retry pending, `client_tick_post` is a single atomic load |
| Server check | `HelloIn` (payload handler) + `Gate::hello` | The handler checks the shape and hashes the key at once (the key is not kept), then queues `(uuid, key_hash, device_hex)`. The next server tick matches: unknown → kick, wrong key → kick, bound to another device → kick "Цей ключ прив'язаний до іншого пристрою, зверніться до адміністрації". With no device bound yet, it binds this one. On success: release the limbo silently and save `last_login`/`last_ip` |
| Timeout | `Gate::tick` | `hello_timeout_secs` (default 15) after the first tick that saw the player, they are kicked once |
| Kick texts | `kick_text` | Ukrainian, plus English below it, from `i18n_table.rs` (10 new rows, uk/en/ru) |
| Single player / LAN | `server_tick` | The server half only runs when the tick's `context.authority` is `DedicatedServer`. Otherwise it is off after the first tick |

## Performance

- **Server tick:** with nobody held and nothing queued, `server_tick` does a counter increment and two atomic loads.
  - While someone is held, the full pass (limbo, freeze, timeout) runs every 4 ticks.
  - It runs at the next tick when a hello, kick or command is queued, or a player joined.
  - A hello that arrives before its player is in the list is retried each tick for at most 100 ticks.
- **Client:** nothing runs per tick except the bounded retries.

## API audit against the real 0b14f8a source

Every hook signature and event struct (`PlayerCommandEvent`, `PlayerLoginEvent`, `ServerChatEvent`, `ItemTossEvent`,
`PlayerGameModeChangedEvent`, `LeftClickBlockEvent`, `RightClickBlockEvent`, `RightClickItemEvent`, `AttackEntityEvent`,
`ItemPickedUpEvent`, `ContainerOpenedEvent`, `PlayerSwapHandsEvent`, `LivingIncomingDamageEvent`, the client events),
the handle methods (`PlayerRef::{uuid, name, dimension, game_mode, permission_level, address, tell, action_bar,
disconnect, give_stack}`, `ItemEntityRef::{stack, set_target}`, `EntityRef::position`), the services
(`host.player`, `players().server_players/acting_player`, `commands().run_command/feedback`), the command types
(`Command`, `CommandInvocation::literals: Vec<String>`, `argument(&str) -> Option<&CommandArgumentValue>`,
`CommandArgumentValue::Custom { kind: String, value: String }`, `CommandSource::Console { .. }`,
`CommandArgumentKind::Greedy`), the payload registrar (`payload_handlers().registrar("1").optional().play_to_server`)
and `TriState` / `InteractionResult` variants were checked against `horizon-mod-vocab` and the generated files.

### Changes (7)

1. **Command level**: `/authme` is registered with `Command::op(usage, admin_level)`, the level read from
   `config/authme/config.toml` (default 3), so other players neither see nor run it. The mod still checks it.
2. **Client language**: `client_information_updated` now feeds `i18n::set_lang` from `ClientInfo::language`.
3. **Text colours**: `line()` colours by tone again (`TextStyle::color` `#55FFFF` / `#55FF55` / `#FF5555`, the 0.2
   colours) through `Text::with_style`.
4. **Dedicated check**: `ServerTickEvent.context.authority == Authority::DedicatedServer` replaces the
   `server.properties`-in-the-working-folder test.
5. **Server config folder**: `Host::instance_dir().join("config/authme")` instead of the process's current folder.
6. **Client key file**: `Host::instance_dir().join("config/horizon-auth.key")` (the assumption that the working
   folder is the game folder is gone).
7. `CommandInvocation::literals` compared as `String` (the `AsRef` workaround removed).

### Still unverifiable (types whose source is not in the files given)

- `GameMode::{Creative, Adventure, Spectator}`: the enum's file is not in the vocab source given; these names are
  the ones every other Horizon mod in the uploads uses.
- `BlockClick { player, player_entity_id }`: not in the source given; `ItemClick` (given) has those fields.
- `HurtSource { causing, direct }` as `i32` entity ids: matches `LootDrops::weapon_item` in the given source.
- `Identifier: Display` (used for the dimension string in `online()`).

## Limits

- **Duplicate logins:** a second login under a logged-in name is refused in `player_login`. This only helps if that
  hook runs before the game drops the old connection, which is unverified. The key check itself stops an impostor.
- **Kick at login**: the client's language is not known yet at `player_login` (it arrives just before
  `player_logged_in`), so the refusal shows the config's language with English below.
- **The device hash is sent by the client**, so a modified client could replay another device's hash if it had stolen
  that device's `device.id`. The binding protects against a copied modpack, not against a fully compromised PC.
- **Keys in transit:** the key travels in clear inside the game connection (an offline-mode server has no
  encryption). Anyone who can read the player's traffic can take it.

## Testing done here

Not built against the SDK: neither the SDK nor crates.io is reachable here.
- `rustfmt --edition 2024 --check` passes on all `.rs`.
- `src/i18n.rs` tests pass with `rustc --test` (5 passed). The new rows translate (checked: OTHER_DEVICE and WAIT give the English text).
- `core/gate.rs` was compiled with std-only stand-ins for config, store and crypto, and run through a scenario. It passed:
  - not listed → refused
  - issue
  - wrong case → refused
  - wrong key → kick
  - right key → device bound and released
  - duplicate login → refused
  - other device → kick
  - reset-device → new device accepted
  - re-issue → online player kicked
  - timeout → kicked once
  - revoke → refused
  - the key never appears in a log line
- The `crypto.rs` and `store.rs` tests need the registry crates and were not run.
