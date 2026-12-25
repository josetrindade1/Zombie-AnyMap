# Zombie AnyMap

[English](README.md) · [Referência de configuração](docs/CONFIGURATION.md) · [Arquitetura](docs/ARCHITECTURE.md) · [Solução de problemas](docs/TROUBLESHOOTING.md) · [Changelog](CHANGELOG.md)

> Um mod beta de sobrevivência contra zumbis para o **Brick Rigs** que funciona em **mapas normais e customizados** — ondas configuráveis, IA própria, desvio de obstáculos, combate corpo a corpo, quebra de veículos e configuração por arquivo INI. Feito com [BrickWorks / BrickRust](https://github.com/KoT3isGood/brickrust).

O Brick Rigs tem um modo zumbi, mas ele só funciona nos mapas preparados para isso. O **Zombie AnyMap coloca os zumbis do próprio jogo em qualquer mapa** (inclusive mapas da Workshop) e troca a parte da IA que depende de *navmesh* por uma IA própria: eles perseguem, contornam prédios, pulam obstáculos baixos, batem em você com o golpe original do jogo e até quebram o seu carro se você se esconder nele.

## Recursos

- **Funciona em qualquer mapa**: descobre a classe do zumbi (`BP_Zombie_C`) em tempo de execução; spawn em anel ao redor dos jogadores **em cima do chão de verdade** (raios de colisão), com modo de ondas, modo infinito, chefe opcional, limite de zumbis vivos, limpeza de corpos e reciclagem de zumbis presos.
- **IA própria** (usada onde a IA do jogo não consegue andar, ou seja, mapas sem navmesh): troca o controlador do zumbi, escolhe o **jogador mais próximo com histerese** (com 2 jogadores ele não fica alternando), **desvia de paredes com raios de colisão**, não cai de bordas, pula obstáculos baixos, não se empilha com outros zumbis, olha para onde anda (e para você quando perto).
- **Combate**: usa o golpe do próprio jogo (`PerformMeleeAction`: animação, dano e cooldown reais; um golpe tira 35% da vida por padrão). Só bate se o alvo estiver ao alcance 3D, na mesma altura, de frente e **sem parede no meio**.
- **Veículos**: se você dirige ou se protege atrás de um veículo, os zumbis dão a volta quando dá; quando não dá (ou após alguns segundos sem progresso) eles **quebram o veículo** com o dano de golpe do jogo e o **empurram** com um impulso físico — gradual, nunca instantâneo.
- **Spawn à frente**: zumbis que ficaram para trás reaparecem **à frente** do jogador em movimento, **longe e para os lados** (nunca bem na frente, nunca atrás), mais longe quanto mais rápido você anda.
- **Multiplayer**: o host enxerga todos os jogadores e cada zumbi escolhe o mais próximo; só o host/solo controla os zumbis.
- **Diagnóstico**: log completo (`zombie_anymap.log`).

## Status

**Beta**, desenvolvido para o **Brick Rigs 1.11.x no Windows**. Testado em campo até a v0.7 (solo e com 2 jogadores). **Novos na v0.8 e ainda sem teste em campo:** ataque/quebra/empurrão de veículos, spawn à frente, sincronia de rotação da cabeça, lista de jogadores corrigida e reciclagem de zumbis presos. O quanto o golpe do jogo machuca *blocos de veículo* é incerto (veja [docs/GAME_INTERNALS.md](docs/GAME_INTERNALS.md)). Atualizações do jogo podem quebrar o mod.

## Instalação

1. Baixe o `ZombieAnyMap-v*-windows.zip` na página de [Releases](https://github.com/josetrindade1/Zombie-AnyMap/releases) (ou compile, veja abaixo).
2. **Feche o jogo**, extraia o zip **inteiro** e execute `install.bat`. Se o Steam não estiver no caminho padrão, arraste a pasta `Brick Rigs` em cima do `install.bat`.
   - Instalação manual: copie o conteúdo de `game/` para a pasta `Brick Rigs`, mantendo as subpastas (`xinput1_3.dll` e `brickworks.dll` em `BrickRigs\Binaries\Win64\`; `zombie_anymap.dll` em `brickworks\`; as duas DLLs `libgcc_s_seh-1.dll` e `libwinpthread-1.dll` na raiz).
3. Abra o jogo, entre em qualquer mapa e ande por aí. A primeira onda começa após 15 s (`start_delay`).
4. As configurações ficam em `zombie_anymap.ini` na pasta do jogo (criado na primeira execução). Para desinstalar, use `uninstall.bat`.

Você precisa ser o **host** (ou jogar sozinho): o mod se pausa sozinho em clientes (`require_authority`).

## Configuração

Edite `zombie_anymap.ini` com o jogo fechado. Todas as 73 opções estão em **[docs/CONFIGURATION.md](docs/CONFIGURATION.md)** (em inglês, com *presets*). As mais úteis:

| Chave | Padrão | O que faz |
|---|---|---|
| `max_alive` | `10` | Zumbis vivos ao mesmo tempo |
| `wave_mode`, `wave_start`, `wave_growth` | `1`, `6`, `3` | Ondas ou infinito, e o tamanho |
| `zombie_damage_mult` | `1.0` | Multiplicador do dano do golpe do zumbi |
| `attack_interval` | `1.6` | Segundos entre golpes |
| `spawn_ahead` | `1` | Reaparecer à frente do jogador em movimento |
| `vehicle_attack` | `1` | Zumbis contornam/quebram veículos |
| `boss_every_waves` | `0` | Chefe a cada N ondas (0 = desligado) |

## Logs e problemas

O mod grava `zombie_anymap.log` na pasta do jogo (sobrescrito a cada abertura). As mensagens estão em português; [docs/LOGGING.md](docs/LOGGING.md) tem um glossário e [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) lista os problemas comuns. Ao abrir uma *issue*, anexe o log.

## Compilar

Em Linux, WSL ou CI (compila para `x86_64-pc-windows-gnu`):

```bash
sudo apt-get install gcc-mingw-w64-x86-64 git zip
rustup target add x86_64-pc-windows-gnu
bash scripts/build.sh      # loader + proxy + mod -> dist/bin/
bash scripts/package.sh    # zip de release       -> dist/
```

Detalhes em [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Licença e créditos

[MIT](LICENSE). Feito sobre o **BrickRust / BrickWorks** de [KoT3isGood](https://github.com/KoT3isGood/brickrust) (MIT) — veja [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). *Brick Rigs* pertence aos seus desenvolvedores; este é um mod de fã, **não afiliado nem endorsado por eles**. Use por sua conta e risco.

## HUD no multiplayer (1.1.0)

- Cada jogador que quiser ver o HUD precisa instalar o mod (o mesmo `install.bat`, mesma versão do host).
- Só o host configura, inclusive se o minimapa, o cartão e os avisos aparecem para todos.
- Quem não tem o mod joga normalmente e não recebe nada.
