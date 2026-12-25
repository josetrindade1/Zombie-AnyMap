# Zombie AnyMap

[![build](https://github.com/josetrindade1/Zombie-AnyMap/actions/workflows/build.yml/badge.svg)](https://github.com/josetrindade1/Zombie-AnyMap/actions/workflows/build.yml)
[![license: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![platform: Windows](https://img.shields.io/badge/platform-Windows-lightgrey)
![Brick Rigs 1.11.x](https://img.shields.io/badge/Brick%20Rigs-1.11.x-orange)
![status: beta](https://img.shields.io/badge/status-beta-yellow)

> A beta zombie-survival mod for **Brick Rigs** that works on **standard and custom maps** — configurable waves, custom AI, obstacle avoidance, melee combat, vehicle breaking and INI-based settings. Built with [BrickWorks / BrickRust](https://github.com/KoT3isGood/brickrust).

Brick Rigs ships a zombie game mode, but it only works on the maps that were prepared for it. **Zombie AnyMap spawns the game's own zombies on any map** (including Workshop maps), and replaces the part of their AI that needs a navigation mesh with a custom one, so they chase, flank, go around buildings, climb low obstacles, swing at you with the game's own melee attack, and even break your car if you hide in it.

[Português (Brasil)](README.pt-BR.md) · [Configuration reference](docs/CONFIGURATION.md) · [Architecture](docs/ARCHITECTURE.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Changelog](CHANGELOG.md)

---

## Features

**Works on any map**
- Auto-discovers the game's zombie class (`BP_Zombie_C`) and its AI/melee classes at runtime; nothing is hard-coded per map.
- Spawns zombies in a ring around the players, **on real ground** (collision rays find the floor; no zombies in the air or inside walls).
- Wave mode (configurable size/growth/pause), endless mode, an optional boss every *N* waves, alive limit, body clean-up and recycling of stuck zombies.

**Custom AI** (used automatically where the game's AI cannot path, i.e. maps without a navmesh)
- Swaps the zombie's controller for a plain `AIController` so the game's behavior tree stops fighting the mod.
- **Nearest-player targeting with hysteresis** — with two or more players a zombie commits to the closer one instead of flip-flopping.
- **Obstacle avoidance with collision rays**: walks straight when clear, otherwise goes around on the clearer side and commits to it; never walks off ledges; jumps low obstacles; zombies do not stack on each other.
- Faces where it walks (and faces you when close); the controller's focus/rotation is synced so the head/aim follows.
- Per-zombie speed variation.

**Melee combat that behaves**
- Uses the game's own swing (`PerformMeleeAction`): real animation, real damage, real cooldown (one hit takes 35% of a health bar by default).
- Only swings when the target is in 3D reach, at a similar height, in front of the zombie and **with no wall in between** — no more hits through walls or from under a boat.
- `zombie_damage_mult` scales the damage; an optional extra-damage mode exists for debugging.

**Vehicles**
- If you drive a vehicle or hide behind one, zombies go around it when there is a way. When there is not (or after a few seconds without progress) they **break it with the game's own melee damage** and **push it** with a physics impulse at the contact point — gradual, never instant.

**Spawn-ahead**
- Zombies you leave behind respawn **ahead** of you, **far away and to the sides** (never right in the path, never behind), farther the faster you move.

**Multiplayer-aware** — the host tracks every player (`GetPlayerPawn 0..7`) and zombies pick the nearest one; only the host/solo player drives zombies.

**Diagnostics** — a complete, flushed-per-line log (`zombie_anymap.log`) with class dumps, ray calibration, per-zombie snapshots, attack results, player health changes and a performance summary.

## Status

**Beta.** Developed against **Brick Rigs 1.11.x on Windows** (Steam).

- **Field-tested (up to v0.7, solo and a two-player session):** zombie discovery and spawning, waves, the controller swap, melee attacks with the game's swing, targeting, collision-ray avoidance, ground spawning.
- **New in v0.8 and *not field-tested yet*:** vehicle attack/breach/push, spawn-ahead, the controller rotation sync (head looks where the body looks), the corrected player list, stuck-zombie recycling. They compile and follow the game's reflection data, but treat them as experimental and please report what you see (attach `zombie_anymap.log`).
- **Inherently uncertain:** how much damage the game's melee swing does to *vehicle bricks* (see [Game internals](docs/GAME_INTERNALS.md)); the physics push is an approximation.

Game updates can break any mod that hooks the engine.

## Requirements

- Windows, Brick Rigs (Steam) **1.11.x**
- The BrickWorks loader — **bundled in the release zip** (built from [KoT3isGood/brickrust](https://github.com/KoT3isGood/brickrust)).
- You must be the **host** (or play solo): the mod pauses itself on clients (`require_authority`). Whether other players need the mod installed to see/interact with the zombies has not been verified; installing it everywhere is harmless.

## Installation

1. Download the latest `ZombieAnyMap-v*-windows.zip` from the [Releases](https://github.com/josetrindade1/Zombie-AnyMap/releases) page (or build it yourself, see below).
2. **Close the game**, extract the **whole zip**, and run `install.bat`.
   - If Steam is not at the default path, drag your `Brick Rigs` folder onto `install.bat` or paste the path when asked.
   - Manual install: copy the contents of `game/` into the `Brick Rigs` folder, keeping the sub-folders:

     | File | Goes to |
     |---|---|
     | `xinput1_3.dll`, `brickworks.dll` | `BrickRigs\Binaries\Win64\` |
     | `zombie_anymap.dll` | `brickworks\` (create it) |
     | `libgcc_s_seh-1.dll`, `libwinpthread-1.dll` | game root (`Brick Rigs\`) |
3. Start the game, join any map and walk around. The first wave starts after `start_delay` (15 s).
4. Settings live in `zombie_anymap.ini` in the game folder (created on first run). To uninstall run `uninstall.bat`.

> If you already use another BrickWorks/BrickRust mod, the loader files are the same; the installer overwrites them with the bundled build.

## Configuration

Edit `zombie_anymap.ini` (game closed). The most useful keys:

| Key | Default | What it does |
|---|---|---|
| `max_alive` | `10` | Zombies alive at once |
| `wave_mode`, `wave_start`, `wave_growth` | `1`, `6`, `3` | Waves vs. endless, and their size |
| `min_radius` / `max_radius` | `1500` / `3500` | Spawn ring (cm) |
| `zombie_damage_mult` | `1.0` | Multiplier of the game's zombie hit |
| `attack_interval` | `1.6` | Seconds between swings |
| `spawn_ahead` | `1` | Respawn left-behind zombies ahead of a moving player |
| `vehicle_attack` | `1` | Zombies go around / break vehicles that protect you |
| `obstacle_avoid` | `1` | Collision-ray steering |
| `boss_every_waves` | `0` | Boss every N waves (0 = off) |

Every key (73 of them) is documented in **[docs/CONFIGURATION.md](docs/CONFIGURATION.md)**, with presets.

## How it works (short version)

1. `xinput1_3.dll` (a proxy of the Xbox-controller DLL the game loads) loads `brickworks.dll`, which loads every DLL in `brickworks\` and calls its `mod_info`/`mod_init`.
2. The mod hooks the creation of the local `PlayerController` and replaces its `Tick` slot, giving it a per-frame update on the game thread.
3. Everything else is done through Unreal's **reflection data** — functions are called by name with named parameters, variable offsets are looked up at runtime — so the mod does not depend on hard-coded memory layouts.
4. Zombies are the game's own `BP_Zombie_C`; the mod adds spawning, steering, targeting and the attack trigger. Details: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**.

## Logs and troubleshooting

The mod writes **`zombie_anymap.log`** in the game folder (it is overwritten on every launch). It is currently written in Brazilian Portuguese; [docs/LOGGING.md](docs/LOGGING.md) has a glossary. Common problems (no zombies, crash on start, zombies that do not move or do not hit) are in **[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)**. When you open an issue, please attach the log.

## Building from source

On Linux, WSL or CI (cross-compiles to `x86_64-pc-windows-gnu`):

```bash
sudo apt-get install gcc-mingw-w64-x86-64 git zip   # Debian/Ubuntu
rustup target add x86_64-pc-windows-gnu
bash scripts/build.sh      # loader + proxy + mod  -> dist/bin/
bash scripts/package.sh    # release zip           -> dist/ZombieAnyMap-v<version>-windows.zip
```

`scripts/build.sh` clones BrickRust at the commit pinned in `Cargo.toml`, builds the loader and the proxy, then builds the mod against it. GitHub Actions does the same on every push and attaches the zip to releases created from a `v*` tag. More in **[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)**.

## Project layout

```
src/lib.rs              the mod (hooks, discovery, AI, combat, vehicles, spawning, logging)
src/config.rs           INI parsing + defaults
config/zombie_anymap.ini  default configuration (embedded in the DLL at build time)
installer/              install.bat / uninstall.bat shipped in the release zip
scripts/                build.sh, package.sh
docs/                   configuration, architecture, logging, troubleshooting, development, game internals
.github/                CI workflow, issue and PR templates
licenses/               third-party license texts
```

## Known limitations

- Without a navmesh there is no true pathfinding: avoidance is *local* (rays). Dead-end mazes and very narrow doors can trap a zombie; it tries the other side, jumps, and is eventually recycled.
- Vehicle damage relies on the game's melee damage model (see above); the physics push is an approximation.
- Only Brick Rigs 1.11.x is supported; the BrickRust symbols are version-specific.
- Windows only. Do not use mods on public servers — they can be blocked or considered cheating.
- Log lines are in Portuguese (translation welcome, see [CONTRIBUTING.md](CONTRIBUTING.md)).

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

- Zombie AnyMap is released under the **[MIT License](LICENSE)**.
- Built on **BrickRust / BrickWorks** by [KoT3isGood](https://github.com/KoT3isGood/brickrust) (MIT) — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- *Brick Rigs* belongs to its developers. This project is an unofficial, fan-made mod and is **not affiliated with or endorsed by them**. Use it at your own risk.

## HUD in multiplayer (1.1.0)

- Every player who wants the HUD installs the mod (same `install.bat`, same version as the host).
- Only the host configures it, including whether the minimap, status card and announcements are shown.
- Players without the mod play as usual and are not sent anything.
