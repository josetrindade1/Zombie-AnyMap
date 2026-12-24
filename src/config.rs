//! Configuration read from `zombie_anymap.ini` (game root folder; created with the defaults on first run).
use std::fs;

pub const CONFIG_PATH: &str = "zombie_anymap.ini";
const LEGACY_PATH: &str = "brickworks/zombie_anymap.ini";

#[derive(Clone, Debug)]
pub struct Config {
    pub enabled: bool,
    pub debug_log: bool,
    pub dump_classes: bool,
    pub debug_dump: bool,
    pub zombie_class: String,
    pub start_delay: f32,
    pub max_alive: usize,
    pub spawn_interval: f32,
    pub min_radius: f32,
    pub max_radius: f32,
    pub spawn_z_offset: f32,
    pub despawn_distance: f32,
    pub zombie_lifetime: f32,
    pub wave_mode: bool,
    pub wave_start: u32,
    pub wave_growth: u32,
    pub wave_pause: f32,
    pub speed_multiplier: f32,
    pub chase_mode: u32,
    pub stop_distance: f32,
    pub chase_scale: f32,
    pub fix_controller: bool,
    pub jump_when_stuck: bool,
    pub require_authority: bool,
    pub zombie_speed: f32,
    pub kinematic_jump: f32,
    pub gravity: f32,
    pub boss_every_waves: u32,
    pub ai_takeover: bool,
    pub swap_controller: bool,
    pub takeover_immediate: bool,
    pub attack_function: String,
    pub attack_range: f32,
    pub attack_interval: f32,
    pub attack_face_angle: f32,
    pub attack_height: f32,
    pub attack_los: bool,
    pub own_damage: f32,
    pub zombie_damage_mult: f32,
    pub jump_min_distance: f32,
    pub turn_speed: f32,
    pub face_range: f32,
    pub corpse_lifetime: f32,
    pub smart_steering: bool,
    pub separation_radius: f32,
    pub flank_amount: f32,
    pub target_hysteresis: f32,
    pub obstacle_avoid: bool,
    pub cliff_avoid: bool,
    pub trace_length: f32,
    pub trace_hz: f32,
    pub trace_channel: i32,
    pub ground_spawn: bool,
    pub walk_speed: f32,
    pub speed_variation: f32,
    pub revive_cmc: bool,
    pub diag_snapshots: bool,
    pub player_log: bool,
    pub perf_log: bool,
    // --- v0.8 ---
    pub face_control: bool,
    pub vehicle_attack: bool,
    pub vehicle_breach_after: f32,
    pub vehicle_damage_mult: f32,
    pub vehicle_push: bool,
    pub vehicle_push_impulse: f32,
    pub vehicle_reach: f32,
    pub spawn_ahead: bool,
    pub spawn_ahead_all: bool,
    pub spawn_ahead_min_speed: f32,
    pub spawn_lead_time: f32,
    pub spawn_side_min_deg: f32,
    pub spawn_side_max_deg: f32,
    pub recycle_stuck: f32,
    // --- v0.9 ---
    pub spawn_animation: bool,
    pub spawn_anim_time: f32,
    pub variants: bool,
    pub weight_common: f32,
    pub weight_runner: f32,
    pub weight_tank: f32,
    pub weight_brute: f32,
    pub weight_jumper: f32,
    pub horde_push: bool,
    pub horde_push_force: f32,
    pub horde_push_min: f32,
    pub horde_push_max: f32,
    pub horde_push_max_speed: f32,
    pub vehicle_knockback: bool,
    pub knockback_min_speed: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true,
            debug_log: true,
            dump_classes: false,
            debug_dump: false,
            zombie_class: String::new(),
            start_delay: 15.0,
            max_alive: 10,
            spawn_interval: 3.0,
            min_radius: 1500.0,
            max_radius: 3500.0,
            spawn_z_offset: 150.0,
            despawn_distance: 9000.0,
            zombie_lifetime: 120.0,
            wave_mode: true,
            wave_start: 6,
            wave_growth: 3,
            wave_pause: 10.0,
            speed_multiplier: 1.0,
            chase_mode: 1,
            stop_distance: 110.0,
            chase_scale: 1.0,
            fix_controller: true,
            jump_when_stuck: true,
            require_authority: true,
            zombie_speed: 260.0,
            kinematic_jump: 420.0,
            gravity: 980.0,
            boss_every_waves: 0,
            ai_takeover: true,
            swap_controller: true,
            takeover_immediate: true,
            attack_function: String::from("auto"),
            attack_range: 160.0,
            attack_interval: 1.6,
            attack_face_angle: 35.0,
            attack_height: 120.0,
            attack_los: true,
            own_damage: 0.0,
            zombie_damage_mult: 1.0,
            jump_min_distance: 350.0,
            turn_speed: 540.0,
            face_range: 450.0,
            corpse_lifetime: 20.0,
            smart_steering: true,
            separation_radius: 140.0,
            flank_amount: 0.0,
            target_hysteresis: 1.3,
            obstacle_avoid: true,
            cliff_avoid: true,
            trace_length: 330.0,
            trace_hz: 10.0,
            trace_channel: -1,
            ground_spawn: true,
            walk_speed: 0.0,
            speed_variation: 0.10,
            revive_cmc: true,
            diag_snapshots: true,
            player_log: true,
            perf_log: true,
            face_control: true,
            vehicle_attack: true,
            vehicle_breach_after: 4.0,
            vehicle_damage_mult: 1.0,
            vehicle_push: true,
            vehicle_push_impulse: 30000.0,
            vehicle_reach: 140.0,
            spawn_ahead: true,
            spawn_ahead_all: false,
            spawn_ahead_min_speed: 400.0,
            spawn_lead_time: 3.0,
            spawn_side_min_deg: 35.0,
            spawn_side_max_deg: 75.0,
            recycle_stuck: 15.0,
            spawn_animation: true,
            spawn_anim_time: 2.2,
            variants: true,
            weight_common: 55.0,
            weight_runner: 18.0,
            weight_tank: 7.0,
            weight_brute: 10.0,
            weight_jumper: 10.0,
            horde_push: true,
            horde_push_force: 150000.0,
            horde_push_min: 2.0,
            horde_push_max: 8.0,
            horde_push_max_speed: 350.0,
            vehicle_knockback: true,
            knockback_min_speed: 300.0,
        }
    }
}

