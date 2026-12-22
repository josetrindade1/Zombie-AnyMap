# Troubleshooting

Always start by opening **`zombie_anymap.log`** in the game folder (see [LOGGING.md](LOGGING.md)). Attach it when you
open an issue.

## The installer window closes immediately
Use the `install.bat` from the **extracted** folder (not from inside the zip). If Steam is not in the default
location, drag your `Brick Rigs` folder onto `install.bat`. If the copy fails, run it as administrator, or copy the
contents of `game\` into the game folder by hand (see the README table).

## The game crashes or closes right after starting
- Your game version is probably not 1.11.x (BrickRust's code signatures are version-specific). `brickworks.txt` may
  contain a Rust panic such as `function not found: ...` or `Version mismatch!`. Remove the mod with `uninstall.bat`
  and open an issue with your game version.
- Another mod may conflict. Try removing other DLLs from `brickworks\` one at a time.
- If the last lines of `zombie_anymap.log` show a dump or a class name, include them in the report: the log is
  flushed line by line so it shows where it stopped.

## No zombies appear
1. Is `zombie_anymap.log` created? If not, the DLL did not load: check that `xinput1_3.dll` and `brickworks.dll` are in
   `BrickRigs\Binaries\Win64\` and the two MinGW DLLs are in the game root.
2. `Tick do PlayerController ligado` missing -> the hook was not installed.
3. `nenhuma classe de zumbi carregada ainda` -> the zombie class is only created after the game loads it. The mod
   retries every 5 s; walk around or start the game's own zombie mode once, then return to your map. You can also
   set `zombie_class=` to the name shown in `CANDIDATO` lines.
4. `voce NAO e o host desta partida` -> you are a client; only the host spawns zombies.
5. `spawn: nao achei chao livre` repeating -> raise `max_radius` or set `ground_spawn=0`.
6. You are still inside `start_delay` (15 s by default).

## Zombies spawn but stand still
- Check `controlador:` lines: a zombie born without a controller cannot move (`fix_controller=1` must be on).
- On maps with a navmesh the game's AI is used; if it does not move them, the mod takes over after ~2 s
  (`zumbi #N parado ...`). Set `takeover_immediate=1` (default) / `ai_takeover=1`.
- `chase_mode=0` disables all forced movement.
- Look for `troca de controlador NAO pegou`: the plan B (`StopLogic`) may leave the tree running; please report it.

## Zombies walk but never hit (or hit too hard / too soft)
- `ataque: ... resultado=false` repeatedly -> the game refused the swing; the mod then tries
  `ServerPerformMeleeAction`. Report the log.
- No `ataque:` lines -> the zombie never satisfied the conditions: check `attack_range`, `attack_height`,
  `attack_face_angle`, and `attack_los` (a wall between you and the zombie blocks the swing on purpose).
- Damage: `zombie_damage_mult` (the game's hit is 0.35 of a full health bar). `own_damage` is an *extra* hit.
- `jogador ...: vida A -> B` lines show the real damage per hit.

## Zombies walk into walls / get stuck on buildings
- `raios de colisao OK` should appear. If not (`NAO funcionaram`), avoidance is off: report the `teste de raio` lines.
- `obstacle_avoid=1`, `trace_length` (raise it for big buildings), `trace_hz`.
- Stuck zombies are recycled after `recycle_stuck` seconds and respawn (ahead of you if you are moving).

## Zombies look in the wrong direction
- Make sure `face_control=1`. A zombie whose controller swap failed keeps the game's controller, which can keep a stale
  focus; look for `troca de controlador NAO pegou` and report it.

## Vehicles are not damaged
The mod hits vehicles with the game's own melee swing and adds a physics push. If the game's melee ignores vehicle
bricks, only the push works. Check `ataque: ... em VEICULO`, `empurrao aplicado: massa=..` and the `DIAG VEICULO ::`
class dump in the log, and open an issue with the log — it is exactly the information needed to improve this.
Try `vehicle_push_impulse=60000`, `vehicle_breach_after=2`.

## The log is huge / the game stutters
Set `dump_classes=0`, `debug_dump=0`, `diag_snapshots=0`, `perf_log=0` (or `debug_log=0`). The `perf_log` line tells you
the cost of the mod; lower `trace_hz` and `max_alive` if it is high.
