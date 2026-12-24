# Changelog

All notable changes to Zombie AnyMap. The project follows semantic-ish versioning while in beta
(`0.x`: anything may change). Versions before 0.8 were pre-release builds shared privately; they are
listed here for history.

## [1.0.3]

> Not compiled or field-tested yet.

### Fixed
- Root cause of the "watcher" zombies: `FActorSpawnParameters` went to the engine with an uninitialised byte
  (`bRemoteOwned` / `bDeferConstruction`). The parameters are now fully zeroed, and a zombie or controller
  born without authority is destroyed immediately.

## [1.0.2]

> Not compiled or field-tested yet.

### Fixed
- "Watcher" zombies: the claw swing of the rising animation could stay running forever, which keeps the
  character's movement off. The swing was removed; a swing lasting over 4s now replaces the zombie.
- A zombie "falling" without moving was never counted as stuck.

## [1.0.1]

> Not compiled or field-tested yet.

### Fixed
- "Watcher" zombies (only stand and stare): zombies idle for `observer_timeout` seconds are replaced at any
  distance, and living zombies the mod no longer tracks are removed. Both log an `OBSERVADOR` line.

### Changed
- All zombies have green skin; variants change only shirt and pants.

## [1.0.0]

> Not compiled or field-tested yet.

### Added
- In-game panel (F6) built on BrickRigsHud: on/off, restart, clear, skip/previous/choose wave, spawn a variant,
  freeze, difficulty presets, every numeric and boolean option, status card, radar and wave banner.

### Changed
- Only the host runs the mod (`require_authority` is now always on).

### Fixed
- On a listen server the mod ran once per connected player each frame (timers too fast).

## [0.9.0]

> Not compiled or field-tested yet.

### Added
- Rising-from-the-ground spawn animation with the game's dirt particle and sound.
- Five variants with their own `Skin_Color` / `Shirt_Color` / `Pants_Color`, size, speed, damage and push strength.
- Horde pushing: zombies on the same vehicle add their force.
- Moving vehicles throw zombies and lose a little speed.

## [0.8.2]

> Not compiled or field-tested yet.

### Fixed
- Plan B now releases and re-possesses the zombie, which cleans up the game's behavior tree for good
  (`bStopAILogicOnUnposses=true`, `bStartAILogicOnPossess=false` in `BP_ZombieAIController`).
- Unconscious zombies are no longer driven, counted as stuck or "revived" (`IsUnconscious`).

## [0.8.1]

> Not compiled or field-tested yet.

### Fixed
- Waves could never end: stuck or left-behind zombies were requeued without limit (now up to 2x the wave size).
- Zombies removed by `zombie_lifetime` were counted as kills.
- Kinematic movement lost the horizontal step when the single diagonal sweep hit the floor.

### Changed (experimental)
- `UnPossess` on the game's controller before the new one possesses the zombie.
- The behavior tree component's tick is disabled after `StopLogic`.

## [0.8.0] — vehicles, spawn-ahead, head/rotation sync

> Compiles; **not field-tested yet** (see the README status section).

### Added
- **Vehicles** (`vehicle_attack`): when the player is driving (the pawn is an `ABrickVehicle`) or hiding behind a
  vehicle, zombies go around it when there is a way; when there is not, or after `vehicle_breach_after` seconds
  without getting closer, they face the hull (surface found with a ray) and hit it with the game's own melee swing.
  `vehicle_push` adds a physics impulse at the contact point; `vehicle_damage_mult` scales the swing damage.
- **Spawn-ahead** (`spawn_ahead`, `spawn_ahead_*`, `spawn_lead_time`, `spawn_side_*_deg`): zombies removed for being
  left behind respawn ahead of the moving player, far away and to the sides, farther the faster the player moves.
  The despawn limit grows with speed.
- `recycle_stuck`: a zombie stuck for N seconds far from the player is recycled.
- `face_control`: syncs the AI controller's rotation and focal point with the body so the head/aim follows.
- Player velocity tracking; hit-object decoding with the engine's `BreakHitResult`; per-wave counters in the log;
  log lines for players, vehicles and ray hits.

### Fixed
- The first zombie could spawn far away: the player position was only refreshed while zombies existed.
- `GetNumPlayerControllers` does not exist in this game version, so only player 0 was seen; now iterates
  `GetPlayerPawn(0..7)`.
- A delayed `Possess` was treated as a failure and the new controller destroyed; it is now re-checked after 0.7 s
  before falling back to `StopLogic`. (Zombies left with the old controller kept turning their heads to a stale focus.)

### Repository
- Source comments translated to English; default INI embedded from `config/zombie_anymap.ini`; reproducible
  build scripts, CI and documentation.

## [0.7.0] — controller swap, targeting, collision rays, real melee

### Added
- Replace the zombie's controller with a plain `AIController` (the game's `StopLogic` only stopped the behavior
  tree in ~12% of attempts and the tree kept targeting, attacking the air and strafing).
- Nearest-player targeting with hysteresis (`target_hysteresis`).
- Collision-ray steering (`LineTraceSingle`): avoids walls, ledges, jumps low obstacles; channel auto-calibration.
- Ground-snapped spawning by ray bisection (`ground_spawn`).
- Melee through the game's `PerformMeleeAction` (the function has only a `ReturnValue`; the old filter rejected
  it). Reads `MeleeDamage`, `DamageSweepDistance`... from the `MeleeAction` default object; `zombie_damage_mult`.
- Attack gating: 3D reach, height difference, facing angle and **line of sight** (fixes hits through walls and from
  under boats). Performance summary every 30 s.

### Fixed
- Instant kill on touch: with no attack function found the mod applied a flat damage of 8.0 on a 0..1 health scale.
- Falling zombies were treated as stuck.

## [0.6.0]
- File log `zombie_anymap.log`; zombies always face the player when close; flank/separation steering; death detection
  (`IsDead`) and corpse clean-up; reviving the movement component; velocity written for the walk animation.

## [0.5.x]
- AI takeover by stopping the behavior tree; melee function detection; fix for a crash caused by reading a
  property list with the wrong layout (0.5.1).

## [0.4.0]
- Kinematic fallback movement with gravity and step-up; optional boss; class/function dump in the log.

## [0.3.0]
- Host-authority gate; destroy zombies born without a controller; jump when stuck; config moved to the game folder
  (the loader tried to load the `.ini` inside `brickworks\` as a DLL).

## [0.2.0]
- Create the controller of zombies born without one; forced movement through `AddMovementInput`.

## [0.1.0]
- First working build: runtime discovery of `BP_Zombie_C`, ring spawning, waves, INI configuration.
