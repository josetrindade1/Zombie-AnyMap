# Changelog

All notable changes to Zombie AnyMap. The project follows semantic-ish versioning while in beta
(`0.x`: anything may change). Versions before 0.8 were pre-release builds shared privately; they are
listed here for history.

## [1.2.0]

Not tested in game yet (compiles; unit tests for the pure logic pass).

### Fixed
- Multiplayer guests had no HUD (it was only created before a guest had a player controller).
- Guests saw every zombie as a normal one, with no ragdoll and no rising from the ground.
- With many zombies, the crowd's push could make them walk the wrong way (worst around vehicles).
- Zombie heads could stay turned to a fixed direction (the replicated view angle was never set).
- A zombie under or over the player stood still; the lifetime limit removed fighting zombies; unconscious
  ones held a slot; the boss could be lost; a late swing could hurt; stutter from repeated asset searches.
- The HUD log was written inside `brickworks/`; `scripts/build.sh` failed with newer Cargo.

### Changed
- AI: aims at where the player is now on a clear path, cuts off moving cars, looks at the player when walking
  toward him, no longer treats players as walls, tries to get loose when stuck, better spawn spots.
- HUD reorganized; every player (guests too) chooses what to show and where.

### Added
- HUD in English or Portuguese, following the game's language.
- Outdated-version notice and "Update now" button (releases ship `zombie_anymap.dll` as a loose asset).
- `players_scale`, `max_wave_size`, `speed_per_wave`, `downed_timeout`.

## [1.1.0]

> Compiled (cross-built with MinGW) and unit-tested on the pure parts; not field-tested in the game.

### Added
- HUD for every player in multiplayer who has the mod installed. The host sends the data; only the host can
  configure. Players without the mod are not sent anything.
- The host chooses whether the minimap, status card and wave announcements are shown.
- "Padrão" page: what differs from the mod's defaults (click to restore) and the full list of defaults.

### Changed
- Status card: wave progress, distance to the nearest zombie, boss warning, colored state; placed below the
  game's help banner (`hud_top`).
- Minimap: range rings, direction marker, boss marker, danger pulse. Larger wave announcements and countdown.

## [1.0.5]

> Compiled (cross-built with MinGW) and unit-tested on the pure rules; not field-tested in the game.

### Fixed
- Zombies far from a car being thrown, sometimes repeatedly: the hit test used the vehicle's axis-aligned box
  plus a large margin. It now uses rays against the vehicle's real shape, with a 2.5 s cooldown.
- Zombies stopping about 1.6 m away while attacking: they now keep walking in during the swing (`attack_close`),
  and neighbours no longer push each other back out of reach.
- Swings that take no health: the mod checks the player's health after each swing and applies the damage
  if the game did not (`damage_fallback`).

### Added
- Ragdoll when run over fast, followed by getting up (`ragdoll`, `ragdoll_min_speed`). The get-up is procedural:
  the game has no such animation. In multiplayer only the host sees the ragdoll.
- Swings aim at where a moving player will be, and a group no longer swings in perfect sync.

## [1.0.4]

> Compiled (cross-built with MinGW) and unit-tested on the pure geometry; not field-tested in the game.

### Fixed
- Zombies drawn turned sideways while their actor faced the player: the mod now measures the body direction
  from the skeleton's bones and rotates the mesh (`face_fix`; manual override `mesh_yaw_fix`).
- Zombies lingering on a car after the player left it: progress timers, breach and vehicle aim are reset when
  the goal changes, a car is only broken when the player is next to it, and getting in or out is noticed at once.
- Cars launched by zombies: zombies let fast vehicles through (the knockback still throws them), character
  movement no longer pushes physics objects, spawns avoid cars and their path, and shoves are limited by the
  part's mass and the car's speed (`vehicle_guard`).

### Added
- Zombies walk around a car that is between them and the player, and aim ahead of a running player (`intercept`).
- Run-over damage (`runover_damage`), since a zombie no longer collides with a fast car.

### Changed
- Path rays ignore zombies, alive or dead, so they are no longer treated as walls.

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
