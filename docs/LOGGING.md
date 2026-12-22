# Reading `zombie_anymap.log`

The mod writes `zombie_anymap.log` to the game folder on every launch (the file is overwritten) and the same lines
also appear in `brickworks.txt`. Each line starts with the seconds since the mod loaded: `[  123.45] ...`.

> **Language note:** log messages are currently in **Brazilian Portuguese**. This page is the glossary. A pull
> request that translates them (or adds a `language=` option) is welcome.

## Startup

| Log text (pt-BR) | Meaning |
|---|---|
| `Zombie AnyMap v... carregado` | The DLL loaded; shows the working directory |
| `configuracao: Config {...}` | Every effective setting |
| `Tick do PlayerController ligado` | The per-frame hook is installed |
| `mapa carregado, estado reiniciado` | A map was loaded; mod state reset |
| `ferramentas: GameplayStatics=.. KismetSystemLibrary=.. AIController_simples=..` | Engine default objects found (all should be `true`) |
| `assinatura <Function>: ...` | Parameter names/offsets/sizes of the functions used (`BreakHitResult`, `LineTraceSingle`, `GetPlayerPawn`) |
| `teste de raio: canal N chao_abaixo=.. teto_acima=..` | Ray calibration per trace channel |
| `raios de colisao OK: usando o canal N` / `... NAO funcionaram ...` | Rays work / avoidance falls back to progress-based sidestepping |
| `jogador local: pawn=.. pos=.. vida=..` | The local player's pawn class |
| `jogador na lista: pawn=.. veiculo=..` | A player was added to the target list; `veiculo=true` means the pawn is a vehicle |

## Discovery

| Log text | Meaning |
|---|---|
| `CANDIDATO X` / `IGNORADO X (pawn=..)` | Classes considered / rejected as the zombie class |
| `classe escolhida = BP_Zombie_C` | The zombie class in use |
| `ATAQUE candidato F (sem parametros de entrada)` / `funcao de ataque escolhida = PerformMeleeAction` | The swing function |
| `golpe do zumbi: MeleeDamage=.. ApplyDamageTime=.. DamageSweepDistance=.. ...` | The game's swing numbers |
| `alcance de ataque usado = 160cm, duracao do golpe = 1.00s` | Derived reach and duration |
| `DIAG mundo (...): instancias: ...` | Counts of nav-mesh volumes, game mode/state, controllers... |
| `DIAG mundo: NAO ha RecastNavMesh ...` | The map has no navmesh: the mod takes over the zombies |
| `DIAG ... :: FUNC / VAR ...` | Class dumps (only with `dump_classes=1`, or the vehicle class) |

## Waves and spawning

| Log text | Meaning |
|---|---|
| `onda N comecou (X zumbis) \| jogadores=.. \| mortos ate agora: .. \| golpes ok/falhos: .. \| golpes em veiculo=.. \| quebras=.. \| trocas de alvo: .. \| spawns a frente=.. \| reciclados=..` | Start of wave N plus counters |
| `onda N concluida` | Wave cleared |
| `zumbi #N spawnado (...) em (x,y,z) a Rcm do jogador, chao=true` | A spawn (`chao=true` = ground found by rays) |
| `spawn A FRENTE: zumbi #N \| jogador V cm/s rumo=.. \| frente=.. lado=.. angulo=.. dist=..` | A spawn-ahead respawn |
| `spawn: nao achei chao livre em 8 tentativas` | No valid ground spot found this time |
| `SpawnActor devolveu null` | The engine refused the spawn (blocked location) |
| `3 zumbis sem controlador seguidos; pausando o spawn por 10s` | Zombies keep being born without a controller |
| `zumbi #N morreu (onda W; golpes ok=.. falhos=..)` | A zombie died |
| `zumbi #N preso ha Ns a Dcm do jogador: reciclado` | Recycled because stuck |

## AI takeover and movement

| Log text | Meaning |
|---|---|
| `controlador: ja_tinha=.. resultado=..` | Whether the zombie already had a controller |
| `zumbi #N assumido: controlador trocado por AIController simples` | The swap worked |
| `zumbi #N: Possess ainda nao refletiu; confiro em 0.7s` / `... refletiu com atraso` / `troca de controlador NAO pegou ... usando StopLogic` | Delayed swap handling |
| `zumbi #N assumido (plano B): IA do jogo parada via StopLogic` | The behavior tree was stopped instead |
| `zumbi #N parado a Dcm: o mod assume o controle` | Stuck zombie (navmesh maps): the mod takes over |
| `zumbi #N revive ANTES/DEPOIS: CMC[...]` | Attempt to re-enable the game's movement component |
| `zumbi #N -> movimento proprio` | Kinematic fallback movement engaged |
| `funcao Jump disponivel no zumbi: Some(true)` | Jump can be used |

## Combat and vehicles

| Log text | Meaning |
|---|---|
| `ataque: zumbi #N -> PerformMeleeAction em jogador\|VEICULO (dist=.. dz=.. erro_de_mira=..gr) resultado=true` | A swing (first ~12 are logged) |
| `PerformMeleeAction devolveu false 3x; usando ServerPerformMeleeAction` | Fallback swing |
| `jogador 0x...: vida A -> B (zumbis atacando: N)` | A player's health changed |
| `VEICULO visto (...)`, `VEICULO bounds: ...`, `DIAG VEICULO :: ...` | First vehicle seen and its class dump |
| `raio acertou objeto da classe X (contexto: ...) veiculo=..` | What the collision rays hit (once per class) |
| `zumbi #N: sem passagem; vai QUEBRAR o veiculo ...` / `... sem chegar mais perto e bloqueado por veiculo ...` | A breach started |
| `empurrao aplicado: componente=.. massa=.. impulso=..` / `empurrao: componente .. nao simula fisica` | Physics push result |

## Diagnostics

| Log text | Meaning |
|---|---|
| `DIAG zumbi #N [t+1s] idade=.. pos=.. dist_jogador=.. vel_jogo=.. \| modo: assumido=.. trocou_ctrl=.. forcado=.. proprio=.. \| alvo=.. dir=.. yaw=.. \| vida=.. morto=.. atacando=.. golpes_ok=.. \| controlador=.. cerebro_rodando=.. \| CMC[...]` | Snapshot of one of the first four zombies at 1 s / 4 s / 8 s |
| `desempenho (30s): update medio=..ms maximo=..ms \| raios=N (R/s) \| zumbis vivos=.. jogadores=..` | Cost of the mod |
| `voce NAO e o host desta partida (sem autoridade); o mod fica pausado aqui` | You are a client: the mod is paused |

## What to send in a bug report

The whole `zombie_anymap.log` (it is flushed line by line, so it is complete even after a crash). If the game
crashed, also the last lines of `brickworks.txt` (they may contain a Rust panic backtrace).
