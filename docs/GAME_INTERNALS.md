# Brick Rigs internals (as observed)

What the mod's diagnostic log revealed about Brick Rigs **1.11.5** (Unreal Engine 4). Everything here comes from
runtime reflection dumps and experiments, not from the game's source; names may change between versions.

## Zombie classes

```
BP_Zombie_C > Zombie > BaseCharacter > Character > Pawn > Actor > Object
BP_ZombieBoss_C > BP_Zombie_C > Zombie > ...
BP_ZombieAIController_C > BrickAIController > AIController > Controller > Actor > Object
BP_ZombieMeleeAction_C > MeleeAction > CharacterAction > Object
BP_ZombieBossMeleeAction_C > BP_ZombieMeleeAction_C > ...
BTS_ZombieFindTarget_C > BTService_BlueprintBase > BTService > ...   (behavior-tree service)
BTT_ZombieAttack_C > BTTask_BlueprintBase > BTTaskNode > ...         (behavior-tree task)
ZombieGameMode > BrickGameMode > GameMode > GameModeBase > Info > Actor
ZombieGameState > BrickGameState > GameState > ...
BP_Team_Zombies_C > BP_Team_Default_C > BrickTeam > Object
ZombieAnimInstance > CharacterAnimInstance > AnimInstance > Object
```

`BP_Zombie_C` has no event graph of its own; the behavior lives in the AI controller and its behavior tree.
`BP_ZombieAIController_C.ReceiveBeginPlay` runs the behavior tree. `BTS_ZombieFindTarget_C.GetClosestCharacter`
finds the closest character (via *get all actors of class*), which is why the stock AI flips between two players.

## `BaseCharacter` (the interesting functions)

| Function | Parameters | Notes |
|---|---|---|
| `PerformMeleeAction` | *none*, returns `bool` | Starts the character's melee action (animation + damage sweep). This is what the mod calls |
| `ServerPerformMeleeAction` | RPC | Server-side version, used as a fallback |
| `IsPerformingMeleeAction` | returns `bool` | True while a swing plays |
| `IsDead` / `IsAlive` | returns `bool` | |
| `GetHealth` | returns `float` | **Normalized 0..1** (a full bar is `1.0`); replicated as the byte `RepHealth` |

The first mod versions looked for functions *without any property* and therefore rejected `PerformMeleeAction`
because of its `ReturnValue`, fell back to a flat damage of `8.0`, and killed players instantly.

## Melee action numbers (`Default__BP_ZombieMeleeAction_C`, identical for the boss action)

| Variable | Value |
|---|---|
| `MeleeDamage` | `0.35` (35% of a health bar) |
| `ApplyDamageTime` | `0.25` s after the swing starts |
| `DamageSweepDistance` | `150` cm |
| `DamageSweepRadius` | `30` cm |
| `ActionLength` / `PlayRate` | `1.0` s / `1.0` |

The damage is a *sweep in front of the character*, which is why facing the target and having no wall in between
matter.

## Movement

- `CharacterMovement` is a standard `CharacterMovementComponent`: `MaxWalkSpeed` = `450`, `MovementMode` = `1`
  (walking) for working zombies. A pawn **without a controller does not simulate** (no gravity, no movement), so a
  zombie spawned with `SpawnActor` must have a controller (`fix_controller`).
- The stock behavior tree needs a navmesh to move. Sandbox maps have none (`RecastNavMesh = 0`,
  `NavMeshBoundsVolume = 0`, only a `NavigationSystemV1`), so the mod takes over there.
- Calling `StopLogic` on the zombie's `BrainComponent` stopped the tree in only 6 of 48 attempts (`IsRunning` stayed
  `true`). Replacing the controller removes the tree for good.

## Players and vehicles

- `GetNumPlayerControllers` does not exist in this build. `GetPlayerPawn(world, index)` exists (index `0` verified in
  logs; v0.8 queries `0..7`, the extra indices are not field-tested yet).
- When you drive, the pawn of your `PlayerController` is expected to be a **vehicle** (`ABrickVehicle`), and
  passengers appear to be separate character actors. This follows from the BrickRust SDK definitions and has **not
  been confirmed in a log yet** (v0.8 logs `jogador na lista: ... veiculo=true` when it happens). The SDK documents
  `ABrickVehicle` (bounds, flags, brick lists) and `UBrick` (a `UObject`, not an actor, with a replicated
  `BrickDamage` state and an internal `ReceiveDamageInternal`).
- Brick Rigs' damage model is mostly physical (impacts, connection strength) plus bullets/explosions/fire. It is
  **not known** whether `MeleeAction` damage reaches vehicle bricks, so the mod also pushes vehicles with a physics
  impulse; the log is designed to find out (`DIAG VEICULO ::` class dump, `empurrao aplicado`, `ataque: ... em VEICULO`).

## Engine facts the mod relies on

- `LineTraceSingle` (KismetSystemLibrary) works through `ProcessEvent` with parameters filled **by name**; hit objects
  are decoded with `GameplayStatics::BreakHitResult` so no `FHitResult` layout is assumed.
- `AAIController::K2_SetFocalPoint`, `AController::SetControlRotation`, `K2_SetActorRotation`, `AddMovementInput`,
  `Jump`, `GetActorBounds`, `AddImpulseAtLocation` are all Blueprint-callable and used through reflection.
- BrickRust's `FField` has no vtable in its Rust struct although the real object does; property lists must be walked
  through `FProperty`. (Walking them as `FField` crashed v0.5.0.)
