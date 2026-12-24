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
    pub observer_timeout: f32,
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
            observer_timeout: 10.0,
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
                for raw in text.lines() {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                        continue;
                    }
                    let Some((k, v)) = line.split_once('=') else { continue };
                    c.set(k.trim(), v.trim());
                }
            }
            Err(_) => {
                let _ = fs::write(CONFIG_PATH, DEFAULT_FILE);
            }
        }
        // sanity
        c.sanitize();
        c
    }

    pub fn set(&mut self, k: &str, v: &str) {
        macro_rules! num {
            ($f:expr, $v:expr) => {
                $f = $v.parse().unwrap_or($f)
            };
        }
        match k {
            "enabled" => self.enabled = parse_bool(v),
            "debug_log" => self.debug_log = parse_bool(v),
            "dump_classes" => self.dump_classes = parse_bool(v),
            "debug_dump" => self.debug_dump = parse_bool(v),
            "zombie_class" => self.zombie_class = v.to_string(),
            "start_delay" => num!(self.start_delay, v),
            "max_alive" => num!(self.max_alive, v),
            "spawn_interval" => num!(self.spawn_interval, v),
            "min_radius" => num!(self.min_radius, v),
            "max_radius" => num!(self.max_radius, v),
            "spawn_z_offset" => num!(self.spawn_z_offset, v),
            "despawn_distance" => num!(self.despawn_distance, v),
            "zombie_lifetime" => num!(self.zombie_lifetime, v),
            "wave_mode" => self.wave_mode = parse_bool(v),
            "wave_start" => num!(self.wave_start, v),
            "wave_growth" => num!(self.wave_growth, v),
            "wave_pause" => num!(self.wave_pause, v),
            "speed_multiplier" => num!(self.speed_multiplier, v),
            "chase_mode" => num!(self.chase_mode, v),
            "stop_distance" => num!(self.stop_distance, v),
            "chase_scale" => num!(self.chase_scale, v),
            "fix_controller" => self.fix_controller = parse_bool(v),
            "jump_when_stuck" => self.jump_when_stuck = parse_bool(v),
            "require_authority" => self.require_authority = parse_bool(v),
            "zombie_speed" => num!(self.zombie_speed, v),
            "kinematic_jump" => num!(self.kinematic_jump, v),
            "gravity" => num!(self.gravity, v),
            "boss_every_waves" => num!(self.boss_every_waves, v),
            "ai_takeover" => self.ai_takeover = parse_bool(v),
            "swap_controller" => self.swap_controller = parse_bool(v),
            "takeover_immediate" => self.takeover_immediate = parse_bool(v),
            "attack_function" => self.attack_function = v.to_string(),
            "attack_range" => num!(self.attack_range, v),
            "attack_interval" => num!(self.attack_interval, v),
            "attack_face_angle" => num!(self.attack_face_angle, v),
            "attack_height" => num!(self.attack_height, v),
            "attack_los" => self.attack_los = parse_bool(v),
            "own_damage" => num!(self.own_damage, v),
            "zombie_damage_mult" => num!(self.zombie_damage_mult, v),
            "jump_min_distance" => num!(self.jump_min_distance, v),
            "turn_speed" => num!(self.turn_speed, v),
            "face_range" => num!(self.face_range, v),
            "corpse_lifetime" => num!(self.corpse_lifetime, v),
            "smart_steering" => self.smart_steering = parse_bool(v),
            "separation_radius" => num!(self.separation_radius, v),
            "flank_amount" => num!(self.flank_amount, v),
            "target_hysteresis" => num!(self.target_hysteresis, v),
            "obstacle_avoid" => self.obstacle_avoid = parse_bool(v),
            "cliff_avoid" => self.cliff_avoid = parse_bool(v),
            "trace_length" => num!(self.trace_length, v),
            "trace_hz" => num!(self.trace_hz, v),
            "trace_channel" => num!(self.trace_channel, v),
            "ground_spawn" => self.ground_spawn = parse_bool(v),
            "walk_speed" => num!(self.walk_speed, v),
            "speed_variation" => num!(self.speed_variation, v),
            "revive_cmc" => self.revive_cmc = parse_bool(v),
            "diag_snapshots" => self.diag_snapshots = parse_bool(v),
            "player_log" => self.player_log = parse_bool(v),
            "perf_log" => self.perf_log = parse_bool(v),
            "face_control" => self.face_control = parse_bool(v),
            "vehicle_attack" => self.vehicle_attack = parse_bool(v),
            "vehicle_breach_after" => num!(self.vehicle_breach_after, v),
            "vehicle_damage_mult" => num!(self.vehicle_damage_mult, v),
            "vehicle_push" => self.vehicle_push = parse_bool(v),
            "vehicle_push_impulse" => num!(self.vehicle_push_impulse, v),
            "vehicle_reach" => num!(self.vehicle_reach, v),
            "spawn_ahead" => self.spawn_ahead = parse_bool(v),
            "spawn_ahead_all" => self.spawn_ahead_all = parse_bool(v),
            "spawn_ahead_min_speed" => num!(self.spawn_ahead_min_speed, v),
            "spawn_lead_time" => num!(self.spawn_lead_time, v),
            "spawn_side_min_deg" => num!(self.spawn_side_min_deg, v),
            "spawn_side_max_deg" => num!(self.spawn_side_max_deg, v),
            "recycle_stuck" => num!(self.recycle_stuck, v),
            "spawn_animation" => self.spawn_animation = parse_bool(v),
            "spawn_anim_time" => num!(self.spawn_anim_time, v),
            "variants" => self.variants = parse_bool(v),
            "weight_common" => num!(self.weight_common, v),
            "weight_runner" => num!(self.weight_runner, v),
            "weight_tank" => num!(self.weight_tank, v),
            "weight_brute" => num!(self.weight_brute, v),
            "weight_jumper" => num!(self.weight_jumper, v),
            "horde_push" => self.horde_push = parse_bool(v),
            "horde_push_force" => num!(self.horde_push_force, v),
            "horde_push_min" => num!(self.horde_push_min, v),
            "horde_push_max" => num!(self.horde_push_max, v),
            "horde_push_max_speed" => num!(self.horde_push_max_speed, v),
            "vehicle_knockback" => self.vehicle_knockback = parse_bool(v),
            "knockback_min_speed" => num!(self.knockback_min_speed, v),
            "observer_timeout" => num!(self.observer_timeout, v),
            _ => {}
        }
    }

    pub fn get(&self, k: &str) -> String {
        match k {
            "enabled" => if self.enabled { "1".to_string() } else { "0".to_string() },
            "debug_log" => if self.debug_log { "1".to_string() } else { "0".to_string() },
            "dump_classes" => if self.dump_classes { "1".to_string() } else { "0".to_string() },
            "debug_dump" => if self.debug_dump { "1".to_string() } else { "0".to_string() },
            "zombie_class" => self.zombie_class.to_string(),
            "start_delay" => self.start_delay.to_string(),
            "max_alive" => self.max_alive.to_string(),
            "spawn_interval" => self.spawn_interval.to_string(),
            "min_radius" => self.min_radius.to_string(),
            "max_radius" => self.max_radius.to_string(),
            "spawn_z_offset" => self.spawn_z_offset.to_string(),
            "despawn_distance" => self.despawn_distance.to_string(),
            "zombie_lifetime" => self.zombie_lifetime.to_string(),
            "wave_mode" => if self.wave_mode { "1".to_string() } else { "0".to_string() },
            "wave_start" => self.wave_start.to_string(),
            "wave_growth" => self.wave_growth.to_string(),
            "wave_pause" => self.wave_pause.to_string(),
            "speed_multiplier" => self.speed_multiplier.to_string(),
            "chase_mode" => self.chase_mode.to_string(),
            "stop_distance" => self.stop_distance.to_string(),
            "chase_scale" => self.chase_scale.to_string(),
            "fix_controller" => if self.fix_controller { "1".to_string() } else { "0".to_string() },
            "jump_when_stuck" => if self.jump_when_stuck { "1".to_string() } else { "0".to_string() },
            "require_authority" => if self.require_authority { "1".to_string() } else { "0".to_string() },
            "zombie_speed" => self.zombie_speed.to_string(),
            "kinematic_jump" => self.kinematic_jump.to_string(),
            "gravity" => self.gravity.to_string(),
            "boss_every_waves" => self.boss_every_waves.to_string(),
            "ai_takeover" => if self.ai_takeover { "1".to_string() } else { "0".to_string() },
            "swap_controller" => if self.swap_controller { "1".to_string() } else { "0".to_string() },
            "takeover_immediate" => if self.takeover_immediate { "1".to_string() } else { "0".to_string() },
            "attack_function" => self.attack_function.to_string(),
            "attack_range" => self.attack_range.to_string(),
            "attack_interval" => self.attack_interval.to_string(),
            "attack_face_angle" => self.attack_face_angle.to_string(),
            "attack_height" => self.attack_height.to_string(),
            "attack_los" => if self.attack_los { "1".to_string() } else { "0".to_string() },
            "own_damage" => self.own_damage.to_string(),
            "zombie_damage_mult" => self.zombie_damage_mult.to_string(),
            "jump_min_distance" => self.jump_min_distance.to_string(),
            "turn_speed" => self.turn_speed.to_string(),
            "face_range" => self.face_range.to_string(),
            "corpse_lifetime" => self.corpse_lifetime.to_string(),
            "smart_steering" => if self.smart_steering { "1".to_string() } else { "0".to_string() },
            "separation_radius" => self.separation_radius.to_string(),
            "flank_amount" => self.flank_amount.to_string(),
            "target_hysteresis" => self.target_hysteresis.to_string(),
            "obstacle_avoid" => if self.obstacle_avoid { "1".to_string() } else { "0".to_string() },
            "cliff_avoid" => if self.cliff_avoid { "1".to_string() } else { "0".to_string() },
            "trace_length" => self.trace_length.to_string(),
            "trace_hz" => self.trace_hz.to_string(),
            "trace_channel" => self.trace_channel.to_string(),
            "ground_spawn" => if self.ground_spawn { "1".to_string() } else { "0".to_string() },
            "walk_speed" => self.walk_speed.to_string(),
            "speed_variation" => self.speed_variation.to_string(),
            "revive_cmc" => if self.revive_cmc { "1".to_string() } else { "0".to_string() },
            "diag_snapshots" => if self.diag_snapshots { "1".to_string() } else { "0".to_string() },
            "player_log" => if self.player_log { "1".to_string() } else { "0".to_string() },
            "perf_log" => if self.perf_log { "1".to_string() } else { "0".to_string() },
            "face_control" => if self.face_control { "1".to_string() } else { "0".to_string() },
            "vehicle_attack" => if self.vehicle_attack { "1".to_string() } else { "0".to_string() },
            "vehicle_breach_after" => self.vehicle_breach_after.to_string(),
            "vehicle_damage_mult" => self.vehicle_damage_mult.to_string(),
            "vehicle_push" => if self.vehicle_push { "1".to_string() } else { "0".to_string() },
            "vehicle_push_impulse" => self.vehicle_push_impulse.to_string(),
            "vehicle_reach" => self.vehicle_reach.to_string(),
            "spawn_ahead" => if self.spawn_ahead { "1".to_string() } else { "0".to_string() },
            "spawn_ahead_all" => if self.spawn_ahead_all { "1".to_string() } else { "0".to_string() },
            "spawn_ahead_min_speed" => self.spawn_ahead_min_speed.to_string(),
            "spawn_lead_time" => self.spawn_lead_time.to_string(),
            "spawn_side_min_deg" => self.spawn_side_min_deg.to_string(),
            "spawn_side_max_deg" => self.spawn_side_max_deg.to_string(),
            "recycle_stuck" => self.recycle_stuck.to_string(),
            "spawn_animation" => if self.spawn_animation { "1".to_string() } else { "0".to_string() },
            "spawn_anim_time" => self.spawn_anim_time.to_string(),
            "variants" => if self.variants { "1".to_string() } else { "0".to_string() },
            "weight_common" => self.weight_common.to_string(),
            "weight_runner" => self.weight_runner.to_string(),
            "weight_tank" => self.weight_tank.to_string(),
            "weight_brute" => self.weight_brute.to_string(),
            "weight_jumper" => self.weight_jumper.to_string(),
            "horde_push" => if self.horde_push { "1".to_string() } else { "0".to_string() },
            "horde_push_force" => self.horde_push_force.to_string(),
            "horde_push_min" => self.horde_push_min.to_string(),
            "horde_push_max" => self.horde_push_max.to_string(),
            "horde_push_max_speed" => self.horde_push_max_speed.to_string(),
            "vehicle_knockback" => if self.vehicle_knockback { "1".to_string() } else { "0".to_string() },
            "knockback_min_speed" => self.knockback_min_speed.to_string(),
            "observer_timeout" => self.observer_timeout.to_string(),
            _ => String::new(),
        }
    }

    pub fn sanitize(&mut self) {
        if self.max_radius < self.min_radius {
            self.max_radius = self.min_radius + 500.0;
        }
        if self.max_alive == 0 {
            self.max_alive = 1;
        }
        self.spawn_interval = self.spawn_interval.max(0.2);
        self.spawn_anim_time = self.spawn_anim_time.clamp(0.5, 8.0);
        self.horde_push_force = self.horde_push_force.max(0.0);
        self.horde_push_max = self.horde_push_max.max(1.0);
        if self.speed_multiplier <= 0.0 {
            self.speed_multiplier = 1.0;
        }
        self.trace_hz = self.trace_hz.clamp(2.0, 30.0);
        self.trace_length = self.trace_length.clamp(120.0, 1200.0);
        self.speed_variation = self.speed_variation.clamp(0.0, 0.6);
        self.target_hysteresis = self.target_hysteresis.max(1.0);
        self.spawn_side_min_deg = self.spawn_side_min_deg.clamp(5.0, 80.0);
        self.spawn_side_max_deg = self.spawn_side_max_deg.clamp(self.spawn_side_min_deg, 85.0);
        self.spawn_lead_time = self.spawn_lead_time.clamp(0.0, 10.0);
    }
}

