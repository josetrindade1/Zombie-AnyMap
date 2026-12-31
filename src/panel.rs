//! In-game panel and status overlay (BrickHud). The HUD draws on the game thread, outside `update`,
//! so it only queues commands; `run_commands` executes them on the next tick.
use super::*;
use crate::lang::tr;
use crate::{hud, net, release, update, wire};
use brickhud::prelude::*;

pub(crate) static mut IS_HOST: Option<bool> = None;
pub(crate) static mut PAUSED: bool = false;
pub(crate) static mut FROZEN: bool = false;
static mut CMDS: Vec<Cmd> = Vec::new();
/// zombie offsets from the local player (metres) and kind
static mut RADAR: Vec<(i16, i16, u8)> = Vec::new();
static mut LAST_MELEE: f32 = 1.0;

#[derive(Clone, Copy)]
enum Cmd {
    Goto(u32),
    Restart,
    ClearAll,
    EndWave,
    StartNow,
    Spawn(usize, u32),
}

pub(crate) unsafe fn init(anchor: usize) {
    brickhud::runtime::start(
        anchor,
        brickhud::runtime::Options { file_stem: "zombie_anymap_hud", version: VERSION, theme: Theme::brick_rigs() },
        std::path::PathBuf::from(config::CONFIG_PATH),
        std::path::PathBuf::from("zombie_anymap_presets"),
        Box::new(Panel::new()),
    );
}

pub(crate) unsafe fn reset() {
    CMDS.clear();
    RADAR.clear();
    IS_HOST = None;
    PAUSED = false;
    FROZEN = false;
}

unsafe fn clear(st: &mut State) {
    for z in st.zombies.drain(..) {
        destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
    }
    for (h, _) in st.corpses.drain(..) {
        destroy_actor(&h);
    }
    st.to_spawn = 0;
    st.boss_pending = false;
    RADAR.clear();
}

fn to_start(st: &mut State) {
    st.phase = Phase::Delay;
    st.clock = 0.0;
    st.wave = 0;
    st.killed_total = 0;
}

/// Mod switched off: remove everything once and wait at the start.
pub(crate) unsafe fn disable() {
    CMDS.clear();
    if let Some(st) = STATE.as_mut() {
        if st.wave > 0 || !st.zombies.is_empty() {
            clear(st);
            to_start(st);
        }
    }
}

/// Damage changed in the panel: write it to the game's melee defaults again.
pub(crate) unsafe fn sync_melee() {
    let m = cfg().zombie_damage_mult;
    if m != LAST_MELEE {
        if let Some(st) = STATE.as_ref() {
            if !st.melee_cdos.is_empty() {
                set_melee_mult(&st.melee_cdos, m);
                LAST_MELEE = m;
            }
        }
    }
}

pub(crate) unsafe fn run_commands(st: &mut State) {
    for cmd in std::mem::take(&mut CMDS) {
        let c = cfg();
        match cmd {
            Cmd::Goto(n) => {
                clear(st);
                begin_wave(st, n.max(1));
            }
            Cmd::Restart => {
                clear(st);
                to_start(st);
                PAUSED = false;
                FROZEN = false;
            }
            Cmd::ClearAll => {
                clear(st);
                PAUSED = true;
            }
            Cmd::EndWave => {
                clear(st);
                st.phase = Phase::Pause;
                st.phase_timer = c.wave_pause;
            }
            Cmd::StartNow => {
                PAUSED = false;
                if !matches!(st.phase, Phase::Active) {
                    let next = st.wave + 1;
                    begin_wave(st, next);
                }
            }
            Cmd::Spawn(v, n) => {
                horde::FORCE = Some(v);
                for _ in 0..n {
                    if !spawn_one(st, false) {
                        ilog!("painel: nao deu para spawnar agora");
                        break;
                    }
                }
                horde::FORCE = None;
            }
        }
    }
}

