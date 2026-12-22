# Architecture

This document explains how Zombie AnyMap is put together. Everything lives in two files:
[`src/lib.rs`](../src/lib.rs) (the mod) and [`src/config.rs`](../src/config.rs) (INI parsing).

## 1. Stack

```
Brick Rigs (Unreal Engine 4)
  └─ xinput1_3.dll        proxy of the Xbox-controller DLL the game loads at startup
       └─ brickworks.dll  BrickWorks loader: loads every DLL in <game>\brickworks\, calls mod_info()/mod_init()
            └─ zombie_anymap.dll   this project (links BrickRust for engine types and hooks)
```

BrickRust ([KoT3isGood/brickrust](https://github.com/KoT3isGood/brickrust)) provides the Rust definitions of Unreal
types (`UObject`, `UClass`, `FName`, `GObjects`, `UWorld::SpawnActor`...) and the hook helpers. The project pins an
exact commit in `Cargo.toml`.

## 2. Lifecycle

| Step | Function | What happens |
|---|---|---|
| Load | `mod_info`, `mod_init` | Opens `zombie_anymap.log`, loads the config, registers three hooks |
| Hook | `on_construct` | When a non-CDO `PlayerController` is constructed, its vtable is **copied** and the `Tick` slot replaced with `tick_hook` (the original is kept in `TICK_HOOKS`, keyed by the new vtable) |
| Frame | `tick_hook` → `update` | Calls the original `Tick`, then the mod's per-frame update on the game thread |
| Map | `on_load_map` | Resets all state (`State::new()`), forgets cached tools and reflection data |

Hooking a *per-instance copy* of the vtable (instead of patching code) means the mod needs no signatures for game
functions and cannot corrupt other classes.

## 3. The per-frame pipeline (`update`)

```
player_pos()                    K2_GetPawn on the local PlayerController (no pawn = menu: do nothing)
first frame of a map            ensure_tools(), calibrate_trace()
refresh_players()   (~4 Hz)     GetPlayerPawn(0..7) -> list of living pawns (+ vehicle flag)
update_player_motion()          position + smoothed velocity of every player, every frame
drive_zombies()                 per-zombie AI, every frame (see 6-9)
----- accumulate 0.1 s -----
authority gate                  require_authority: clients stop here
class discovery                 zombie / AI controller / boss classes, attack function, melee numbers
maintenance()       (1 Hz)      deaths, despawn, recycling, stuck detection, pending controller swaps, snapshots
wave state machine              Delay -> Active -> Pause -> Active ...
spawn_one()                     one spawn per spawn_interval while the wave needs zombies
perf log            (30 s)
```

## 4. Reflection instead of hard-coded layouts

The mod never hard-codes struct offsets of game classes. Instead:

- **`FnCall`** finds a `UFunction` by name, reads its parameter list (`FProperty` chain: name, offset, size) once, and
  fills a zeroed 512-byte buffer **by parameter name**. `ProcessEvent` then reads/writes the real offsets. A
  function that does not exist simply returns `None` and the feature degrades.
- **`find_prop`/`read_f32`/`write_f32`/`read_ptr`** look a variable up by name through `UStruct::GetProperty_str`
  and use its `offset_internal` (e.g. `CharacterMovement`, `MaxWalkSpeed`, `Velocity`, `BrainComponent`, `MeleeDamage`).
- **`safe_name`** reads an `FName` only after bounds-checking the name pool (an early version crashed the game by
  reading a property list with the wrong layout — see the changelog for 0.5.1).
- **Object validity** is checked with the `GObjects` index (`obj_valid(ptr, idx)`) *without dereferencing* the
  stored pointer, so a destroyed zombie can never be touched through a stale pointer.

## 5. Discovery

- `scan_for_class` walks `GObjects` for `UClass`/`BlueprintGeneratedClass` objects whose name contains `zombie`,
  rejecting game modes, controllers, widgets, anim classes and bosses, and requiring `Actor` > `Pawn`. Result on
  Brick Rigs 1.11.5: `BP_Zombie_C`. The same scan finds `BP_ZombieAIController_C` and `BP_ZombieBoss_C`.
- `find_attack_fn` looks for a function with **no input parameters** (a `ReturnValue` is allowed) whose name contains
  `melee`/`attack`, ignoring `Server*`, `Client*`, `On*`, `Is*`, `Get*`, `Can*`; `PerformMeleeAction` wins.
- `read_melee_info` reads `MeleeDamage`, `ApplyDamageTime`, `DamageSweepDistance`, `DamageSweepRadius`,
  `ActionLength`, `PlayRate` from `Default__BP_ZombieMeleeAction_C` (and the boss variant), applies
  `zombie_damage_mult`, and derives the swing reach and duration.
- `world_survey` counts instances (nav mesh, game mode/state, controllers...). No `RecastNavMesh` /
  `NavMeshBoundsVolume` means the game's pathing AI cannot work on this map.

## 6. Taking over a zombie

On a map without a navmesh the game's behavior tree (a find-target service `BTS_ZombieFindTarget`, movement and the
attack task `BTT_ZombieAttack`) cannot path. In the author's logs, zombies driven by the stock tree on such maps
attacked the air, moved in stop-and-go steps and re-targeted the closest player on their own, which fights any
steering the mod adds. Calling `StopLogic` on the tree worked only ~12% of the time (6 of 48 attempts; `IsRunning`
stayed true, probably because of a running latent task). So `take_over`:

1. `swap_controller`: spawn a plain `AIController`, `Possess` the pawn, verify with `GetController`.
   If the swap is not visible yet, the result is **pending** and re-checked in `maintenance()` after 0.7 s.
2. On success the old controller (and its behavior tree) is destroyed.
3. Plan B (`take_over_stop`): keep the game's controller and call `StopLogic` on its `BrainComponent`.

With `takeover_immediate` (default) this happens as soon as a zombie is born on a map without a navmesh.
`sync_ctrl` then calls `SetControlRotation` and `K2_SetFocalPoint` ~11x/s so the controller (and therefore the
animation blueprint's head/aim) agrees with the body.

## 7. Targeting and steering

- **Target**: `pick_target` picks the nearest player (horizontal distance + 0.5 x height difference) and only switches
  when another is `target_hysteresis` times closer.
- **Planning** (`plan_steer`, `trace_hz` times per second per zombie):
  1. Probe the direct line to the goal with `LineTraceSingle` (waist-height ray, a low ray for jumpable obstacles,
     and a downward ground probe 140 cm ahead for ledges).
  2. If the waist-height ray is clear, walk straight (if the *low* ray is blocked while the waist ray is clear, it is a low obstacle: jump).
  3. If blocked, probe angular offsets (+-20, 40, 60, 83, 112 degrees) on both sides and take the smallest clear
     detour; *commit* to that side for ~1.1 s so the zombie does not oscillate at corners.
  4. No way through: if the blocker is a vehicle, start breaking it; otherwise turn around for a moment.
- **Near the target** (< 260 cm) with a clear ray the player is not treated as a wall.
- **Movement**: the planned direction is smoothed (about 420 deg/s), a separation term pushes zombies apart,
  and the result is sent to the game's character movement with `AddMovementInput` (so animations and physics stay the
  game's). `chase_mode=3`/the kinematic fallback (`kinematic_step`) uses `K2_SetActorLocation` with sweeps, simulated
  gravity and step-up, and writes the velocity into the movement component so the walk animation plays.
- **Facing**: the zombie faces where it walks; within `face_range`, or while attacking, it faces the target.
- **Ray channel**: `calibrate_trace` tests trace channels 0..5 downward from the player and picks the first that
  sees the ground (normally Visibility).

## 8. Combat

A swing requires: the zombie is owned by the mod, the target is within the 3D reach (`attack_range`, capped by the
game's sweep reach), the height difference is within `attack_height`, the zombie faces the target within
`attack_face_angle`, **no wall** is between them (`attack_los`, a ray stopped 55 cm before the target so the player's
own collision does not count), the cooldown elapsed and `IsPerformingMeleeAction` is false. Then
`PerformMeleeAction()` runs the game's own swing: animation, a sweep in front of the character at `ApplyDamageTime`,
`MeleeDamage` applied by the game. The zombie stands still for the swing duration. If the function keeps returning
`false`, `ServerPerformMeleeAction` is tried. Deaths are read with `IsDead` and bodies are removed after
`corpse_lifetime`.

## 9. Vehicles

- Players: when you drive, your controller is expected to possess the vehicle (`ABrickVehicle`, a pawn), so the
  player list contains the vehicle (the mod logs `veiculo=true` when it sees this). `is_vehicle_actor` checks the
  class chain for `BrickVehicle`.
- Bounds come from `GetActorBounds`; a ray toward the vehicle's center finds the *surface* point (decoded with the
  engine's own `BreakHitResult`, so no struct layouts are assumed). If the ray cannot see the vehicle, the bounding box
  is used as an approximation.
- **Occupied vehicle** = the target: the zombie walks to the surface, stops at `vehicle_reach`, turns to the contact
  point and swings.
- **Vehicle in the way** (player on foot behind a car): the direct ray reports a vehicle as the blocker; zombies go
  around when a side is clear; with no way around, or after `vehicle_breach_after` s without getting closer, they
  start a *breach* (8 s) against that vehicle.
- Each swing at a vehicle can scale `MeleeDamage` (`vehicle_damage_mult`, written right before the swing and restored
  after) and applies `AddImpulseAtLocation` on the first physics-simulating component of the hit chain.
- What the game's melee does to vehicle *bricks* is **unverified**; the first vehicle seen is dumped to the log
  (`DIAG VEICULO ::`) to help tune this.

## 10. Spawning

- **Ring**: random angle, radius in `[min_radius, max_radius]` around a random player.
- **Ground**: `find_ground` casts a ray from above (`z+220`, or `z+600` far away) and **bisects** the ray's length 10
  times to find the surface height without decoding hit structs; the point must have 150 cm of free head room.
- **Spawn-ahead**: for respawns (and every spawn with `spawn_ahead_all`) when the player's speed is above
  `spawn_ahead_min_speed`: pick an angle `phi` in `[spawn_side_min_deg, spawn_side_max_deg]` from the velocity
  direction on a random side, forward distance `f = speed x spawn_lead_time + margin`, lateral offset `f x tan(phi)`;
  the radius is capped at 85% of the (speed-scaled) despawn limit so a zombie never spawns already out of range.
- **Despawn**: farther than `despawn_distance + speed x spawn_lead_time` from the nearest player -> removed and queued
  to respawn; stuck for `recycle_stuck` seconds far from the player -> recycled the same way.

## 11. Logging, safety and performance

- `log_line` writes to `brickworks.txt` (through BrickWorks) **and** to `zombie_anymap.log`, flushing every line so a
  crash still leaves the last messages on disk.
- All game-memory reads are guarded (`safe_name`, validity by `GObjects` index, zero-initialized parameter buffers,
  existence checks before calling a function). The `perf_log` line reports mean/max milliseconds of `update` and
  rays per second (typically a fraction of a millisecond and a few dozen rays/s per zombie).
- `panic = "abort"` in both profiles: a panic would otherwise unwind through the game's frames.
