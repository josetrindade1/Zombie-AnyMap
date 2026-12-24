//! In-game panel and status overlay (BrickHud). The HUD draws on the game thread, outside `update`,
//! so it only queues commands; `run_commands` executes them on the next tick.
use super::*;
use brickhud::prelude::*;

pub(crate) static mut IS_HOST: Option<bool> = None;
pub(crate) static mut PAUSED: bool = false;
pub(crate) static mut FROZEN: bool = false;
static mut CMDS: Vec<Cmd> = Vec::new();
/// zombie offsets from the local player (world x, y in cm) and variant
static mut RADAR: Vec<(f32, f32, usize)> = Vec::new();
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

pub(crate) unsafe fn update_radar(st: &State, me: FVector) {
    RADAR.clear();
    for z in st.zombies.iter() {
        if obj_valid(z.ptr, z.idx) {
            if let Some(p) = get_actor_location(z.ptr as *mut AActor) {
                RADAR.push((p.x - me.x, p.y - me.y, z.variant));
            }
        }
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
    show_status: bool,
    show_radar: bool,
    show_banner: bool,
    radar_range: f32,
    seen_wave: u32,
    banner_t: f32,
}

impl Panel {
    fn new() -> Panel {
        Panel { page: 0, wave_pick: 5, spawn_variant: 0, spawn_count: 1, show_status: true, show_radar: true, show_banner: true, radar_range: 5000.0, seen_wave: 0, banner_t: 0.0 }
    }

    fn game(&mut self, ui: &mut Ui, cx: &mut HudContext, c: &mut Config) {
        let (host, st) = unsafe { (IS_HOST, STATE.as_ref()) };
        ui.section("Mod", |ui| {
            ui.toggle("Zombie AnyMap ligado", &mut c.enabled);
            let who = match host {
                Some(true) => "Você é o host",
                Some(false) => "Só o host controla o mod",
                None => "Entre em um mapa",
            };
            ui.info("Situação", who);
            if let Some(st) = st {
                ui.info("Onda", &st.wave.to_string());
                ui.info("Vivos / na fila", &format!("{} / {}", st.zombies.len(), st.to_spawn));
                ui.info("Mortos", &st.killed_total.to_string());
            }
        });
        ui.enabled(host == Some(true) && c.enabled, |ui| {
            ui.section("Ondas", |ui| {
                let wave = st.map(|s| s.wave).unwrap_or(0);
                if ui.button("Próxima onda", "Pular") {
                    push(Cmd::Goto(wave + 1));
                }
                if ui.button("Onda anterior", "Voltar") {
                    push(Cmd::Goto(wave.saturating_sub(1)));
                }
                ui.slider_u32("Escolher onda", &mut self.wave_pick, 1, 100, "");
                if ui.button("Ir para a onda escolhida", "Ir") {
                    push(Cmd::Goto(self.wave_pick));
                }
                if ui.button("Começar sem esperar", "Agora") {
                    push(Cmd::StartNow);
                }
                if ui.button("Encerrar a onda atual", "Encerrar") {
                    push(Cmd::EndWave);
                }
            });
            ui.section("Controle", |ui| {
                unsafe {
                    ui.toggle("Pausar novos zumbis", &mut PAUSED);
                    ui.toggle("Congelar zumbis", &mut FROZEN);
                }
                if ui.button_wide("Apagar todos os zumbis (e pausar)", ButtonStyle::Danger) {
                    push(Cmd::ClearAll);
                    cx.say("Zumbis apagados; novos pausados");
                }
                if ui.button_wide("Reiniciar do zero", ButtonStyle::Accent) {
                    push(Cmd::Restart);
                    cx.say("Reiniciando");
                }
            });
            ui.section("Invocar agora", |ui| {
                ui.picker("Tipo", &mut self.spawn_variant, &["comum", "corredor", "tanque", "bruto", "saltador"]);
                ui.slider_u32("Quantidade", &mut self.spawn_count, 1, 20, "");
                if ui.button("Invocar perto de mim", "Invocar") {
                    push(Cmd::Spawn(self.spawn_variant, self.spawn_count));
                }
            });
        });
        ui.section("Dificuldade pronta", |ui| {
            let presets: [(&str, u32, u32, usize, f32, f32, f32); 4] = [
                // name, first wave, growth, max alive, interval, damage, horde force
                ("Fácil", 4, 2, 8, 4.0, 0.6, 100000.0),
                ("Normal", 6, 3, 10, 3.0, 1.0, 150000.0),
                ("Difícil", 10, 5, 20, 2.0, 1.4, 200000.0),
                ("Apocalipse", 20, 10, 45, 0.6, 2.0, 300000.0),
            ];
            for (name, first, growth, alive, every, damage, force) in presets {
                if ui.button_wide(name, ButtonStyle::Normal) {
                    c.wave_start = first;
                    c.wave_growth = growth;
                    c.max_alive = alive;
                    c.spawn_interval = every;
                    c.zombie_damage_mult = damage;
                    c.horde_push_force = force;
                    cx.say(&format!("Dificuldade: {}", name));
                }
            }
        });
    }

    fn waves(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section("Ondas", |ui| {
            ui.toggle("Modo de ondas", &mut c.wave_mode);
            ui.slider_u32("Zumbis na onda 1", &mut c.wave_start, 1, 100, "");
            ui.slider_u32("A mais por onda", &mut c.wave_growth, 0, 50, "");
            ui.slider("Pausa entre ondas", &mut c.wave_pause, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider("Espera antes da onda 1", &mut c.start_delay, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider_u32("Chefe a cada N ondas (0 = nunca)", &mut c.boss_every_waves, 0, 20, "");
        });
        ui.section("Aparecimento", |ui| {
            { let mut n = c.max_alive as i32; if ui.slider_i32("Máximo vivos", &mut n, 1, 80, "") { c.max_alive = n.max(1) as usize; } }
            ui.slider("Intervalo", &mut c.spawn_interval, &SliderCfg::new(0.2, 15.0).step(0.2).decimals(1).suffix(" s"));
            ui.slider("Distância mínima", &mut c.min_radius, &SliderCfg::new(300.0, 8000.0).step(100.0).decimals(0).suffix(""));
            ui.slider("Distância máxima", &mut c.max_radius, &SliderCfg::new(600.0, 12000.0).step(100.0).decimals(0).suffix(""));
            ui.slider("Sumir além de", &mut c.despawn_distance, &SliderCfg::new(3000.0, 30000.0).step(500.0).decimals(0).suffix(""));
            ui.slider("Tempo de vida", &mut c.zombie_lifetime, &SliderCfg::new(0.0, 600.0).step(10.0).decimals(0).suffix(" s"));
            ui.slider("Remover observador após (0 = nunca)", &mut c.observer_timeout, &SliderCfg::new(0.0, 60.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider("Reciclar travado após", &mut c.recycle_stuck, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.slider("Corpos somem após", &mut c.corpse_lifetime, &SliderCfg::new(0.0, 120.0).step(1.0).decimals(0).suffix(" s"));
            ui.toggle("Nascer no chão", &mut c.ground_spawn);
            ui.slider("Altura do spawn sem chão", &mut c.spawn_z_offset, &SliderCfg::new(0.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.toggle("Surgir à frente do veículo", &mut c.spawn_ahead);
            ui.toggle("Todos surgem à frente", &mut c.spawn_ahead_all);
            ui.slider("Velocidade mínima p/ isso", &mut c.spawn_ahead_min_speed, &SliderCfg::new(0.0, 3000.0).step(50.0).decimals(0).suffix(""));
            ui.slider("Antecipação", &mut c.spawn_lead_time, &SliderCfg::new(0.0, 10.0).step(0.5).decimals(1).suffix(" s"));
            ui.slider("Ângulo lateral mínimo", &mut c.spawn_side_min_deg, &SliderCfg::new(5.0, 80.0).step(5.0).decimals(0).suffix("°"));
            ui.slider("Ângulo lateral máximo", &mut c.spawn_side_max_deg, &SliderCfg::new(5.0, 85.0).step(5.0).decimals(0).suffix("°"));
        });
    }

    fn zombies(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section("Animação e variantes", |ui| {
            ui.toggle("Sair do chão", &mut c.spawn_animation);
            ui.slider("Duração", &mut c.spawn_anim_time, &SliderCfg::new(0.5, 8.0).step(0.1).decimals(1).suffix(" s"));
            ui.toggle("Variantes", &mut c.variants);
            ui.slider("Chance: comum", &mut c.weight_common, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Chance: corredor", &mut c.weight_runner, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Chance: tanque (onda 3+)", &mut c.weight_tank, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Chance: bruto (onda 2+)", &mut c.weight_brute, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Chance: saltador (onda 2+)", &mut c.weight_jumper, &SliderCfg::new(0.0, 100.0).step(1.0).decimals(0).suffix(""));
        });
        ui.section("Movimento", |ui| {
            ui.slider("Multiplicador de tempo", &mut c.speed_multiplier, &SliderCfg::new(0.2, 3.0).step(0.05).decimals(2).suffix("x"));
            ui.slider("Velocidade andando (0 = do jogo)", &mut c.walk_speed, &SliderCfg::new(0.0, 1500.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Velocidade (modo cinemático)", &mut c.zombie_speed, &SliderCfg::new(50.0, 1000.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Variação entre zumbis", &mut c.speed_variation, &SliderCfg::new(0.0, 0.6).step(0.05).decimals(2).suffix(""));
            ui.slider("Força da perseguição", &mut c.chase_scale, &SliderCfg::new(0.1, 2.0).step(0.1).decimals(1).suffix(""));
            ui.slider("Parar a", &mut c.stop_distance, &SliderCfg::new(30.0, 400.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Velocidade de giro", &mut c.turn_speed, &SliderCfg::new(90.0, 1440.0).step(30.0).decimals(0).suffix(""));
            ui.toggle("Pular quando travado", &mut c.jump_when_stuck);
            ui.slider("Distância mínima p/ pular", &mut c.jump_min_distance, &SliderCfg::new(0.0, 1500.0).step(50.0).decimals(0).suffix(""));
            ui.slider("Força do pulo", &mut c.kinematic_jump, &SliderCfg::new(0.0, 1200.0).step(20.0).decimals(0).suffix(""));
            ui.slider("Gravidade", &mut c.gravity, &SliderCfg::new(0.0, 2000.0).step(20.0).decimals(0).suffix(""));
        });
    }

    fn fight(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section("Ataque", |ui| {
            ui.slider("Dano corpo a corpo", &mut c.zombie_damage_mult, &SliderCfg::new(0.0, 5.0).step(0.1).decimals(1).suffix("x"));
            ui.slider("Dano extra por golpe", &mut c.own_damage, &SliderCfg::new(0.0, 1.0).step(0.01).decimals(2).suffix(""));
            ui.slider("Alcance", &mut c.attack_range, &SliderCfg::new(50.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Intervalo", &mut c.attack_interval, &SliderCfg::new(0.3, 8.0).step(0.1).decimals(1).suffix(" s"));
            ui.slider("Ângulo de ataque", &mut c.attack_face_angle, &SliderCfg::new(5.0, 180.0).step(5.0).decimals(0).suffix("°"));
            ui.slider("Diferença de altura", &mut c.attack_height, &SliderCfg::new(20.0, 400.0).step(10.0).decimals(0).suffix(""));
            ui.toggle("Exigir linha de visão", &mut c.attack_los);
        });
        ui.section("Veículos", |ui| {
            ui.toggle("Atacar veículos", &mut c.vehicle_attack);
            ui.slider("Dano em veículo", &mut c.vehicle_damage_mult, &SliderCfg::new(0.0, 10.0).step(0.1).decimals(1).suffix("x"));
            ui.slider("Alcance no veículo", &mut c.vehicle_reach, &SliderCfg::new(40.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Quebrar passagem após", &mut c.vehicle_breach_after, &SliderCfg::new(0.0, 30.0).step(1.0).decimals(0).suffix(" s"));
            ui.toggle("Empurrão por golpe", &mut c.vehicle_push);
            ui.slider("Força do golpe", &mut c.vehicle_push_impulse, &SliderCfg::new(0.0, 500000.0).step(5000.0).decimals(0).suffix(""));
            ui.toggle("Empurrão em horda", &mut c.horde_push);
            ui.slider("Força por zumbi", &mut c.horde_push_force, &SliderCfg::new(0.0, 1000000.0).step(10000.0).decimals(0).suffix(""));
            ui.slider("Mínimo de zumbis", &mut c.horde_push_min, &SliderCfg::new(1.0, 10.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Máximo que soma", &mut c.horde_push_max, &SliderCfg::new(1.0, 30.0).step(1.0).decimals(0).suffix(""));
            ui.slider("Velocidade máxima empurrando", &mut c.horde_push_max_speed, &SliderCfg::new(50.0, 2000.0).step(50.0).decimals(0).suffix(""));
            ui.toggle("Atropelar arremessa", &mut c.vehicle_knockback);
            ui.slider("Velocidade p/ arremessar", &mut c.knockback_min_speed, &SliderCfg::new(50.0, 3000.0).step(50.0).decimals(0).suffix(""));
        });
    }

    fn brain(&mut self, ui: &mut Ui, c: &mut Config) {
        ui.section("Inteligência", |ui| {
            ui.toggle("Desvio inteligente", &mut c.smart_steering);
            ui.toggle("Desviar de obstáculos", &mut c.obstacle_avoid);
            ui.toggle("Evitar precipícios", &mut c.cliff_avoid);
            ui.slider("Separação entre zumbis", &mut c.separation_radius, &SliderCfg::new(0.0, 500.0).step(10.0).decimals(0).suffix(""));
            ui.slider("Cercar o jogador", &mut c.flank_amount, &SliderCfg::new(0.0, 1.0).step(0.05).decimals(2).suffix(""));
            ui.slider("Teimosia no alvo", &mut c.target_hysteresis, &SliderCfg::new(1.0, 3.0).step(0.1).decimals(1).suffix("x"));
            ui.toggle("Controlar para onde olham", &mut c.face_control);
            ui.slider("Olhar para o alvo até", &mut c.face_range, &SliderCfg::new(0.0, 2000.0).step(50.0).decimals(0).suffix(""));
            ui.slider("Alcance dos raios", &mut c.trace_length, &SliderCfg::new(120.0, 1200.0).step(30.0).decimals(0).suffix(""));
            ui.slider("Raios por segundo", &mut c.trace_hz, &SliderCfg::new(2.0, 30.0).step(1.0).decimals(0).suffix(""));
            { let mut n = c.trace_channel; if ui.slider_i32("Canal dos raios (-1 = auto)", &mut n, -1, 31, "") { c.trace_channel = n; } }
        });
        ui.section("Compatibilidade (mexa só se algo falhar)", |ui| {
            ui.toggle("Assumir a IA do jogo", &mut c.ai_takeover);
            ui.toggle("Trocar controlador", &mut c.swap_controller);
            ui.toggle("Assumir ao nascer", &mut c.takeover_immediate);
            ui.toggle("Criar controlador se faltar", &mut c.fix_controller);
            ui.toggle("Reviver movimento", &mut c.revive_cmc);
            ui.slider_u32("Modo de perseguição", &mut c.chase_mode, 0, 2, "");
        });
        ui.section("Registros", |ui| {
            ui.toggle("Log detalhado", &mut c.debug_log);
            ui.toggle("Log de desempenho", &mut c.perf_log);
            ui.toggle("Log de jogadores", &mut c.player_log);
            ui.toggle("Diagnóstico dos zumbis", &mut c.diag_snapshots);
            ui.toggle("Listar classes", &mut c.dump_classes);
            ui.toggle("Despejo de funções", &mut c.debug_dump);
            ui.note("zombie_class e attack_function (texto) só pelo .ini. Algumas opções valem só para zumbis novos.");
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
        ui.picker("Página", &mut self.page, &["Jogo", "Ondas", "Zumbis", "Combate", "IA", "Tela"]);
        match self.page {
            0 => self.game(ui, cx, c),
            1 => self.waves(ui, c),
            2 => self.zombies(ui, c),
            3 => self.fight(ui, c),
            4 => self.brain(ui, c),
            _ => {
                ui.section("Na tela", |ui| {
                    ui.toggle("Cartão de status", &mut self.show_status);
                    ui.toggle("Radar de zumbis", &mut self.show_radar);
                    ui.slider("Alcance do radar", &mut self.radar_range, &SliderCfg::new(1000.0, 20000.0).step(500.0));
                    ui.toggle("Aviso de onda nova", &mut self.show_banner);
                });
                settings_ui::appearance_fonts(ui, cx.cfg, &cx.info.fonts);
                settings_ui::behavior(ui, cx.cfg);
            }
        }
        c.sanitize();
    }

    fn overlay(&mut self, ui: &mut Ui, cx: &mut HudContext) {
        let (host, st) = unsafe { (IS_HOST, STATE.as_ref()) };
        let Some(st) = st else { return };
        if host != Some(true) || !cfg().enabled {
            return;
        }
        let (vw, vh) = cx.info.virtual_size();
        let white = ui.theme.text;
        if st.wave != self.seen_wave {
            self.seen_wave = st.wave;
            self.banner_t = if st.wave > 0 { 4.0 } else { 0.0 };
        }
        self.banner_t = (self.banner_t - cx.info.dt).max(0.0);
        if self.show_banner && self.banner_t > 0.0 {
            let title = format!("ONDA {}", st.wave);
            ui.tag(Vec2::new(vw * 0.5 - 45.0, vh * 0.18), &title);
        }
        if self.show_status {
            let status = if unsafe { PAUSED } {
                "pausado".to_string()
            } else {
                match st.phase {
                    Phase::Delay => format!("começa em {:.0} s", (cfg().start_delay - st.clock).max(0.0)),
                    Phase::Pause => format!("próxima em {:.0} s", st.phase_timer.max(0.0)),
                    Phase::Active => "em andamento".to_string(),
                }
            };
            ui.card_icon(Icon::Shield);
            ui.card("Zumbis", 270.0, Corner::TopRight, 24.0, Vec2::new(vw, vh), |ui| {
                ui.stat("Onda", &st.wave.to_string(), white);
                ui.stat("Vivos", &st.zombies.len().to_string(), white);
                ui.stat("Faltam", &(st.zombies.len() + st.to_spawn as usize).to_string(), white);
                ui.stat("Mortos", &st.killed_total.to_string(), white);
                ui.stat("Estado", &status, white);
            });
        }
        if self.show_radar {
            if let Some(g) = cx.info.game {
                // up on the radar = where the camera looks
                let (sin, cos) = g.heading_deg.to_radians().sin_cos();
                let range = self.radar_range.max(500.0);
                ui.card("Radar", 220.0, Corner::BottomLeft, 24.0, Vec2::new(vw, vh), |ui| {
                    ui.custom(196.0, |p, r| {
                        let (cx0, cy0, half) = (r.x + r.w * 0.5, r.y + r.h * 0.5, 90.0);
                        p.round(Rect::new(cx0 - half, cy0 - half, half * 2.0, half * 2.0), half, Color::hex(0x1C1E22));
                        p.round(Rect::new(cx0 - 4.0, cy0 - 4.0, 8.0, 8.0), 4.0, Color::hex(0xEDEDED));
                        for (x, y, v) in unsafe { RADAR.iter() } {
                            let forward = x * cos + y * sin;
                            let right = y * cos - x * sin;
                            let d = (forward * forward + right * right).sqrt();
                            let k = (half - 6.0) / range * if d > range { range / d } else { 1.0 };
                            let color = match *v {
                                1 => 0xE8362B,
                                2 => 0x3D6BFF,
                                3 => 0xF08A24,
                                4 => 0xB04BE8,
                                _ => 0x6CCB7E,
                            };
                            let s = if *v == 2 { 11.0 } else { 7.0 };
                            p.round(Rect::new(cx0 + right * k - s * 0.5, cy0 - forward * k - s * 0.5, s, s), s * 0.5, Color::hex(color));
                        }
                    });
                });
            }
        }
    }

    // the panel's own file is zombie_anymap.ini itself
    fn write_settings(&self, ini: &mut Ini) {
        if let Some(c) = unsafe { CFG.as_ref() } {
            for k in config::KEYS {
                ini.set(k, &c.get(k));
            }
        }
        ini.set("hud_status", if self.show_status { "1" } else { "0" });
        ini.set("hud_radar", if self.show_radar { "1" } else { "0" });
        ini.set("hud_banner", if self.show_banner { "1" } else { "0" });
        ini.set_f32("hud_radar_range", self.radar_range);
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
        self.show_status = ini.get_bool("hud_status", self.show_status);
        self.show_radar = ini.get_bool("hud_radar", self.show_radar);
        self.show_banner = ini.get_bool("hud_banner", self.show_banner);
        self.radar_range = ini.get_f32("hud_radar_range", self.radar_range);
    }

    fn reset_settings(&mut self) {
        if let Some(c) = unsafe { CFG.as_mut() } {
            *c = Config { zombie_class: c.zombie_class.clone(), ..Config::default() };
        }
        *self = Panel::new();
    }
}