/// Default configuration file, embedded at build time from `config/zombie_anymap.ini`.
const DEFAULT_FILE: &str = include_str!("../config/zombie_anymap.ini");

fn parse_bool(v: &str) -> bool {
    matches!(v.trim(), "1" | "true" | "True" | "TRUE" | "yes" | "on")
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config::default();
        if !std::path::Path::new(CONFIG_PATH).exists() && std::path::Path::new(LEGACY_PATH).exists() {
            if fs::rename(LEGACY_PATH, CONFIG_PATH).is_err() && fs::copy(LEGACY_PATH, CONFIG_PATH).is_ok() {
                let _ = fs::remove_file(LEGACY_PATH);
            }
        }
        match fs::read_to_string(CONFIG_PATH) {
            Ok(text) => {
                macro_rules! num {
                    ($f:expr, $v:expr) => {
                        $f = $v.parse().unwrap_or($f)
                    };
                }
                for raw in text.lines() {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                        continue;
                    }
                    let Some((k, v)) = line.split_once('=') else { continue };
                    let (k, v) = (k.trim(), v.trim());
                    match k {
                        "enabled" => c.enabled = parse_bool(v),
                        "debug_log" => c.debug_log = parse_bool(v),
                        "dump_classes" => c.dump_classes = parse_bool(v),
                        "debug_dump" => c.debug_dump = parse_bool(v),
                        "zombie_class" => c.zombie_class = v.to_string(),
                        "start_delay" => num!(c.start_delay, v),
                        "max_alive" => num!(c.max_alive, v),
                        "spawn_interval" => num!(c.spawn_interval, v),
                        "min_radius" => num!(c.min_radius, v),
                        "max_radius" => num!(c.max_radius, v),
                        "spawn_z_offset" => num!(c.spawn_z_offset, v),
                        "despawn_distance" => num!(c.despawn_distance, v),
                        "zombie_lifetime" => num!(c.zombie_lifetime, v),
                        "wave_mode" => c.wave_mode = parse_bool(v),
                        "wave_start" => num!(c.wave_start, v),
                        "wave_growth" => num!(c.wave_growth, v),
                        "wave_pause" => num!(c.wave_pause, v),
                        "speed_multiplier" => num!(c.speed_multiplier, v),
                        "chase_mode" => num!(c.chase_mode, v),
                        "stop_distance" => num!(c.stop_distance, v),
                        "chase_scale" => num!(c.chase_scale, v),
                        "fix_controller" => c.fix_controller = parse_bool(v),
                        "jump_when_stuck" => c.jump_when_stuck = parse_bool(v),
                        "require_authority" => c.require_authority = parse_bool(v),
                        "zombie_speed" => num!(c.zombie_speed, v),
                        "kinematic_jump" => num!(c.kinematic_jump, v),
                        "gravity" => num!(c.gravity, v),
                        "boss_every_waves" => num!(c.boss_every_waves, v),
                        "ai_takeover" => c.ai_takeover = parse_bool(v),
                        "swap_controller" => c.swap_controller = parse_bool(v),
                        "takeover_immediate" => c.takeover_immediate = parse_bool(v),
                        "attack_function" => c.attack_function = v.to_string(),
                        "attack_range" => num!(c.attack_range, v),
                        "attack_interval" => num!(c.attack_interval, v),
                        "attack_face_angle" => num!(c.attack_face_angle, v),
                        "attack_height" => num!(c.attack_height, v),
                        "attack_los" => c.attack_los = parse_bool(v),
                        "own_damage" => num!(c.own_damage, v),
                        "zombie_damage_mult" => num!(c.zombie_damage_mult, v),
                        "jump_min_distance" => num!(c.jump_min_distance, v),
                        "turn_speed" => num!(c.turn_speed, v),
                        "face_range" => num!(c.face_range, v),
                        "corpse_lifetime" => num!(c.corpse_lifetime, v),
                        "smart_steering" => c.smart_steering = parse_bool(v),
                        "separation_radius" => num!(c.separation_radius, v),
                        "flank_amount" => num!(c.flank_amount, v),
                        "target_hysteresis" => num!(c.target_hysteresis, v),
                        "obstacle_avoid" => c.obstacle_avoid = parse_bool(v),
                        "cliff_avoid" => c.cliff_avoid = parse_bool(v),
                        "trace_length" => num!(c.trace_length, v),
                        "trace_hz" => num!(c.trace_hz, v),
                        "trace_channel" => num!(c.trace_channel, v),
                        "ground_spawn" => c.ground_spawn = parse_bool(v),
                        "walk_speed" => num!(c.walk_speed, v),
                        "speed_variation" => num!(c.speed_variation, v),
                        "revive_cmc" => c.revive_cmc = parse_bool(v),
                        "diag_snapshots" => c.diag_snapshots = parse_bool(v),
                        "player_log" => c.player_log = parse_bool(v),
                        "perf_log" => c.perf_log = parse_bool(v),
                        "face_control" => c.face_control = parse_bool(v),
                        "vehicle_attack" => c.vehicle_attack = parse_bool(v),
                        "vehicle_breach_after" => num!(c.vehicle_breach_after, v),
                        "vehicle_damage_mult" => num!(c.vehicle_damage_mult, v),
                        "vehicle_push" => c.vehicle_push = parse_bool(v),
                        "vehicle_push_impulse" => num!(c.vehicle_push_impulse, v),
                        "vehicle_reach" => num!(c.vehicle_reach, v),
                        "spawn_ahead" => c.spawn_ahead = parse_bool(v),
                        "spawn_ahead_all" => c.spawn_ahead_all = parse_bool(v),
                        "spawn_ahead_min_speed" => num!(c.spawn_ahead_min_speed, v),
                        "spawn_lead_time" => num!(c.spawn_lead_time, v),
                        "spawn_side_min_deg" => num!(c.spawn_side_min_deg, v),
                        "spawn_side_max_deg" => num!(c.spawn_side_max_deg, v),
                        "recycle_stuck" => num!(c.recycle_stuck, v),
                        "spawn_animation" => c.spawn_animation = parse_bool(v),
                        "spawn_anim_time" => num!(c.spawn_anim_time, v),
                        "variants" => c.variants = parse_bool(v),
                        "weight_common" => num!(c.weight_common, v),
                        "weight_runner" => num!(c.weight_runner, v),
                        "weight_tank" => num!(c.weight_tank, v),
                        "weight_brute" => num!(c.weight_brute, v),
                        "weight_jumper" => num!(c.weight_jumper, v),
                        "horde_push" => c.horde_push = parse_bool(v),
                        "horde_push_force" => num!(c.horde_push_force, v),
                        "horde_push_min" => num!(c.horde_push_min, v),
                        "horde_push_max" => num!(c.horde_push_max, v),
                        "horde_push_max_speed" => num!(c.horde_push_max_speed, v),
                        "vehicle_knockback" => c.vehicle_knockback = parse_bool(v),
                        "knockback_min_speed" => num!(c.knockback_min_speed, v),
                        _ => {}
                    }
                }
            }
            Err(_) => {
                let _ = fs::write(CONFIG_PATH, DEFAULT_FILE);
            }
        }
        // sanity
        if c.max_radius < c.min_radius {
            c.max_radius = c.min_radius + 500.0;
        }
        if c.max_alive == 0 {
            c.max_alive = 1;
        }
        c.spawn_interval = c.spawn_interval.max(0.2);
        c.spawn_anim_time = c.spawn_anim_time.clamp(0.5, 8.0);
        c.horde_push_force = c.horde_push_force.max(0.0);
        c.horde_push_max = c.horde_push_max.max(1.0);
        if c.speed_multiplier <= 0.0 {
            c.speed_multiplier = 1.0;
        }
        c.trace_hz = c.trace_hz.clamp(2.0, 30.0);
        c.trace_length = c.trace_length.clamp(120.0, 1200.0);
        c.speed_variation = c.speed_variation.clamp(0.0, 0.6);
        c.target_hysteresis = c.target_hysteresis.max(1.0);
        c.spawn_side_min_deg = c.spawn_side_min_deg.clamp(5.0, 80.0);
        c.spawn_side_max_deg = c.spawn_side_max_deg.clamp(c.spawn_side_min_deg, 85.0);
        c.spawn_lead_time = c.spawn_lead_time.clamp(0.0, 10.0);
        c
    }
}
