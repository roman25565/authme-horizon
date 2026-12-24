# AuthMe (device + key)

A native mod for [Horizon](https://playhorizon.dev) (Minecraft: Java Edition 26.4.1 in Rust), built against Horizon `fe2aeab` using only the mod API, so it fits later builds (checked on Nightly 2026-12-24, `ee172b7`), mod API 0.2. Mod id: `hub_authme`, version 0.6.1 (it was `authme` up to 0.5.1; the registry id `authme` belongs to another project, so 0.6.0 is the same mod under a new id: server and clients must update together, the server keeps its data in `config/authme/`).

Access control for a Horizon server, grown out of a port of [AuthMeReloaded](https://github.com/AuthMe/AuthMeReloaded) (GPL-3.0, the AuthMe team); passwords were replaced by device binding. Not related to the Auth Me account-switcher mod.

**How it works**
1. The server lets in only the nicks on its list (`config/authme/players.json`).
2. Until the client has answered, the player is frozen (spectator, blind, no chat, commands, clicks or damage).
3. On joining, the client sends one message, `hub_authme:hello`: the SHA-256 of a random device secret and, in key mode, the player's key.
4. **Device mode** (default): the first device that joins with a nick is bound to it; another device is kicked. **Key mode**: an admin issues each player a key (`/authme issue <nick>`), which the player keeps in `config/horizon-auth.key`; key and device must both match.

## What it does and doesn't do — please read
- **Files on your computer:** on first run it creates a random device secret **outside the game folder**, in `%APPDATA%\horizon-auth\device.id` on Windows or `~/.horizon-auth/device.id` elsewhere, so it survives reinstalling the game. In key mode it reads `config/horizon-auth.key` in the instance. Nothing else is read or written on the client.
- **What is sent, and where:** only over the game's own connection, only to the server you join, and only when that server runs this mod: the hash of the device secret (never the secret itself) and, in key mode, the key. Because the device hash is the same on every server that runs this mod, such servers could tell it is the same computer. Delete `device.id` to get a new one (the server will then ask an admin to reset your binding).
- **Server side:** stores only SHA-256 hashes of keys and devices, never writes keys to its log.
- No other network access, no telemetry, no downloads, nothing started.

GPL-3.0-only, as AuthMeReloaded.

## Layout

- `mod/`: the package's source. `cargo horizon-mod build` in `mod/` makes `target/horizon-mod/hub_authme.hmod`, byte for byte the file in the release.

## Install

From the release page: put `hub_authme-0.6.1.hmod` in your instance's `horizon-native-mods` folder, enable it in `horizon-mods.txt` (`mod.hub_authme:true`) and build with the Horizon Launcher:

```sh
horizon-launcher native-build --instance <instance> --version nightly-2026-12-24-ee172b7 --trust-native-code
```

Native mods run unsandboxed, with your account's permissions: read the source first.

## Build

```sh
cd mod
horizon-launcher native-lock .   # only if Cargo.lock is missing
cargo horizon-mod build
```

## Licence

GPL-3.0-only, see `LICENSE`.