/// The zombies around `me`, nearest first, as the minimap needs them.
pub(crate) unsafe fn blips(st: &State, me: FVector) -> Vec<(i16, i16, u8)> {
    let mut all: Vec<(f32, (i16, i16, u8))> = Vec::new();
    for z in st.zombies.iter() {
        if obj_valid(z.ptr, z.idx) {
            if let Some(p) = get_actor_location(z.ptr as *mut AActor) {
                let (dx, dy) = ((p.x - me.x) / 100.0, (p.y - me.y) / 100.0);
                let kind = z.variant as u8 | if z.boss { wire::BOSS } else { 0 };
                all.push((dx * dx + dy * dy, (dx.round() as i16, dy.round() as i16, kind)));
            }
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().take(wire::MAX_BLIPS).map(|x| x.1).collect()
}

pub(crate) unsafe fn update_radar(st: &State, me: FVector) {
    RADAR = blips(st, me);
}

/// The HUD data as it is now, with the host's choices of what to show.
pub(crate) unsafe fn hud_state(st: &State, blips: Vec<(i16, i16, u8)>) -> wire::HudState {
    let c = cfg();
    let (phase, secs) = match st.phase {
        Phase::Delay => (wire::DELAY, c.start_delay - st.clock),
        Phase::Pause => (wire::PAUSE, st.phase_timer),
        Phase::Active => (wire::ACTIVE, 0.0),
    };
    let mut flags = 0;
    for (on, bit) in [(c.hud_status, wire::SHOW_STATUS), (c.hud_radar, wire::SHOW_RADAR), (c.hud_banner, wire::SHOW_BANNER), (PAUSED, wire::STOPPED)] {
        if on {
            flags |= bit;
        }
    }
    let boss = c.boss_every_waves > 0 && st.wave > 0 && st.wave % c.boss_every_waves == 0;
    let total = if c.wave_mode && st.wave > 0 { st.wave_size + boss as u32 } else { 0 };
    let left = st.zombies.len() as u32 + st.to_spawn + st.boss_pending as u32;
    wire::HudState {
        wave: st.wave,
        alive: st.zombies.len() as u32,
        left,
        kills: st.killed_total,
        total: if total > 0 { total.max(left) } else { 0 },
        phase,
        secs: secs.max(0.0).ceil() as u32,
        flags,
        range_m: (c.hud_radar_range / 100.0).max(5.0) as u32,
        top: c.hud_top.max(0.0) as u32,
        blips,
        version: VERSION.to_string(),
    }
}

fn push(c: Cmd) {
    unsafe { CMDS.push(c) }
}

pub(crate) struct Panel {
    page: usize,
    wave_pick: u32,
    spawn_variant: usize,
    spawn_count: u32,
    anim: hud::Anim,
    /// "restore everything" needs a second click
    confirm_reset: bool,
    /// seconds the outdated notice is still shown, and what it was about
    notice_left: f32,
    noticed: Option<release::Version>,
}

impl Panel {
    /// Shown for a while when a newer version exists (on GitHub, or on the host's computer).
    fn warn_outdated(&mut self, ui: &mut Ui, dt: f32, canvas: (f32, f32), state: Option<&wire::HudState>) {
        let (mut newest, mut from_host) = match update::status() {
            update::Status::Outdated { latest, .. } => (Some(latest), false),
            _ => (None, false),
        };
        if let Some(v) = state.and_then(|s| release::parse_version(&s.version)) {
            if v > update::current() && Some(v) > newest {
                (newest, from_host) = (Some(v), true);
            }
        }
        let Some(newest) = newest else { return };
        if self.noticed != Some(newest) {
            self.noticed = Some(newest);
            self.notice_left = 20.0;
        }
        if self.notice_left <= 0.0 {
            return;
        }
        self.notice_left -= dt;
        let title = format!("{} ({} < {})", tr("ZOMBIE ANYMAP DESATUALIZADO", "ZOMBIE ANYMAP IS OUTDATED"), update::show(update::current()), update::show(newest));
        let sub = if from_host {
            tr("O host usa uma versão mais nova. Abra o painel (F6) para atualizar.", "The host has a newer version. Open the panel (F6) to update.")
        } else {
            tr("Abra o painel (F6) para atualizar.", "Open the panel (F6) to update.")
        };
        hud::notice(ui, canvas, &title, sub);
    }

    fn new() -> Panel {
        Panel { page: 0, wave_pick: 5, spawn_variant: 0, spawn_count: 1, anim: Default::default(), confirm_reset: false, notice_left: 0.0, noticed: None }
    }

    fn game(&mut self, ui: &mut Ui, cx: &mut HudContext, c: &mut Config) {
        let (host, st) = unsafe { (IS_HOST, STATE.as_ref()) };
        ui.section("Mod", |ui| {
            ui.toggle(tr("Zombie AnyMap ligado", "Zombie AnyMap enabled"), &mut c.enabled);
            let who = match host {
                Some(true) => tr("Você é o host", "You are the host"),
                Some(false) => tr("Só o host controla o mod", "Only the host controls the mod"),
                None => tr("Entre em um mapa", "Load a map"),
            };
            ui.info(tr("Situação", "Status"), who);
            if let Some(st) = st {
                ui.info(tr("Onda", "Wave"), &st.wave.to_string());
                ui.info(tr("Vivos / na fila", "Alive / queued"), &format!("{} / {}", st.zombies.len(), st.to_spawn));
                ui.info(tr("Mortos", "Killed"), &st.killed_total.to_string());
            }
        });
        ui.enabled(host == Some(true) && c.enabled, |ui| {
            ui.section(tr("Ondas", "Waves"), |ui| {
                let wave = st.map(|s| s.wave).unwrap_or(0);
                if ui.button(tr("Próxima onda", "Next wave"), tr("Pular", "Skip")) {
                    push(Cmd::Goto(wave + 1));
                }
                if ui.button(tr("Onda anterior", "Previous wave"), tr("Voltar", "Back")) {
                    push(Cmd::Goto(wave.saturating_sub(1)));
                }
                ui.slider_u32(tr("Escolher onda", "Pick wave"), &mut self.wave_pick, 1, 100, "");
                if ui.button(tr("Ir para a onda escolhida", "Go to picked wave"), tr("Ir", "Go")) {
                    push(Cmd::Goto(self.wave_pick));
                }
                if ui.button(tr("Começar sem esperar", "Start without waiting"), tr("Agora", "Now")) {
                    push(Cmd::StartNow);
                }
                if ui.button(tr("Encerrar a onda atual", "End the current wave"), tr("Encerrar", "End")) {
                    push(Cmd::EndWave);
                }
            });
            ui.section(tr("Controle", "Control"), |ui| {
                unsafe {
                    ui.toggle(tr("Pausar novos zumbis", "Pause new zombies"), &mut PAUSED);
                    ui.toggle(tr("Congelar zumbis", "Freeze zombies"), &mut FROZEN);
                }
                if ui.button_wide(tr("Apagar todos os zumbis (e pausar)", "Remove all zombies (and pause)"), ButtonStyle::Danger) {
                    push(Cmd::ClearAll);
                    cx.say(tr("Zumbis apagados; novos pausados", "Zombies removed; spawning paused"));
                }
                if ui.button_wide(tr("Reiniciar do zero", "Restart from zero"), ButtonStyle::Accent) {
                    push(Cmd::Restart);
                    cx.say(tr("Reiniciando", "Restarting"));
                }
            });
            ui.section(tr("Invocar agora", "Spawn now"), |ui| {
                ui.picker(tr("Tipo", "Type"), &mut self.spawn_variant, &[tr("comum", "common"), tr("corredor", "runner"), tr("tanque", "tank"), tr("bruto", "brute"), tr("saltador", "jumper")]);
                ui.slider_u32(tr("Quantidade", "Amount"), &mut self.spawn_count, 1, 20, "");
                if ui.button(tr("Invocar perto de mim", "Spawn near me"), tr("Invocar", "Spawn")) {
                    push(Cmd::Spawn(self.spawn_variant, self.spawn_count));
                }
            });
        });
        ui.section(tr("Dificuldade pronta", "Difficulty presets"), |ui| {
            if ui.button_wide(tr("Padrão do mod", "Mod default"), ButtonStyle::Accent) {
                let d = Config::default();
                c.wave_start = d.wave_start;
                c.wave_growth = d.wave_growth;
                c.max_alive = d.max_alive;
                c.spawn_interval = d.spawn_interval;
                c.zombie_damage_mult = d.zombie_damage_mult;
                c.horde_push_force = d.horde_push_force;
                cx.say(tr("Dificuldade: padrão do mod", "Difficulty: mod default"));
            }
            let presets: [(&str, u32, u32, usize, f32, f32, f32); 4] = [
                // name, first wave, growth, max alive, interval, damage, horde force
                (tr("Fácil", "Easy"), 4, 2, 8, 4.0, 0.6, 100000.0),
                (tr("Normal", "Normal"), 6, 3, 10, 3.0, 1.0, 150000.0),
                (tr("Difícil", "Hard"), 10, 5, 20, 2.0, 1.4, 200000.0),
                (tr("Apocalipse", "Apocalypse"), 20, 10, 45, 0.6, 2.0, 300000.0),
            ];
            for (name, first, growth, alive, every, damage, force) in presets {
                if ui.button_wide(name, ButtonStyle::Normal) {
                    c.wave_start = first;
                    c.wave_growth = growth;
                    c.max_alive = alive;
                    c.spawn_interval = every;
                    c.zombie_damage_mult = damage;
                    c.horde_push_force = force;
                    cx.say(&format!("{}: {}", tr("Dificuldade", "Difficulty"), name));
                }
            }
        });
    }

    fn waves(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section(tr("Ondas", "Waves"), |ui| {
            ui.toggle(tr("Modo de ondas", "Wave mode"), &mut c.wave_mode);
            ui.slider_u32(tr("Zumbis na onda 1", "Zombies in wave 1"), &mut c.wave_start, 1, 100, "");
            ui.slider_u32(tr("A mais por onda", "Extra per wave"), &mut c.wave_growth, 0, 50, "");
            ui.slider(tr("Extra por jogador (0.5 = +50%)", "Extra per player (0.5 = +50%)"), &mut c.players_scale, &SliderCfg::new(0.0, 2.0).step(0.1).decimals(1));
            ui.slider_u32(tr("Limite por onda (0 = sem)", "Wave limit (0 = none)"), &mut c.max_wave_size, 0, 500, "");
            ui.slider(tr("Velocidade a mais por onda", "Speed gain per wave"), &mut c.speed_per_wave, &SliderCfg::new(0.0, 0.05).step(0.005).decimals(3));
            ui.slider(tr("Nocauteado conta como morto após", "Knocked out counts as killed after"), &mut c.downed_timeout, &SliderCfg::new(0.0, 120.0).step(5.0).decimals(0).suffix(" s"));
            ui.slider(tr("Pausa entre ondas", "Break between waves"), &mut c.wave_pause, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider(tr("Espera antes da onda 1", "Wait before wave 1"), &mut c.start_delay, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider_u32(tr("Chefe a cada N ondas (0 = nunca)", "Boss every N waves (0 = never)"), &mut c.boss_every_waves, 0, 20, "");
        });
        ui.section(tr("Aparecimento", "Spawning"), |ui| {
            { let mut n = c.max_alive as i32; if ui.slider_i32(tr("Máximo vivos", "Max alive"), &mut n, 1, 80, "") { c.max_alive = n.max(1) as usize; } }
            ui.slider(tr("Intervalo", "Interval"), &mut c.spawn_interval, &SliderCfg::new(0.2, 15.0).step(0.2).decimals(1).suffix(" s"));
            ui.slider(tr("Distância mínima", "Minimum distance"), &mut c.min_radius, &SliderCfg::new(300.0, 8000.0).step(100.0).decimals(0).suffix(""));
            ui.slider(tr("Distância máxima", "Maximum distance"), &mut c.max_radius, &SliderCfg::new(600.0, 12000.0).step(100.0).decimals(0).suffix(""));
            ui.slider(tr("Sumir além de", "Despawn beyond"), &mut c.despawn_distance, &SliderCfg::new(3000.0, 30000.0).step(500.0).decimals(0).suffix(""));
            ui.slider(tr("Tempo de vida", "Lifetime"), &mut c.zombie_lifetime, &SliderCfg::new(0.0, 600.0).step(10.0).decimals(0).suffix(" s"));
            ui.slider(tr("Remover observador após (0 = nunca)", "Remove idle watcher after (0 = never)"), &mut c.observer_timeout, &SliderCfg::new(0.0, 60.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider(tr("Reciclar travado após", "Recycle stuck after"), &mut c.recycle_stuck, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider(tr("Corpos somem após", "Bodies vanish after"), &mut c.corpse_lifetime, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.toggle(tr("Nascer no chão", "Spawn on the ground"), &mut c.ground_spawn);
            ui.slider(tr("Altura do spawn sem chão", "Spawn height without ground"), &mut c.spawn_z_offset, &SliderCfg::new(0.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.toggle(tr("Surgir à frente do veículo", "Spawn ahead of the vehicle"), &mut c.spawn_ahead);
            ui.toggle(tr("Todos surgem à frente", "All spawn ahead"), &mut c.spawn_ahead_all);
            ui.slider(tr("Velocidade mínima p/ isso", "Minimum speed for that"), &mut c.spawn_ahead_min_speed, &SliderCfg::new(0.0, 3000.0).step(50.0).decimals(0).suffix(""));
            ui.slider(tr("Antecipação", "Lead time"), &mut c.spawn_lead_time, &SliderCfg::new(0.0, 10.0).step(0.5).decimals(1).suffix(" s"));
            ui.slider(tr("Ângulo lateral mínimo", "Minimum side angle"), &mut c.spawn_side_min_deg, &SliderCfg::new(5.0, 80.0).step(5.0).decimals(0).suffix("°"));
            ui.slider(tr("Ângulo lateral máximo", "Maximum side angle"), &mut c.spawn_side_max_deg, &SliderCfg::new(5.0, 85.0).step(5.0).decimals(0).suffix("°"));
        });
    }

    fn zombies(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section(tr("Animação e variantes", "Animation and variants"), |ui| {
            ui.toggle(tr("Sair do chão", "Rise from the ground"), &mut c.spawn_animation);
            ui.slider(tr("Duração", "Duration"), &mut c.spawn_anim_time, &SliderCfg::new(0.5, 8.0).step(0.1).decimals(1).suffix(" s"));
            ui.toggle(tr("Variantes", "Variants"), &mut c.variants);
            ui.slider(tr("Chance: comum", "Chance: common"), &mut c.weight_common, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Chance: corredor", "Chance: runner"), &mut c.weight_runner, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Chance: tanque (onda 3+)", "Chance: tank (wave 3+)"), &mut c.weight_tank, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Chance: bruto (onda 2+)", "Chance: brute (wave 2+)"), &mut c.weight_brute, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Chance: saltador (onda 2+)", "Chance: jumper (wave 2+)"), &mut c.weight_jumper, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
        });
        ui.section(tr("Movimento", "Movement"), |ui| {
            ui.slider(tr("Multiplicador de tempo", "Time multiplier"), &mut c.speed_multiplier, &SliderCfg::new(0.2, 3.0).step(0.05).decimals(2).suffix("x"));
            ui.slider(tr("Velocidade andando (0 = do jogo)", "Walk speed (0 = game's)"), &mut c.walk_speed, &SliderCfg::new(0.0, 1500.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Velocidade (modo cinemático)", "Speed (kinematic mode)"), &mut c.zombie_speed, &SliderCfg::new(50.0, 1000.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Variação entre zumbis", "Variation between zombies"), &mut c.speed_variation, &SliderCfg::new(0.0, 0.6).step(0.05).decimals(2).suffix(""));
            ui.slider(tr("Força da perseguição", "Chase strength"), &mut c.chase_scale, &SliderCfg::new(0.1, 2.0).step(0.1).decimals(1).suffix(""));
            ui.slider(tr("Parar a", "Stop at"), &mut c.stop_distance, &SliderCfg::new(30.0, 400.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Velocidade de giro", "Turn speed"), &mut c.turn_speed, &SliderCfg::new(90.0, 1440.0).step(30.0).decimals(0).suffix(""));
            ui.toggle(tr("Pular quando travado", "Jump when stuck"), &mut c.jump_when_stuck);
            ui.slider(tr("Distância mínima p/ pular", "Minimum distance to jump"), &mut c.jump_min_distance, &SliderCfg::new(0.0, 1500.0).step(50.0).decimals(0).suffix(""));
            ui.slider(tr("Força do pulo", "Jump strength"), &mut c.kinematic_jump, &SliderCfg::new(0.0, 1200.0).step(20.0).decimals(0).suffix(""));
            ui.slider(tr("Gravidade", "Gravity"), &mut c.gravity, &SliderCfg::new(0.0, 2000.0).step(20.0).decimals(0).suffix(""));
        });
    }

    fn fight(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section(tr("Ataque", "Attack"), |ui| {
            ui.slider(tr("Dano corpo a corpo", "Melee damage"), &mut c.zombie_damage_mult, &SliderCfg::new(0.0, 5.0).step(0.1).decimals(1).suffix("x"));
            ui.slider(tr("Dano extra por golpe", "Extra damage per hit"), &mut c.own_damage, &SliderCfg::new(0.0, 1.0).step(0.01).decimals(2).suffix(""));
            ui.slider(tr("Alcance", "Range"), &mut c.attack_range, &SliderCfg::new(50.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Intervalo", "Interval"), &mut c.attack_interval, &SliderCfg::new(0.3, 8.0).step(0.1).decimals(1).suffix(" s"));
            ui.slider(tr("Ângulo de ataque", "Attack angle"), &mut c.attack_face_angle, &SliderCfg::new(5.0, 180.0).step(5.0).decimals(0).suffix("°"));
            ui.slider(tr("Diferença de altura", "Height difference"), &mut c.attack_height, &SliderCfg::new(20.0, 400.0).step(10.0).decimals(0).suffix(""));
            ui.toggle(tr("Exigir linha de visão", "Require line of sight"), &mut c.attack_los);
        });
        ui.section(tr("Veículos", "Vehicles"), |ui| {
            ui.toggle(tr("Proteger veículos (não voam)", "Protect vehicles (no flying)"), &mut c.vehicle_guard);
            ui.slider(tr("Dano de atropelamento", "Run-over damage"), &mut c.runover_damage, &SliderCfg::new(0.0, 2.0).step(0.1).decimals(1).suffix("x"));
            ui.toggle(tr("Corrigir lado do corpo", "Fix body facing"), &mut c.face_fix);
            ui.toggle(tr("Cortar caminho", "Cut off the player"), &mut c.intercept);
            ui.toggle(tr("Ragdoll ao ser atropelado", "Ragdoll when run over"), &mut c.ragdoll);
            ui.slider(tr("Velocidade para cair", "Speed to knock down"), &mut c.ragdoll_min_speed, &SliderCfg::new(300.0, 2000.0).step(50.0).decimals(0).suffix(""));
            ui.slider(tr("Chegar até (atacando)", "Close in to (attacking)"), &mut c.attack_close, &SliderCfg::new(60.0, 200.0).step(5.0).decimals(0).suffix(""));
            ui.toggle(tr("Garantir dano do golpe", "Guarantee hit damage"), &mut c.damage_fallback);
            ui.toggle(tr("Atacar veículos", "Attack vehicles"), &mut c.vehicle_attack);
            ui.slider(tr("Dano em veículo", "Vehicle damage"), &mut c.vehicle_damage_mult, &SliderCfg::new(0.0, 10.0).step(0.1).decimals(1).suffix("x"));
            ui.slider(tr("Alcance no veículo", "Reach on vehicle"), &mut c.vehicle_reach, &SliderCfg::new(40.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Quebrar passagem após", "Break through after"), &mut c.vehicle_breach_after, &SliderCfg::new(0.0, 30.0).step(1.0).decimals(0).suffix(" s"));
            ui.toggle(tr("Empurrão por golpe", "Push per hit"), &mut c.vehicle_push);
            ui.slider(tr("Força do golpe", "Hit force"), &mut c.vehicle_push_impulse, &SliderCfg::new(0.0, 500000.0).step(5000.0).decimals(0).suffix(""));
            ui.toggle(tr("Empurrão em horda", "Horde push"), &mut c.horde_push);
            ui.slider(tr("Força por zumbi", "Force per zombie"), &mut c.horde_push_force, &SliderCfg::new(0.0, 1000000.0).step(10000.0).decimals(0).suffix(""));
            ui.slider(tr("Mínimo de zumbis", "Minimum zombies"), &mut c.horde_push_min, &SliderCfg::new(1.0, 10.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Máximo que soma", "Maximum that adds up"), &mut c.horde_push_max, &SliderCfg::new(1.0, 30.0).step(1.0).decimals(0).suffix(""));
            ui.slider(tr("Velocidade máxima empurrando", "Maximum speed while pushing"), &mut c.horde_push_max_speed, &SliderCfg::new(50.0, 2000.0).step(50.0).decimals(0).suffix(""));
            ui.toggle(tr("Atropelar arremessa", "Run-over throws"), &mut c.vehicle_knockback);
            ui.slider(tr("Velocidade p/ arremessar", "Speed to throw"), &mut c.knockback_min_speed, &SliderCfg::new(50.0, 3000.0).step(50.0).decimals(0).suffix(""));
        });
    }

    fn brain(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section(tr("Inteligência", "Intelligence"), |ui| {
            ui.toggle(tr("Desvio inteligente", "Smart steering"), &mut c.smart_steering);
            ui.toggle(tr("Desviar de obstáculos", "Avoid obstacles"), &mut c.obstacle_avoid);
            ui.toggle(tr("Evitar precipícios", "Avoid cliffs"), &mut c.cliff_avoid);
            ui.slider(tr("Separação entre zumbis", "Zombie separation"), &mut c.separation_radius, &SliderCfg::new(0.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider(tr("Cercar o jogador", "Surround the player"), &mut c.flank_amount, &SliderCfg::new(0.0, 1.0).step(0.05).decimals(2).suffix(""));
            ui.slider(tr("Teimosia no alvo", "Target stickiness"), &mut c.target_hysteresis, &SliderCfg::new(1.0, 3.0).step(0.1).decimals(1).suffix("x"));
            ui.toggle(tr("Controlar para onde olham", "Control where they look"), &mut c.face_control);
            ui.slider(tr("Olhar para o alvo até", "Look at target up to"), &mut c.face_range, &SliderCfg::new(0.0, 2000.0).step(50.0).decimals(0).suffix(""));
            ui.slider(tr("Alcance dos raios", "Ray length"), &mut c.trace_length, &SliderCfg::new(120.0, 1200.0).step(30.0).decimals(0).suffix(""));
            ui.slider(tr("Raios por segundo", "Rays per second"), &mut c.trace_hz, &SliderCfg::new(2.0, 30.0).step(1.0).decimals(0).suffix(""));
            { let mut n = c.trace_channel; if ui.slider_i32(tr("Canal dos raios (-1 = auto)", "Ray channel (-1 = auto)"), &mut n, -1, 31, "") { c.trace_channel = n; } }
        });
        ui.section(tr("Compatibilidade (mexa só se algo falhar)", "Compatibility (only if something fails)"), |ui| {
            ui.toggle(tr("Assumir a IA do jogo", "Take over the game AI"), &mut c.ai_takeover);
            ui.toggle(tr("Trocar controlador", "Swap controller"), &mut c.swap_controller);
            ui.toggle(tr("Assumir ao nascer", "Take over on spawn"), &mut c.takeover_immediate);
            ui.toggle(tr("Criar controlador se faltar", "Create missing controller"), &mut c.fix_controller);
            ui.toggle(tr("Reviver movimento", "Revive movement"), &mut c.revive_cmc);
            ui.slider_u32(tr("Modo de perseguição", "Chase mode"), &mut c.chase_mode, 0, 2, "");
        });
        ui.section(tr("Registros", "Logs"), |ui| {
            ui.toggle(tr("Log detalhado", "Detailed log"), &mut c.debug_log);
            ui.toggle(tr("Log de desempenho", "Performance log"), &mut c.perf_log);
            ui.toggle(tr("Log de jogadores", "Player log"), &mut c.player_log);
            ui.toggle(tr("Diagnóstico dos zumbis", "Zombie diagnostics"), &mut c.diag_snapshots);
            ui.toggle(tr("Listar classes", "List classes"), &mut c.dump_classes);
            ui.toggle(tr("Despejo de funções", "Dump functions"), &mut c.debug_dump);
            ui.note(tr("zombie_class e attack_function (texto) só pelo .ini. Algumas opções valem só para zumbis novos.", "zombie_class and attack_function (text) only in the .ini. Some options only affect new zombies."));
        });
    }
}

/// Settings shown on the "Padrão" page: ini key and name.
const NAMED: [(&str, &str, &str); 38] = [
    ("wave_start", "Zumbis na onda 1", "Zombies in wave 1"),
    ("wave_growth", "A mais por onda", "Extra per wave"),
    ("wave_pause", "Pausa entre ondas (s)", "Break between waves (s)"),
    ("max_alive", "Máximo vivos", "Max alive"),
    ("spawn_interval", "Intervalo de nascimento (s)", "Spawn interval (s)"),
    ("min_radius", "Distância mínima", "Minimum distance"),
    ("max_radius", "Distância máxima", "Maximum distance"),
    ("boss_every_waves", "Chefe a cada N ondas", "Boss every N waves"),
    ("variants", "Variantes", "Variants"),
    ("walk_speed", "Velocidade andando", "Walk speed"),
    ("speed_variation", "Variação de velocidade", "Speed variation"),
    ("zombie_damage_mult", "Dano do zumbi (x)", "Zombie damage (x)"),
    ("attack_range", "Alcance do golpe", "Hit range"),
    ("attack_close", "Chegar até", "Close in to"),
    ("attack_interval", "Intervalo do golpe (s)", "Hit interval (s)"),
    ("damage_fallback", "Garantir dano", "Guarantee damage"),
    ("vehicle_attack", "Atacar veículos", "Attack vehicles"),
    ("vehicle_damage_mult", "Dano em veículo (x)", "Vehicle damage (x)"),
    ("vehicle_guard", "Proteger veículos", "Protect vehicles"),
    ("ragdoll", "Ragdoll", "Ragdoll"),
    ("ragdoll_min_speed", "Velocidade para cair", "Speed to knock down"),
    ("runover_damage", "Dano de atropelamento", "Run-over damage"),
    ("vehicle_knockback", "Atropelar arremessa", "Run-over throws"),
    ("horde_push", "Empurrão em horda", "Horde push"),
    ("horde_push_force", "Força por zumbi", "Force per zombie"),
    ("separation_radius", "Separação entre zumbis", "Zombie separation"),
    ("flank_amount", "Cercar o jogador", "Surround the player"),
    ("intercept", "Cortar caminho", "Cut off the player"),
    ("face_fix", "Corrigir lado do corpo", "Fix body facing"),
    ("hud_status", "Cartão de status", "Status card"),
    ("hud_radar", "Minimapa", "Minimap"),
    ("hud_radar_range", "Alcance do minimapa (cm)", "Minimap range (cm)"),
    ("hud_banner", "Aviso de onda", "Wave announcements"),
    ("hud_top", "Cartão: distância do topo", "Card: distance from top"),
    ("players_scale", "Extra por jogador", "Extra per player"),
    ("max_wave_size", "Limite por onda", "Wave limit"),
    ("speed_per_wave", "Velocidade por onda", "Speed per wave"),
    ("downed_timeout", "Nocauteado vira morto", "Knocked out becomes dead"),
];

/// Value of a setting as a person reads it.
fn shown(key: &str, value: &str) -> String {
    const SWITCHES: [&str; 11] = ["variants", "damage_fallback", "vehicle_attack", "vehicle_guard", "ragdoll", "vehicle_knockback", "horde_push", "intercept", "face_fix", "hud_status", "hud_radar"];
    if SWITCHES.contains(&key) || key == "hud_banner" {
        return if value == "1" { tr("ligado", "on") } else { tr("desligado", "off") }.to_string();
    }
    value.to_string()
}

impl Panel {
    fn defaults(&mut self, ui: &mut Ui, cx: &mut HudContext, c: &mut Config) {
        let d = Config::default();
        let changed: Vec<&str> = config::KEYS.iter().copied().filter(|k| *k != "zombie_class" && c.get(k) != d.get(k)).collect();
        ui.section(tr("Diferente do padrão (clique para voltar)", "Changed from default (click to revert)"), |ui| {
            if changed.is_empty() {
                ui.note(tr("Tudo está no padrão do mod.", "Everything is at the mod default."));
            }
            for k in changed.iter() {
                let name = NAMED.iter().find(|(key, ..)| key == k).map_or(*k, |x| tr(x.1, x.2));
                let text = format!("{} > {}", shown(k, &c.get(k)), shown(k, &d.get(k)));
                if ui.button(name, &text) {
                    c.set(k, &d.get(k));
                }
            }
            if !changed.is_empty() {
                let text = if self.confirm_reset { tr("Clique de novo para confirmar", "Click again to confirm") } else { tr("Restaurar tudo para o padrão", "Restore everything to default") };
                if ui.button_wide(text, ButtonStyle::Danger) {
                    if self.confirm_reset {
                        *c = Config { zombie_class: c.zombie_class.clone(), ..Config::default() };
                        cx.say(tr("Padrão do mod restaurado", "Mod defaults restored"));
                    }
                    self.confirm_reset = !self.confirm_reset;
                }
            }
        });
        ui.section(tr("Padrão do mod", "Mod default"), |ui| {
            for (k, pt, en) in NAMED {
                ui.info(tr(pt, en), &shown(k, &d.get(k)));
            }
        });
    }
}

impl HudApp for Panel {
    fn scope(&self) -> Scope {
        Scope::InGame
    }

    // settings can also be changed from the pause and main menus
    fn menu_active(&self, _scene: GameScene) -> bool {
        true
    }

    fn menu(&mut self, ui: &mut Ui, cx: &mut HudContext) {
        let Some(c) = (unsafe { CFG.as_mut() }) else { return };
        ui.title("Zombie AnyMap");
        ui.space(ui.theme.gap);
        version_box(ui);
        // players who joined someone else's game: their own screen and information
        if unsafe { IS_HOST } == Some(false) {
            let remote = unsafe { net::remote() };
            ui.section("Multiplayer", |ui| {
                ui.info(tr("Você", "You"), tr("Convidado", "Guest"));
                match &remote {
                    Some(s) => {
                        ui.info("Host", tr("Conectado", "Connected"));
                        let v = if s.version.is_empty() { tr("antiga (1.1 ou menos)", "old (1.1 or lower)") } else { s.version.as_str() };
                        ui.info(tr("Versão do host", "Host version"), v);
                        ui.info(tr("Onda", "Wave"), &s.wave.to_string());
                        ui.info(tr("Restam", "Remaining"), &s.left.to_string());
                        ui.info(tr("Abates da equipe", "Team kills"), &s.kills.to_string());
                    }
                    None => ui.info("Host", tr("Sem resposta (o host precisa do mod)", "No answer (the host needs the mod)")),
                }
                ui.note(tr("O host configura o jogo. A sua tela é você quem escolhe.", "The host sets up the game. Your screen is your choice."));
            });
            screen(ui, c, false);
            settings_ui::appearance_fonts(ui, cx.cfg, &cx.info.fonts);
            settings_ui::behavior(ui, cx.cfg);
            c.sanitize();
            return;
        }
        let pages = [tr("Jogo", "Game"), tr("Ondas", "Waves"), tr("Zumbis", "Zombies"), tr("Combate", "Combat"), tr("IA", "AI"), "HUD", tr("Padrão", "Defaults")];
        ui.picker(tr("Página", "Page"), &mut self.page, &pages);
        if self.page != 6 {
            self.confirm_reset = false;
        }
        match self.page {
            0 => self.game(ui, cx, c),
            1 => self.waves(ui, c),
            2 => self.zombies(ui, c),
            3 => self.fight(ui, c),
            4 => self.brain(ui, c),
            5 => {
                screen(ui, c, true);
                settings_ui::appearance_fonts(ui, cx.cfg, &cx.info.fonts);
                settings_ui::behavior(ui, cx.cfg);
            }
            _ => self.defaults(ui, cx, c),
        }
        c.sanitize();
    }

    fn overlay(&mut self, ui: &mut Ui, cx: &mut HudContext) {
        let state = unsafe {
            match IS_HOST {
                Some(true) if cfg().enabled => STATE.as_ref().map(|st| hud_state(st, RADAR.clone())),
                Some(false) => net::remote(),
                _ => None,
            }
        };
        let canvas = cx.info.virtual_size();
        self.warn_outdated(ui, cx.info.dt, canvas, state.as_ref());
        let Some(state) = state else { return };
        let c = cfg();
        let view = hud::View {
            status: c.my_status,
            radar: c.my_radar,
            banner: c.my_banner,
            compact: c.status_compact,
            status_corner: Corner::from_index(c.status_corner),
            radar_corner: Corner::from_index(c.radar_corner),
            radar_size: c.radar_size,
            radar_range_m: (c.radar_range_own / 100.0) as u32,
            top: c.hud_top,
        };
        let heading = cx.info.game.map(|g| g.heading_deg);
        hud::draw(&mut self.anim, ui, cx.info.dt, canvas, heading, &state, &view);
    }

    // guests keep their own screen settings too
    fn preset_bar(&self) -> bool {
        true
    }

    // the panel's own file is zombie_anymap.ini itself
    fn write_settings(&self, ini: &mut Ini) {
        if let Some(c) = unsafe { CFG.as_ref() } {
            for k in config::KEYS {
                ini.set(k, &c.get(k));
            }
        }
    }

    fn read_settings(&mut self, ini: &Ini) {
        if let Some(c) = unsafe { CFG.as_mut() } {
            for k in config::KEYS {
                if let Some(v) = ini.get(k) {
                    c.set(k, v);
                }
            }
            c.sanitize();
        }
    }

    fn reset_settings(&mut self) {
        if let Some(c) = unsafe { CFG.as_mut() } {
            *c = Config { zombie_class: c.zombie_class.clone(), ..Config::default() };
        }
        *self = Panel { page: self.page, ..Panel::new() };
    }
}

/// Version and update button, on top of the panel for host and guest.
fn version_box(ui: &mut Ui) {
    use update::Status;
    let status = update::status();
    ui.section(tr("Versão", "Version"), |ui| {
        ui.info(tr("Instalada", "Installed"), VERSION);
        match &status {
            Status::Idle => {}
            Status::Checking => ui.info("GitHub", tr("Verificando...", "Checking...")),
            Status::UpToDate => ui.info("GitHub", tr("Atualizado", "Up to date")),
            Status::Outdated { latest, dll } => {
                ui.note(&format!("{} {}", tr("Arquivo desatualizado! Nova versão:", "Your file is outdated! New version:"), update::show(*latest)));
                if dll.is_some() && ui.button_wide(tr("Atualizar agora", "Update now"), ButtonStyle::Accent) {
                    match update::module_path(version_box as *const () as usize) {
                        Some(path) => update::install(path),
                        None => ilog!("atualizacao: nao achei o caminho da DLL"),
                    }
                }
                if ui.button_wide(tr("Abrir a página de download", "Open the download page"), ButtonStyle::Normal) {
                    update::open_page();
                }
            }
            Status::Downloading => ui.info("GitHub", tr("Baixando...", "Downloading...")),
            Status::Restart(v) => ui.note(&format!("{} {}. {}", tr("Instalada a versão", "Installed version"), update::show(*v), tr("Reinicie o jogo.", "Restart the game."))),
            Status::Failed(e) => ui.note(&format!("{}: {}", tr("Falhou", "Failed"), e)),
        }
        if matches!(status, Status::Idle | Status::UpToDate | Status::Failed(_)) && ui.button(tr("Procurar atualização", "Check for updates"), tr("Verificar", "Check")) {
            update::check();
        }
    });
}

/// The "HUD" page: this player's screen, and (host) what everyone is allowed to see.
fn screen(ui: &mut Ui, c: &mut Config, host: bool) {
    let corners = [tr("Cima, esquerda", "Top left"), tr("Cima, direita", "Top right"), tr("Baixo, esquerda", "Bottom left"), tr("Baixo, direita", "Bottom right")];
    ui.section(tr("Idioma", "Language"), |ui| {
        let codes = ["auto", "en", "pt"];
        let mut i = codes.iter().position(|x| *x == c.hud_language).unwrap_or(0);
        if ui.picker(tr("Idioma do HUD", "HUD language"), &mut i, &[tr("Do jogo", "Game's"), "English", "Português"]) {
            c.hud_language = codes[i].to_string();
        }
    });
    ui.section(tr("Cartão de status (sua tela)", "Status card (your screen)"), |ui| {
        ui.toggle(tr("Mostrar", "Show"), &mut c.my_status);
        ui.toggle(tr("Versão curta", "Compact"), &mut c.status_compact);
        let mut i = c.status_corner as usize;
        if ui.picker(tr("Posição", "Position"), &mut i, &corners) {
            c.status_corner = i as u32;
        }
        ui.slider(tr("Distância do topo", "Distance from top"), &mut c.hud_top, &SliderCfg::new(0.0, 400.0).step(4.0).decimals(0));
    });
    ui.section(tr("Minimapa (sua tela)", "Minimap (your screen)"), |ui| {
        ui.toggle(tr("Mostrar ", "Show "), &mut c.my_radar);
        let mut i = c.radar_corner as usize;
        if ui.picker(tr("Posição ", "Position "), &mut i, &corners) {
            c.radar_corner = i as u32;
        }
        ui.slider(tr("Tamanho", "Size"), &mut c.radar_size, &SliderCfg::new(0.6, 1.6).step(0.1).decimals(1).suffix("x"));
        ui.slider(tr("Alcance em cm (0 = do host)", "Range in cm (0 = host's)"), &mut c.radar_range_own, &SliderCfg::new(0.0, 20000.0).step(500.0).decimals(0));
    });
    ui.section(tr("Avisos (sua tela)", "Announcements (your screen)"), |ui| {
        ui.toggle(tr("Aviso de onda", "Wave announcements"), &mut c.my_banner);
        ui.toggle(tr("Verificar atualizações", "Check for updates on start"), &mut c.update_check);
    });
    if host {
        ui.section(tr("Liberado para todos (host)", "Allowed for everyone (host)"), |ui| {
            ui.toggle(tr("Cartão de status ", "Status card "), &mut c.hud_status);
            ui.toggle(tr("Minimapa", "Minimap"), &mut c.hud_radar);
            ui.toggle(tr("Avisos de onda", "Wave banners"), &mut c.hud_banner);
            ui.slider(tr("Alcance padrão do minimapa (cm)", "Default minimap range (cm)"), &mut c.hud_radar_range, &SliderCfg::new(1000.0, 20000.0).step(500.0).decimals(0));
        });
    }
}
