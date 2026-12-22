# Configuration reference

The mod reads `zombie_anymap.ini` from the **game folder** (the game's working directory, e.g. `C:\Program Files (x86)\Steam\steamapps\common\Brick Rigs\zombie_anymap.ini`). The file is created with the defaults on the first run. **Close the game before editing it**; delete the file to regenerate it.

- `1` = on, `0` = off. Distances are in **centimeters** (1000 = 10 m). Times are in **seconds**. Speeds are in cm/s (100 cm/s = 3.6 km/h).
- Unknown keys are ignored; invalid values fall back to the default.
- The same file with all the comments is in [`config/zombie_anymap.ini`](../config/zombie_anymap.ini) and is embedded into the DLL at build time.

> All defaults in the tables below are checked against the source (`Config::default()`) when the documentation is generated.

## General

| Key | Default | Description |
|---|---|---|
| `enabled` | `1` | Master switch. `0` disables the mod without uninstalling it. |
| `debug_log` | `1` | Write the detailed log to `zombie_anymap.log` (and `brickworks.txt`). |
| `dump_classes` | `0` | Dump the functions of the zombie-related classes (zombie, game mode, controller, melee action...) to the log. Large output, diagnostics only. |
| `debug_dump` | `0` | Also include the *variables* (name, type, offset, size) in class dumps. |
| `zombie_class` | *(empty)* | Name (or part of the name) of the zombie class. Empty = auto-discover (`BP_Zombie_C`). |

## Waves and spawning

| Key | Default | Description |
|---|---|---|
| `start_delay` | `15` | Seconds to wait after entering a map before wave 1 starts. |
| `max_alive` | `10` | Maximum zombies alive at the same time. |
| `spawn_interval` | `3` | Seconds between two spawns. |
| `min_radius` | `1500` | Inner radius (cm) of the spawn ring around a player. |
| `max_radius` | `3500` | Outer radius (cm) of the spawn ring around a player. |
| `ground_spawn` | `1` | `1` = find the real ground with collision rays and spawn on top of it (never in the air or inside a wall). |
| `spawn_z_offset` | `150` | Extra height (cm) used when `ground_spawn` cannot be used; the zombie falls to the ground. |
| `despawn_distance` | `9000` | A zombie farther than this (cm) from the nearest player is removed and queued to respawn. The limit grows with the player's speed (`+ speed x spawn_lead_time`). |
| `zombie_lifetime` | `120` | Maximum lifetime (s) of each zombie. `0` = unlimited. |
| `corpse_lifetime` | `20` | Seconds until a dead zombie's body is removed. `0` = never. |
| `wave_mode` | `1` | `1` = wave mode (clear a wave, short pause, next wave). `0` = endless spawning that keeps `max_alive`. |
| `wave_start` | `6` | Zombies in wave 1. |
| `wave_growth` | `3` | Extra zombies added per wave (`wave_start + wave_growth x (wave - 1)`). |
| `wave_pause` | `10` | Pause (s) between waves. |
| `boss_every_waves` | `0` | Every N waves a boss (`BP_ZombieBoss_C`) is spawned as well. `0` = off. |

## Spawn ahead

| Key | Default | Description |
|---|---|---|
| `spawn_ahead` | `1` | `1` = zombies removed for being left behind (or recycled because they were stuck) respawn **ahead** of the moving player, far away and to the **sides**. |
| `spawn_ahead_all` | `0` | `1` = every spawn uses the spawn-ahead rule while the player is moving, not only respawns. |
| `spawn_ahead_min_speed` | `400` | Spawn-ahead is only used when the player's speed (cm/s) is above this (400 = ~14 km/h). |
| `spawn_lead_time` | `3.0` | Distance ahead = player speed x this time (s) + a margin. Faster players get zombies farther ahead. |
| `spawn_side_min_deg` | `35` | Minimum angle (degrees) from the player's direction of travel for spawn-ahead points (keeps them out of the path). |
| `spawn_side_max_deg` | `75` | Maximum angle (degrees) from the direction of travel (keeps them from spawning behind the player). |
| `recycle_stuck` | `15` | A zombie that has not moved for this many seconds, far from the player, is recycled (respawns, ahead if enabled). `0` = off. |

## AI and movement

| Key | Default | Description |
|---|---|---|
| `ai_takeover` | `1` | Take control of a zombie when the game's own AI does not move it (maps without a navmesh). |
| `swap_controller` | `1` | Replace the zombie's AI controller with a plain `AIController` (no behavior tree). The game's `StopLogic` only stopped the tree in ~12% of cases. |
| `takeover_immediate` | `1` | On maps without a navmesh, take control as soon as the zombie is born instead of waiting for it to get stuck. |
| `chase_mode` | `1` | `0` never force movement; `1` only stuck zombies; `2` always use the game's physics; `3` always use the mod's own kinematic movement. |
| `stop_distance` | `110` | Distance (cm) at which a zombie stops walking toward its target. |
| `chase_scale` | `1.0` | Strength (0.1 - 1.0) of the movement input sent to the game's character movement. |
| `turn_speed` | `540` | Turning speed (degrees/s). |
| `face_range` | `450` | Below this distance (cm) the zombie faces the player; above it, it faces where it is walking. |
| `flank_amount` | `0` | Sideways deviation (radians) used when far away. `0` = walk straight. |
| `smart_steering` | `1` | `1` = zombies do not stack on top of each other (separation). |
| `separation_radius` | `140` | Distance (cm) under which zombies push each other apart. |
| `face_control` | `1` | `1` = sync the AI controller's rotation/focal point with the body so the head/aim looks where the zombie looks. |
| `obstacle_avoid` | `1` | `1` = use collision rays to avoid walls and buildings. |
| `cliff_avoid` | `1` | `1` = do not walk off ledges (ground probe ahead). |
| `trace_length` | `330` | Length (cm) of the forward collision rays. |
| `trace_hz` | `10` | How many times per second each zombie re-plans its direction (2 - 30). |
| `trace_channel` | `-1` | Trace channel used by the rays. `-1` = auto-detect the channel that sees the ground. |
| `jump_when_stuck` | `1` | `1` = jump low obstacles detected by the rays. |
| `jump_min_distance` | `350` | Only jump/step up when farther than this (cm) from the target. |
| `target_hysteresis` | `1.3` | A zombie only switches to another player if that player is this many times closer than its current target (avoids flip-flopping between two players). |
| `walk_speed` | `0` | `0` = the game's own walk speed; otherwise `MaxWalkSpeed` (cm/s) for spawned zombies. |
| `speed_variation` | `0.10` | Per-zombie speed variation: `0.10` = each zombie is up to 10% slower than the maximum. |

## Combat

| Key | Default | Description |
|---|---|---|
| `attack_function` | `auto` | The game's swing function. `auto` = finds `PerformMeleeAction`; `none` = call nothing. |
| `attack_range` | `160` | Maximum 3D distance (cm) to the target to swing. Capped by the game's own sweep reach (`DamageSweepDistance + DamageSweepRadius`). |
| `attack_face_angle` | `35` | The zombie must face the target within this angle (degrees) to swing. |
| `attack_height` | `120` | Maximum height difference (cm) between zombie and target to swing (no hitting a boat above you). |
| `attack_los` | `1` | `1` = only swing when no wall is between the zombie and the target (collision ray). |
| `attack_interval` | `1.6` | Cooldown (s) between swings. The game also blocks a new swing while one is playing. |
| `zombie_damage_mult` | `1.0` | Multiplies the game's `MeleeDamage` of the zombie swing. `1` = original (0.35 of a full health bar in Brick Rigs 1.11.5). |
| `own_damage` | `0` | Extra damage applied by the mod through `ApplyDamage`, on the game's 0..1 health scale. `0` = off. Only use it if the game's swing does not hurt. |

## Vehicles

| Key | Default | Description |
|---|---|---|
| `vehicle_attack` | `1` | `1` = when the player is inside a vehicle or protected by one, zombies go around it if they can and attack it with the game's own swing if they cannot. |
| `vehicle_breach_after` | `4` | Seconds a zombie may fail to get closer to the player while blocked by a vehicle before it starts breaking the vehicle. |
| `vehicle_reach` | `140` | Distance (cm) to the vehicle's surface within which a zombie can hit it. |
| `vehicle_damage_mult` | `1.0` | Multiplies the swing damage when the target is a vehicle. Approximate: the mod writes `MeleeDamage` right before the swing and restores it afterwards. |
| `vehicle_push` | `1` | `1` = every swing at a vehicle also applies a physics impulse at the contact point. |
| `vehicle_push_impulse` | `30000` | Impulse (kg*cm/s) applied per swing (randomized 0.8x - 1.2x). A 1000 kg car gets ~30 cm/s per swing at the default. |

## Diagnostics and fallbacks

| Key | Default | Description |
|---|---|---|
| `revive_cmc` | `1` | Before falling back to own movement, try to re-enable the game's movement component on a zombie whose physics looks broken. |
| `diag_snapshots` | `1` | Log a detailed snapshot of the first four zombies 1 s, 4 s and 8 s after they are born. |
| `player_log` | `1` | Log every change of a player's health (useful to tune damage). |
| `perf_log` | `1` | Log the mod's cost per frame and rays per second every 30 s. |
| `zombie_speed` | `260` | Walk speed (cm/s) of the kinematic fallback movement. |
| `kinematic_jump` | `420` | Jump velocity (cm/s) of the kinematic fallback movement. |
| `gravity` | `980` | Gravity (cm/s^2) of the kinematic fallback movement. |
| `speed_multiplier` | `1.0` | EXPERIMENTAL: multiplies the speed of spawned zombies through `CustomTimeDilation` (also speeds up animations). `1` = normal. |
| `fix_controller` | `1` | Create an AI controller for zombies that are born without one (without it they can neither walk nor fall). |
| `require_authority` | `1` | Only run when you are the host (or playing solo). A zombie created by a client has no AI and no authority. |

## Example presets

**Casual (fewer, slower zombies, weaker hits)**
```ini
max_alive=6
wave_start=4
wave_growth=2
speed_variation=0.25
zombie_damage_mult=0.6
attack_interval=2.2
```

**Horde (many zombies, endless)**
```ini
wave_mode=0
max_alive=25
spawn_interval=1.5
zombie_damage_mult=0.5
vehicle_attack=1
```

**Driving / road-trip (zombies keep appearing ahead of the car)**
```ini
spawn_ahead=1
spawn_ahead_all=1
spawn_ahead_min_speed=300
spawn_lead_time=4.0
despawn_distance=12000
max_alive=14
```

**Hard vehicle-siege (zombies break cars faster)**
```ini
vehicle_attack=1
vehicle_breach_after=2
vehicle_push_impulse=60000
vehicle_damage_mult=1.5
```