pub const KEYS: [&str; 89] = ["enabled", "debug_log", "dump_classes", "debug_dump", "zombie_class", "start_delay", "max_alive", "spawn_interval", "min_radius", "max_radius", "spawn_z_offset", "despawn_distance", "zombie_lifetime", "wave_mode", "wave_start", "wave_growth", "wave_pause", "speed_multiplier", "chase_mode", "stop_distance", "chase_scale", "fix_controller", "jump_when_stuck", "require_authority", "zombie_speed", "kinematic_jump", "gravity", "boss_every_waves", "ai_takeover", "swap_controller", "takeover_immediate", "attack_function", "attack_range", "attack_interval", "attack_face_angle", "attack_height", "attack_los", "own_damage", "zombie_damage_mult", "jump_min_distance", "turn_speed", "face_range", "corpse_lifetime", "smart_steering", "separation_radius", "flank_amount", "target_hysteresis", "obstacle_avoid", "cliff_avoid", "trace_length", "trace_hz", "trace_channel", "ground_spawn", "walk_speed", "speed_variation", "revive_cmc", "diag_snapshots", "player_log", "perf_log", "face_control", "vehicle_attack", "vehicle_breach_after", "vehicle_damage_mult", "vehicle_push", "vehicle_push_impulse", "vehicle_reach", "spawn_ahead", "spawn_ahead_all", "spawn_ahead_min_speed", "spawn_lead_time", "spawn_side_min_deg", "spawn_side_max_deg", "recycle_stuck", "spawn_animation", "spawn_anim_time", "variants", "weight_common", "weight_runner", "weight_tank", "weight_brute", "weight_jumper", "horde_push", "horde_push_force", "horde_push_min", "horde_push_max", "horde_push_max_speed", "vehicle_knockback", "knockback_min_speed", "observer_timeout"];
