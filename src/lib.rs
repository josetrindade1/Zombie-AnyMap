//! Zombie AnyMap — zombies for Brick Rigs on ANY map.
//!
//! * discovers the game's zombie class (BP_Zombie_C) and AI controller class by itself;
//! * spawns zombies in a ring around the players with waves, an alive limit, recycling and an optional boss;
//! * on maps without a navmesh it swaps the zombie's controller (the game's behavior tree cannot path
//!   there) and drives it: picks the nearest player, faces it, avoids walls with collision rays, avoids
//!   ledges, jumps low obstacles and attacks with the character's own melee swing;
//! * when the player is in (or hiding behind) a vehicle, zombies go around it if they can and break it
//!   with the game's own melee damage if they cannot;
//! * zombies left behind respawn ahead of a moving player (far away and to the sides);
//! * writes a complete diagnostic log to `zombie_anymap.log` (game folder).
#![allow(static_mut_refs, non_snake_case, non_upper_case_globals, clippy::missing_safety_doc)]

mod config;
mod logic;
mod wire;

use brickrust::ue::coreuobject::*;
use brickrust::ue::fmath::{FRotator, FVector};
use brickrust::ue::fname::{FName, GNames};
use brickrust::ue::fproperty::FProperty;
use brickrust::ue::gameplay::actor::{AActor, AActorVTable};
use brickrust::ue::gameplay::world::{FActorSpawnParameters, GWorld};
use brickrust::ue::uclass::{UClass, UFunction, UStruct};
use brickrust::utils::vtable::copy_vtable_estimate_size;
use brickworks::br_print;
use brickworks::modinfo::ModInfo;
use brickworks::set_module_name;
use config::Config;
use core::mem::{offset_of, size_of, transmute};
use std::io::Write;

set_module_name!(b"zombie_anymap\0");

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PI: f32 = core::f32::consts::PI;

#[no_mangle]
extern "C" fn mod_info() -> ModInfo {
    ModInfo {
        name: b"Zombie AnyMap\0".as_ptr(),
        description: b"Zombies on any map: custom AI, vehicles, spawn-ahead, melee combat and waves. Config: zombie_anymap.ini\0".as_ptr(),
        version: b"1.1.0\0".as_ptr(),
        game_version: b"1.11.5\0".as_ptr(),
        authors: b"Belgica\0".as_ptr(),
    }
}

// =============================================================================================
// global state (everything runs on the game thread)
// =============================================================================================

static mut CFG: Option<Config> = None;
static mut STATE: Option<State> = None;
static mut TICK_HOOKS: Vec<(usize, usize)> = Vec::new(); // (new vtable, original Tick)
static mut EVENT_HOOKS: Vec<(usize, usize)> = Vec::new();
static mut RNG: u64 = 0x9E3779B97F4A7C15;
static mut LOGFILE: Option<std::fs::File> = None;
static mut T0: Option<std::time::Instant> = None;
static mut DUMPED: Vec<usize> = Vec::new();
static mut TOOLS: Tools = Tools::new();
static mut MELEE_ORIG: Vec<(usize, f32)> = Vec::new(); // (CDO, original MeleeDamage)

fn cfg() -> &'static Config {
    unsafe { CFG.as_ref().expect("config") }
}

// ---------------------------------------------------------------------------------------------
// logging: goes to brickworks.txt AND to zombie_anymap.log (mod-only, flushed line by line)
// ---------------------------------------------------------------------------------------------

fn elapsed() -> f32 {
    unsafe { T0.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0) }
}

fn log_line(s: &str) {
    let line = format!("[{:8.2}] {}", elapsed(), s);
    br_print!("{}", line);
    unsafe {
        if let Some(f) = LOGFILE.as_mut() {
            let _ = writeln!(f, "{}", line);
            let _ = f.flush();
        }
    }
}

macro_rules! ilog {
    ($($arg:tt)*) => {{ log_line(&format!($($arg)*)); }};
}
macro_rules! dlog {
    ($($arg:tt)*) => {{ if cfg().debug_log { log_line(&format!($($arg)*)); } }};
}

mod horde;
mod lang;
mod release;
mod sync;
mod update;
mod hud;
mod net;
mod panel;
mod physics;
mod ragdoll;

/// Reads an FName without crashing the game if the index is invalid.
unsafe fn safe_name(n: &FName) -> String {
    let block = (n.comparison_index >> 16) as usize;
    let pool = GNames();
    if block >= 8192 || (pool.allocator.current_block as usize) < block || pool.allocator.blocks[block].is_null() {
        return String::from("?");
    }
    format!("{}", n)
}

fn rand01() -> f32 {
    unsafe {
        let mut x = RNG;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        RNG = x;
        ((x.wrapping_mul(0x2545F4914F6CDD1D) >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

fn dist2(a: &FVector, b: &FVector) -> f32 {
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    (dx * dx + dy * dy).sqrt()
}

/// smallest angular difference a-b in radians, in [-PI, PI]
fn ang_diff(a: f32, b: f32) -> f32 {
    (a - b + 3.0 * PI).rem_euclid(2.0 * PI) - PI
}

// =============================================================================================
// types
// =============================================================================================

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Delay,
    Active,
    Pause,
}

#[derive(Clone, Copy)]
struct Handle {
    ptr: usize,
    idx: i32,
}

#[derive(Clone, Copy)]
struct Player {
    ptr: usize,
    idx: i32,
    pos: FVector,
    vx: f32,
    vy: f32,
    speed: f32,
    veh: bool,
}

#[derive(Clone, Copy)]
struct VehInfo {
    ptr: usize,
    idx: i32,
    origin: FVector,
    extent: FVector,
    t: f32,
    ok: bool,
}

#[derive(Clone)]
struct Z {
    ptr: usize,
    idx: i32,
    id: u32,
    born: f32,
    boss: bool,
    // stuck-zombie detection (1 Hz)
    last_pos: FVector,
    stuck: u8,
    // modes
    forced: bool,
    forced_at: f32,
    fstuck: u8,
    revived: bool,
    kin: bool,
    took: bool,
    own: bool,
    swapped: bool,
    took_at: f32,
    brain_rechecked: bool,
    ctrl: usize,
    ctrl_idx: i32,
    // own (kinematic) movement
    vz: f32,
    grounded: bool,
    cmc: usize,
    vel_off: usize,
    // rotation
    yaw: f32,
    yaw_init: bool,
    // combat
    last_attack: f32,
    attack_until: f32,
    attack_ok: u32,
    attack_fail: u32,
    // personality
    speed_mult: f32,
    flank: f32,
    // target
    target: usize,
    // direction (collision rays)
    steer_ang: f32,
    steer_init: bool,
    plan_ang: f32,
    plan_jump: bool,
    next_plan: f32,
    commit_off: f32,
    commit_until: f32,
    last_jump: f32,
    // progress (0.5 Hz) for when rays are unavailable
    avoid_dir: f32,
    prog_pos: FVector,
    sidestep_fail: u8,
    // controller: rotation/focus sync and pending swap (delayed Possess)
    ctrl_t: f32,
    swap_new: usize,
    swap_new_idx: i32,
    swap_old: usize,
    swap_old_idx: i32,
    swap_deadline: f32,
    // vehicles: attack target (occupied) or blocker (breach)
    aim_actor: usize,
    aim_idx: i32,
    aim_dist: f32,
    aim_hit: FVector,
    aim_comp: usize,
    blk_veh: usize,
    blk_idx: i32,
    blk_seen: f32,
    best_d: f32,
    best_t: f32,
    breach_until: f32,
    last_push: f32,
    // diagnostics
    snap: u8,
    dead: bool,
    // v0.9: variant, rising animation, knockback
    variant: usize,
    emerge_t: f32,
    emerge_dur: f32,
    fx_t: f32,
    mesh_base: FVector,
    mesh_rot: FVector,
    walk: f32,
    knock_t: f32,
    knock: (f32, f32),
    hit_cd: f32,
    idle_t: f32,
    act_t: f32,
    act_ok: u32,
    idle_pos: FVector,
    x: physics::Extra,
}

struct State {
    phase: Phase,
    clock: f32,
    accum: f32,
    maint_timer: f32,
    prog_timer: f32,
    player_timer: f32,
    spawn_timer: f32,
    scan_timer: f32,
    ai_scan_timer: f32,
    boss_scan_timer: f32,
    phase_timer: f32,
    wave: u32,
    to_spawn: u32,
    killed_total: u32,
    class: Option<Handle>,
    ai_class: Option<Handle>,
    boss_class: Option<Handle>,
    boss_pending: bool,
    boss_tries: u32,
    /// size of the current wave (already scaled by players and capped)
    wave_size: u32,
    next_id: u32,
    attack_fn: Option<&'static str>,
    attack_scanned: bool,
    melee_trigger: f32,
    melee_len: f32,
    melee_damage: f32,
    fallback_hits: u32,
    melee_done: bool,
    navmesh: Option<bool>,
    spawn_logs: u32,
    ctrl_fails: u32,
    auth_logged: bool,
    logged_no_class: bool,
    pawn_logged: bool,
    players: Vec<Player>,
    player_hp: Vec<(usize, f32)>,
    zombies: Vec<Z>,
    corpses: Vec<(Handle, f32)>,
    // performance
    perf_t: f32,
    perf_sum: f32,
    perf_max: f32,
    perf_n: u32,
    traces_at_last: u32,
    attacks_ok: u32,
    attacks_fail: u32,
    target_switches: u32,
    // v0.8
    vehicles: Vec<VehInfo>,
    requeued: u32,
    wave_requeued: u32,
    spawned: Vec<(usize, i32)>,
    recycled: u32,
    ahead_spawns: u32,
    breaches: u32,
    veh_swings: u32,
    known_players: Vec<(usize, bool)>,
    melee_cdos: Vec<usize>,
    local_pawn: usize,
}

impl State {
    fn new() -> State {
        State {
            phase: Phase::Delay,
            clock: 0.0,
            accum: 0.0,
            maint_timer: 0.0,
            prog_timer: 0.0,
            player_timer: 0.0,
            spawn_timer: 0.0,
            scan_timer: 0.0,
            ai_scan_timer: 0.0,
            boss_scan_timer: 0.0,
            phase_timer: 0.0,
            wave: 0,
            to_spawn: 0,
            killed_total: 0,
            class: None,
            ai_class: None,
            boss_class: None,
            boss_pending: false,
            boss_tries: 0,
            wave_size: 0,
            next_id: 1,
            attack_fn: None,
            attack_scanned: false,
            melee_trigger: 160.0,
            melee_len: 1.0,
            melee_damage: 0.35,
            fallback_hits: 0,
            melee_done: false,
            navmesh: None,
            spawn_logs: 0,
            ctrl_fails: 0,
            auth_logged: false,
            logged_no_class: false,
            pawn_logged: false,
            players: Vec::new(),
            player_hp: Vec::new(),
            zombies: Vec::new(),
            corpses: Vec::new(),
            perf_t: 0.0,
            perf_sum: 0.0,
            perf_max: 0.0,
            perf_n: 0,
            traces_at_last: 0,
            attacks_ok: 0,
            attacks_fail: 0,
            target_switches: 0,
            vehicles: Vec::new(),
            requeued: 0,
            wave_requeued: 0,
            spawned: Vec::new(),
            recycled: 0,
            ahead_spawns: 0,
            breaches: 0,
            veh_swings: 0,
            known_players: Vec::new(),
            melee_cdos: Vec::new(),
            local_pawn: 0,
        }
    }
}

/// engine tools (default objects of static libraries), looked up once
struct Tools {
    gs: Option<Handle>,
    ksl: Option<Handle>,
    plain_ai: Option<Handle>,
    looked: bool,
    trace_ok: bool,
    trace_channel: u8,
    calibrated: bool,
    traces: u32,
    jump_ok: Option<bool>,
    veh_idx: u32,
    veh_dumped: bool,
    push_logs: u32,
}
impl Tools {
    const fn new() -> Tools {
        Tools {
            gs: None,
            ksl: None,
            plain_ai: None,
            looked: false,
            trace_ok: false,
            trace_channel: 0,
            calibrated: false,
            traces: 0,
            jump_ok: None,
            veh_idx: 0,
            veh_dumped: false,
            push_logs: 0,
        }
    }
}

// UFunction parameter buffers (the engine reads parameters at their real offsets; a big zeroed buffer is safe)
#[repr(C, align(16))]
struct RawParams {
    buf: [u8; 512],
}
impl RawParams {
    fn new() -> RawParams {
        RawParams { buf: [0u8; 512] }
    }
}
#[repr(C)]
struct RetPtr {
    value: *mut AActor,
}
#[repr(C)]
struct RetVec {
    value: FVector,
}
#[repr(C)]
struct RetBool {
    value: u8,
}
#[repr(C)]
struct RetF32 {
    value: f32,
}
#[repr(C)]
struct AddMoveInput {
    dir: FVector,
    scale: f32,
    force: bool,
}

// =============================================================================================
// UObject helpers
// =============================================================================================

const INTERNAL_UNREACHABLE: i32 = 1 << 28;
const INTERNAL_PENDING_KILL: i32 = 1 << 29;

/// Checks that the object still exists WITHOUT dereferencing the pointer (uses the GObjects index).
unsafe fn obj_valid(ptr: usize, idx: i32) -> bool {
    let arr = &GObjects().array;
    if idx < 0 || idx >= arr.Count() {
        return false;
    }
    let item = arr.Get(idx);
    if item.is_null() {
        return false;
    }
    (*item).object as usize == ptr && ((*item).flags & (INTERNAL_UNREACHABLE | INTERNAL_PENDING_KILL)) == 0
}
unsafe fn h_valid(h: &Option<Handle>) -> bool {
    matches!(h, Some(x) if obj_valid(x.ptr, x.idx))
}
unsafe fn handle_of(obj: *mut UObject) -> Handle {
    Handle { ptr: obj as usize, idx: (*obj).internal_index }
}

unsafe fn class_name_of(obj: *mut UObject) -> String {
    if obj.is_null() || (*obj).class_private.is_null() {
        return String::from("null");
    }
    safe_name(&(*(*obj).class_private).ustruct.ufield.uobject.name_private)
}

unsafe fn has_function(obj: *mut UObject, name: &'static str) -> bool {
    if obj.is_null() || (*obj).class_private.is_null() {
        return false;
    }
    !(*(*obj).class_private).FindFunctionByName(name, true).is_null()
}

unsafe fn call_bool(obj: *mut UObject, name: &'static str) -> Option<bool> {
    if !has_function(obj, name) {
        return None;
    }
    let mut r = RetBool { value: 0 };
    (*obj).CallFunction(name, &mut r as *mut RetBool);
    Some(r.value != 0)
}
unsafe fn call_f32(obj: *mut UObject, name: &'static str) -> Option<f32> {
    if !has_function(obj, name) {
        return None;
    }
    let mut r = RetF32 { value: 0.0 };
    (*obj).CallFunction(name, &mut r as *mut RetF32);
    Some(r.value)
}
unsafe fn call_vec(obj: *mut UObject, name: &'static str) -> Option<FVector> {
    if !has_function(obj, name) {
        return None;
    }
    let mut r = RetVec { value: FVector::default() };
    (*obj).CallFunction(name, &mut r as *mut RetVec);
    Some(r.value)
}

/// (offset, size) of an object variable, found through Unreal's reflection data.
unsafe fn find_prop(obj: *mut UObject, name: &'static str) -> Option<(usize, i32)> {
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    let p = (*(*obj).class_private).ustruct.GetProperty_str(name);
    if p.is_null() {
        return None;
    }
    Some(((*p).offset_internal as usize, (*p).element_size))
}
unsafe fn read_f32(obj: *mut UObject, name: &'static str) -> Option<f32> {
    let (off, sz) = find_prop(obj, name)?;
    if sz != 4 {
        return None;
    }
    Some(*((obj as *const u8).add(off) as *const f32))
}
unsafe fn write_f32(obj: *mut UObject, name: &'static str, v: f32) -> bool {
    let Some((off, sz)) = find_prop(obj, name) else { return false };
    if sz != 4 {
        return false;
    }
    *((obj as *mut u8).add(off) as *mut f32) = v;
    true
}
unsafe fn read_u8(obj: *mut UObject, name: &'static str) -> Option<u8> {
    let (off, sz) = find_prop(obj, name)?;
    if sz != 1 {
        return None;
    }
    Some(*((obj as *const u8).add(off)))
}
unsafe fn read_vec(obj: *mut UObject, name: &'static str) -> Option<FVector> {
    let (off, sz) = find_prop(obj, name)?;
    if sz != 12 {
        return None;
    }
    Some(*((obj as *const u8).add(off) as *const FVector))
}
unsafe fn read_ptr(obj: *mut UObject, name: &'static str) -> *mut UObject {
    let Some((off, sz)) = find_prop(obj, name) else { return core::ptr::null_mut() };
    if sz != 8 {
        return core::ptr::null_mut();
    }
    let p = *((obj as *const u8).add(off) as *const *mut UObject);
    if (p as usize) < 0x10000 || (*p).class_private.is_null() {
        return core::ptr::null_mut();
    }
    p
}

unsafe fn get_actor_location(a: *mut AActor) -> Option<FVector> {
    if a.is_null() {
        return None;
    }
    let mut r = RetVec { value: FVector::default() };
    (*a).uobject.CallFunction("K2_GetActorLocation", &mut r as *mut RetVec);
    Some(r.value)
}

unsafe fn destroy_actor(h: &Handle) {
    if obj_valid(h.ptr, h.idx) {
        let a = h.ptr as *mut AActor;
        (*a).uobject.CallFunction("K2_DestroyActor", core::ptr::null_mut::<u8>());
    }
}

unsafe fn controller_of(a: *mut AActor) -> *mut UObject {
    let mut r = RetPtr { value: core::ptr::null_mut() };
    (*a).uobject.CallFunction("GetController", &mut r as *mut RetPtr);
    r.value as *mut UObject
}

/// Knocked out (not dead): must not be driven or have its movement "revived".
unsafe fn is_down(a: *mut UObject) -> bool {
    call_bool(a, "IsUnconscious") == Some(true)
}

unsafe fn has_authority(a: *mut UObject) -> bool {
    call_bool(a, "HasAuthority").unwrap_or(true)
}

unsafe fn find_object_by_name(name: &'static str) -> Option<Handle> {
    let fname = FName::search_str(name);
    if fname.comparison_index == 0 {
        return None;
    }
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        if (*obj).name_private.comparison_index == fname.comparison_index {
            return Some(handle_of(obj as *mut UObject));
        }
    }
    None
}

/// Class (UClass) by exact name.
unsafe fn find_class_exact(name: &'static str) -> Option<Handle> {
    let fname = FName::search_str(name);
    if fname.comparison_index == 0 {
        return None;
    }
    let class_fn = FName::search_str("Class");
    let bgc_fn = FName::search_str("BlueprintGeneratedClass");
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.name_private.comparison_index != fname.comparison_index {
            continue;
        }
        let cidx = (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index;
        if cidx == class_fn.comparison_index || cidx == bgc_fn.comparison_index {
            return Some(handle_of(obj as *mut UObject));
        }
    }
    None
}

// =============================================================================================
// calling a UFunction with NAMED parameters (offsets read from the engine's reflection data)
// =============================================================================================

struct PInfo {
    name: String,
    off: usize,
    size: i32,
}
static mut FN_CACHE: Vec<(usize, Vec<PInfo>)> = Vec::new();

unsafe fn fn_info(f: *const UFunction) -> usize {
    let key = f as usize;
    if let Some(i) = FN_CACHE.iter().position(|(k, _)| *k == key) {
        return i;
    }
    let mut v: Vec<PInfo> = Vec::new();
    let mut p = (*f).ustruct.child_properties as *const FProperty;
    while !p.is_null() && v.len() < 40 {
        v.push(PInfo { name: safe_name(&(*p).field.name_private), off: (*p).offset_internal as usize, size: (*p).element_size });
        p = (*p).field.next as *const FProperty;
    }
    FN_CACHE.push((key, v));
    FN_CACHE.len() - 1
}

struct FnCall {
    obj: *mut UObject,
    name: &'static str,
    ci: usize,
    buf: RawParams,
}
impl FnCall {
    unsafe fn new(obj: *mut UObject, name: &'static str) -> Option<FnCall> {
        if obj.is_null() || (*obj).class_private.is_null() {
            return None;
        }
        let f = (*(*obj).class_private).FindFunctionByName(name, true);
        if f.is_null() {
            return None;
        }
        Some(FnCall { obj, name, ci: fn_info(f as *const UFunction), buf: RawParams::new() })
    }
    fn find(&self, n: &str) -> Option<(usize, i32)> {
        unsafe { FN_CACHE[self.ci].1.iter().find(|p| p.name == n).map(|p| (p.off, p.size)) }
    }
    /// Like `put`, but the name matches in any letter case (the engine reports `Switch` as `SWITCH`)
    /// and the parameter must be exactly where expected.
    unsafe fn put_at(&mut self, n: &str, off: usize, bytes: &[u8]) -> bool {
        let ok = FN_CACHE[self.ci].1.iter().any(|p| p.name.eq_ignore_ascii_case(n) && p.off == off && p.size as usize == bytes.len());
        if ok && off + bytes.len() <= 512 {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.buf.as_mut_ptr().add(off), bytes.len());
        }
        ok
    }
    unsafe fn put(&mut self, n: &str, want: i32, bytes: &[u8]) -> bool {
        match self.find(n) {
            Some((o, s)) if s == want && o + bytes.len() <= 512 => {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.buf.as_mut_ptr().add(o), bytes.len());
                true
            }
            _ => false,
        }
    }
    unsafe fn ptr(&mut self, n: &str, v: usize) -> bool {
        self.put(n, 8, &v.to_ne_bytes())
    }
    unsafe fn i32_(&mut self, n: &str, v: i32) -> bool {
        self.put(n, 4, &v.to_ne_bytes())
    }
    unsafe fn u8_(&mut self, n: &str, v: u8) -> bool {
        self.put(n, 1, &[v])
    }
    /// 1- or 4-byte enum (depends on how the engine declares the parameter)
    unsafe fn enum_(&mut self, n: &str, v: u8) -> bool {
        match self.find(n) {
            Some((_, 1)) => self.put(n, 1, &[v]),
            Some((_, 4)) => self.put(n, 4, &(v as i32).to_ne_bytes()),
            _ => false,
        }
    }
    unsafe fn vec(&mut self, n: &str, v: &FVector) -> bool {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(&v.x.to_ne_bytes());
        b[4..8].copy_from_slice(&v.y.to_ne_bytes());
        b[8..12].copy_from_slice(&v.z.to_ne_bytes());
        self.put(n, 12, &b)
    }
    unsafe fn call(&mut self) {
        (*self.obj).CallFunction(self.name, &mut self.buf as *mut RawParams);
    }
    unsafe fn ret_u8(&self) -> u8 {
        match self.find("ReturnValue") {
            Some((o, _)) => *self.buf.buf.as_ptr().add(o),
            None => 0,
        }
    }
    unsafe fn ret_ptr(&self) -> usize {
        match self.find("ReturnValue") {
            Some((o, 8)) => *(self.buf.buf.as_ptr().add(o) as *const usize),
            _ => 0,
        }
    }
    unsafe fn get_ptr(&self, n: &str) -> usize {
        match self.find(n) {
            Some((o, 8)) => *(self.buf.buf.as_ptr().add(o) as *const usize),
            _ => 0,
        }
    }
    unsafe fn get_vec(&self, n: &str) -> Option<FVector> {
        match self.find(n) {
            Some((o, 12)) => Some(*(self.buf.buf.as_ptr().add(o) as *const FVector)),
            _ => None,
        }
    }
    fn names(&self) -> String {
        unsafe { FN_CACHE[self.ci].1.iter().map(|p| format!("{}@{}({})", p.name, p.off, p.size)).collect::<Vec<_>>().join(", ") }
    }
}

// =============================================================================================
// diagnostics
// =============================================================================================

const STOP_CLASSES: &[&str] = &[
    "Character", "Pawn", "Actor", "Object", "AIController", "Controller", "GameModeBase", "GameMode",
    "GameStateBase", "GameState", "Info", "ActorComponent", "SceneComponent", "MovementComponent",
    "PawnMovementComponent", "NavMovementComponent",
];

unsafe fn prop_type_name(p: *const FProperty) -> String {
    let cp = (*p).field.class_private;
    if cp.is_null() {
        return String::from("?");
    }
    safe_name(&(*cp).name)
}

unsafe fn describe_function(f: *const brickrust::ue::uclass::UField) -> String {
    let name = safe_name(&(*f).uobject.name_private);
    let uf = f as *const UFunction;
    let flags = *((f as *const u8).add(size_of::<UStruct>()) as *const u32);
    let mut params: Vec<String> = Vec::new();
    let mut p = (*uf).ustruct.child_properties as *const FProperty;
    while !p.is_null() && params.len() < 24 {
        params.push(format!("{}:{}", safe_name(&(*p).field.name_private), prop_type_name(p)));
        p = (*p).field.next as *const FProperty;
    }
    format!("{}({}) [flags=0x{:08x}]", name, params.join(", "), flags)
}

unsafe fn chain_string(cls: *mut UClass) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut cur = &(*cls).ustruct as *const UStruct;
    while !cur.is_null() && names.len() < 14 {
        names.push(safe_name(&(*cur).ufield.uobject.name_private));
        cur = (*cur).super_struct;
    }
    names.join(" > ")
}

/// Lists the inheritance chain, functions (with parameters) and variables (with offset/size) of a class (dump_classes=1).
unsafe fn dump_class(cls: *mut UClass, title: &str) {
    dump_class_v(cls, title, false)
}

unsafe fn dump_class_v(cls: *mut UClass, title: &str, force_vars: bool) {
    if DUMPED.contains(&(cls as usize)) {
        return;
    }
    ilog!("DIAG ===== {} =====", title);
    ilog!("DIAG {} cadeia: {}", title, chain_string(cls));
    let mut cur = &(*cls).ustruct as *const UStruct;
    let mut depth = 0;
    while !cur.is_null() && depth < 8 {
        let name = safe_name(&(*cur).ufield.uobject.name_private);
        if STOP_CLASSES.contains(&name.as_str()) {
            break;
        }
        if DUMPED.contains(&(cur as usize)) {
            cur = (*cur).super_struct;
            depth += 1;
            continue;
        }
        DUMPED.push(cur as usize);
        let mut f = (*cur).children;
        let mut n = 0;
        while !f.is_null() && n < 250 {
            ilog!("DIAG {} :: {} FUNC {}", title, name, describe_function(f));
            f = (*f).next;
            n += 1;
        }
        if cfg().debug_dump || force_vars {
            let mut p = (*cur).child_properties as *const FProperty;
            let mut m = 0;
            while !p.is_null() && m < 250 {
                ilog!(
                    "DIAG {} :: {} VAR {}:{} @{} (tam {})",
                    title,
                    name,
                    safe_name(&(*p).field.name_private),
                    prop_type_name(p),
                    (*p).offset_internal,
                    (*p).element_size
                );
                p = (*p).field.next as *const FProperty;
                m += 1;
            }
        }
        cur = (*cur).super_struct;
        depth += 1;
    }
}

unsafe fn inherits_idx(cls: *const UStruct, idx: u32) -> bool {
    let mut cur = cls;
    let mut n = 0;
    while !cur.is_null() && n < 20 {
        if (*cur).ufield.uobject.name_private.comparison_index == idx {
            return true;
        }
        cur = (*cur).super_struct;
        n += 1;
    }
    false
}

/// Counts instances of interesting classes and lists the active GameMode/GameState. Returns whether a navmesh exists.
unsafe fn world_survey(tag: &str) -> bool {
    let watch: [&'static str; 11] = [
        "RecastNavMesh", "NavMeshBoundsVolume", "NavigationSystemV1", "ZombieGameMode", "ZombieGameState",
        "BP_Zombie_C", "BP_ZombieBoss_C", "BP_ZombieAIController_C", "BehaviorTreeComponent", "AIPerceptionComponent",
        "PlayerController",
    ];
    let idxs: Vec<u32> = watch.iter().map(|n| FName::search_str(n).comparison_index).collect();
    let mut counts = [0u32; 11];
    let gm_idx = FName::search_str("GameModeBase").comparison_index;
    let gs_idx = FName::search_str("GameStateBase").comparison_index;
    let mut modes: Vec<String> = Vec::new();
    let mut total = 0u32;
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        total += 1;
        let o = &*obj;
        if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
            continue;
        }
        let cidx = (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index;
        for (i, w) in idxs.iter().enumerate() {
            if *w != 0 && *w == cidx {
                counts[i] += 1;
            }
        }
        let cs = &(*o.class_private).ustruct as *const UStruct;
        if (gm_idx != 0 && inherits_idx(cs, gm_idx)) || (gs_idx != 0 && inherits_idx(cs, gs_idx)) {
            let n = format!("{} [{}]", safe_name(&(*o.class_private).ustruct.ufield.uobject.name_private), chain_string(o.class_private as *mut UClass));
            if !modes.contains(&n) {
                modes.push(n);
            }
        }
    }
    let mut line = String::new();
    for (i, w) in watch.iter().enumerate() {
        line.push_str(&format!("{}={} ", w, counts[i]));
    }
    ilog!("DIAG mundo ({}): objetos={} | instancias: {}", tag, total, line);
    for m in modes.iter() {
        ilog!("DIAG mundo ({}): GameMode/GameState ativo: {}", tag, m);
    }
    let has_nav = counts[0] > 0 || counts[1] > 0;
    if !has_nav {
        ilog!("DIAG mundo ({}): NAO ha RecastNavMesh nem NavMeshBoundsVolume => a IA de caminho do jogo nao funciona aqui; o mod assume os zumbis", tag);
    }
    has_nav
}

unsafe fn cmc_state(cmc: *mut UObject) -> String {
    if cmc.is_null() {
        return String::from("CMC=NENHUM");
    }
    format!(
        "CMC[{}] ativo={:?} tick={:?} caindo={:?} no_chao={:?} modo={:?} vel_max={:?} vel={:?}",
        class_name_of(cmc),
        call_bool(cmc, "IsActive"),
        call_bool(cmc, "IsComponentTickEnabled"),
        call_bool(cmc, "IsFalling"),
        call_bool(cmc, "IsMovingOnGround"),
        read_u8(cmc, "MovementMode"),
        read_f32(cmc, "MaxWalkSpeed"),
        read_vec(cmc, "Velocity").map(|v| (v.x as i32, v.y as i32, v.z as i32)),
    )
}

unsafe fn diag_zombie(st: &State, z: &Z, label: &str) {
    let a = z.ptr as *mut AActor;
    let u = a as *mut UObject;
    let pos = get_actor_location(a).unwrap_or_default();
    let ctrl = controller_of(a);
    let brain = read_brain(ctrl);
    let cmc = read_ptr(u, "CharacterMovement");
    let dmin = st.players.iter().map(|p| dist2(&pos, &p.pos)).fold(f32::MAX, f32::min);
    ilog!(
        "DIAG zumbi #{} [{}] idade={:.1}s chefe={} pos=({:.0},{:.0},{:.0}) dist_jogador={:.0} vel_jogo={:?} | modo: assumido={} trocou_ctrl={} forcado={} proprio={} | alvo={} dir={:.0}gr yaw={:.0}gr | vida={:?} morto={:?} atacando={:?} golpes_ok={} falhos={} | controlador={} cerebro_rodando={:?} | {}",
        z.id,
        label,
        st.clock - z.born,
        z.boss,
        pos.x,
        pos.y,
        pos.z,
        dmin,
        call_vec(u, "GetVelocity").map(|v| (v.x as i32, v.y as i32, v.z as i32)),
        z.own,
        z.swapped,
        z.forced,
        z.kin,
        z.target,
        z.steer_ang.to_degrees(),
        z.yaw,
        call_f32(u, "GetHealth"),
        call_bool(u, "IsDead"),
        call_bool(u, "IsPerformingMeleeAction"),
        z.attack_ok,
        z.attack_fail,
        if ctrl.is_null() { String::from("NENHUM") } else { class_name_of(ctrl) },
        is_running(brain),
        cmc_state(cmc)
    );
}

// =============================================================================================
// engine tools: GameplayStatics / KismetSystemLibrary / plain AIController
// =============================================================================================

unsafe fn ensure_tools() {
    if TOOLS.looked {
        return;
    }
    TOOLS.looked = true;
    TOOLS.gs = find_object_by_name("Default__GameplayStatics");
    TOOLS.ksl = find_object_by_name("Default__KismetSystemLibrary");
    TOOLS.plain_ai = find_class_exact("AIController");
    TOOLS.veh_idx = FName::search_str("BrickVehicle").comparison_index;
    ilog!(
        "ferramentas: GameplayStatics={} KismetSystemLibrary={} AIController_simples={}",
        TOOLS.gs.is_some(),
        TOOLS.ksl.is_some(),
        TOOLS.plain_ai.is_some()
    );
    if let Some(h) = TOOLS.gs {
        for n in ["GetNumPlayerControllers", "GetPlayerPawn"] {
            if let Some(c) = FnCall::new(h.ptr as *mut UObject, n) {
                ilog!("assinatura {}: {}", n, c.names());
            } else {
                ilog!("assinatura {}: NAO ENCONTRADA", n);
            }
        }
    }
    if let Some(h) = TOOLS.ksl {
        if let Some(c) = FnCall::new(h.ptr as *mut UObject, "LineTraceSingle") {
            ilog!("assinatura LineTraceSingle: {}", c.names());
            if let Some(g) = TOOLS.gs {
                match FnCall::new(g.ptr as *mut UObject, "BreakHitResult") {
                    Some(b) => ilog!("assinatura BreakHitResult: {}", b.names()),
                    None => ilog!("assinatura BreakHitResult: NAO ENCONTRADA (nao da para saber QUAL objeto o raio acertou; ataque a veiculos limitado)"),
                }
            }
        } else {
            ilog!("assinatura LineTraceSingle: NAO ENCONTRADA (sem desvio de obstaculos)");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// collision rays (line traces)
// ---------------------------------------------------------------------------------------------

unsafe fn trace_ch(wc: *mut UObject, a: &FVector, b: &FVector, ch: u8) -> Option<bool> {
    let h = TOOLS.ksl.filter(|h| obj_valid(h.ptr, h.idx))?;
    let mut c = FnCall::new(h.ptr as *mut UObject, "LineTraceSingle")?;
    if !c.ptr("WorldContextObject", wc as usize) {
        return None;
    }
    c.vec("Start", a);
    c.vec("End", b);
    c.enum_("TraceChannel", ch);
    c.u8_("bTraceComplex", 0);
    c.u8_("bIgnoreSelf", 1);
    physics::put_ignore(&mut c);
    c.call();
    TOOLS.traces += 1;
    Some(c.ret_u8() != 0)
}

unsafe fn trace(wc: *mut UObject, a: &FVector, b: &FVector) -> bool {
    if !TOOLS.trace_ok {
        return false;
    }
    trace_ch(wc, a, b, TOOLS.trace_channel).unwrap_or(false)
}

/// Finds which trace channel sees the ground (ETraceTypeQuery 0 = Visibility normally).
unsafe fn calibrate_trace(wc: *mut UObject, pos: &FVector) {
    if TOOLS.calibrated {
        return;
    }
    TOOLS.calibrated = true;
    if TOOLS.ksl.is_none() || !cfg().obstacle_avoid && !cfg().ground_spawn {
        return;
    }
    let down = FVector { x: pos.x, y: pos.y, z: pos.z - 400.0 };
    let up = FVector { x: pos.x, y: pos.y, z: pos.z + 400.0 };
    let wanted = cfg().trace_channel;
    let mut hits: Vec<u8> = Vec::new();
    for ch in 0u8..6 {
        if wanted >= 0 && ch as i32 != wanted {
            continue;
        }
        let g = trace_ch(wc, pos, &down, ch);
        let s = trace_ch(wc, pos, &up, ch);
        ilog!("teste de raio: canal {} chao_abaixo={:?} teto_acima={:?}", ch, g, s);
        if g == Some(true) {
            hits.push(ch);
        }
    }
    if let Some(ch) = hits.first() {
        TOOLS.trace_channel = *ch;
        TOOLS.trace_ok = true;
        ilog!("raios de colisao OK: usando o canal {}", ch);
    } else {
        ilog!("raios de colisao NAO funcionaram (nenhum canal viu o chao): desvio de obstaculos desligado, usando so deteccao de zumbi preso");
    }
}

/// Ground height right below (x,y) by bisection with rays (without decoding the FHitResult).
unsafe fn find_ground(wc: *mut UObject, x: f32, y: f32, z_top: f32, z_bot: f32) -> Option<f32> {
    let top = FVector { x, y, z: z_top };
    if trace(wc, &top, &FVector { x, y, z: z_top - 30.0 }) {
        return None; // starts inside geometry
    }
    if !trace(wc, &top, &FVector { x, y, z: z_bot }) {
        return None; // no ground
    }
    let (mut lo, mut hi) = (z_bot, z_top - 30.0);
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        if trace(wc, &top, &FVector { x, y, z: mid }) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

struct Probe {
    mid: bool,
    low: bool,
    cliff: bool,
}

/// Result of a ray with the object that was hit (decoded by the engine's own BreakHitResult).
#[derive(Clone, Copy)]
struct Hit {
    actor: usize,
    comp: usize,
    loc: FVector,
    dist: f32,
}

/// None = tools unavailable; Some((false,None)) = clear; Some((true, hit)) = blocked (hit is present when decodable)
unsafe fn trace_hit(wc: *mut UObject, a: &FVector, b: &FVector) -> Option<(bool, Option<Hit>)> {
    if !TOOLS.trace_ok {
        return None;
    }
    let k = TOOLS.ksl.filter(|h| obj_valid(h.ptr, h.idx))?;
    let mut c = FnCall::new(k.ptr as *mut UObject, "LineTraceSingle")?;
    if !c.ptr("WorldContextObject", wc as usize) {
        return None;
    }
    c.vec("Start", a);
    c.vec("End", b);
    c.enum_("TraceChannel", TOOLS.trace_channel);
    c.u8_("bTraceComplex", 0);
    c.u8_("bIgnoreSelf", 1);
    physics::put_ignore(&mut c);
    c.call();
    TOOLS.traces += 1;
    if c.ret_u8() == 0 {
        return Some((false, None));
    }
    let hit = (|| {
        let g = TOOLS.gs.filter(|h| obj_valid(h.ptr, h.idx))?;
        let (ooff, osz) = c.find("OutHit")?;
        let mut bk = FnCall::new(g.ptr as *mut UObject, "BreakHitResult")?;
        let (hoff, hsz) = bk.find("Hit")?;
        if hsz != osz || osz <= 0 || hoff + hsz as usize > 512 || ooff + osz as usize > 512 {
            return None;
        }
        core::ptr::copy_nonoverlapping(c.buf.buf.as_ptr().add(ooff), bk.buf.buf.as_mut_ptr().add(hoff), osz as usize);
        bk.call();
        let actor = bk.get_ptr("HitActor");
        let comp = bk.get_ptr("HitComponent");
        let loc = bk.get_vec("ImpactPoint").unwrap_or(*b);
        let dist = ((loc.x - a.x).powi(2) + (loc.y - a.y).powi(2) + (loc.z - a.z).powi(2)).sqrt();
        Some(Hit { actor, comp, loc, dist })
    })();
    Some((true, hit))
}

unsafe fn probe(wc: *mut UObject, zp: &FVector, ang: f32, len: f32, check_cliff: bool) -> Probe {
    probe_v(wc, zp, ang, len, check_cliff, false).0
}

unsafe fn probe_v(wc: *mut UObject, zp: &FVector, ang: f32, len: f32, check_cliff: bool, want_hit: bool) -> (Probe, Option<Hit>) {
    let (dx, dy) = (ang.cos(), ang.sin());
    let m0 = FVector { x: zp.x, y: zp.y, z: zp.z + 20.0 };
    let m1 = FVector { x: zp.x + dx * len, y: zp.y + dy * len, z: zp.z + 20.0 };
    let mut hit: Option<Hit> = None;
    let mid = if want_hit {
        match trace_hit(wc, &m0, &m1) {
            Some((b, h)) => {
                hit = h;
                b
            }
            None => false,
        }
    } else {
        trace(wc, &m0, &m1)
    };
    let mut low = false;
    let mut cliff = false;
    if !mid {
        let l0 = FVector { x: zp.x, y: zp.y, z: zp.z - 55.0 };
        let l1 = FVector { x: zp.x + dx * len * 0.6, y: zp.y + dy * len * 0.6, z: zp.z - 55.0 };
        low = trace(wc, &l0, &l1);
        if check_cliff {
            let p = FVector { x: zp.x + dx * 140.0, y: zp.y + dy * 140.0, z: zp.z };
            cliff = !trace(wc, &p, &FVector { x: p.x, y: p.y, z: p.z - 260.0 });
        }
    }
    (Probe { mid, low, cliff }, hit)
}

// ---------------------------------------------------------------------------------------------
// vehicles
// ---------------------------------------------------------------------------------------------

unsafe fn is_vehicle_actor(p: usize) -> bool {
    if TOOLS.veh_idx == 0 || p < 0x10000 {
        return false;
    }
    let o = p as *mut UObject;
    if (*o).class_private.is_null() {
        return false;
    }
    inherits_idx(&(*(*o).class_private).ustruct as *const UStruct, TOOLS.veh_idx)
}

/// Actor bounding box (GetActorBounds): (center, half-extent).
unsafe fn actor_bounds(ptr: usize) -> Option<(FVector, FVector)> {
    let mut c = FnCall::new(ptr as *mut UObject, "GetActorBounds")?;
    c.u8_("bOnlyCollidingComponents", 1);
    c.call();
    Some((c.get_vec("Origin")?, c.get_vec("BoxExtent")?))
}

/// Vehicle bounds with a 0.25 s cache.
unsafe fn veh_info(cache: &mut Vec<VehInfo>, now: f32, ptr: usize, idx: i32) -> Option<(FVector, FVector)> {
    if let Some(v) = cache.iter_mut().find(|v| v.ptr == ptr) {
        if now - v.t < 0.25 {
            return if v.ok { Some((v.origin, v.extent)) } else { None };
        }
        match actor_bounds(ptr) {
            Some((o, e)) => {
                v.origin = o;
                v.extent = e;
                v.ok = true;
            }
            None => v.ok = false,
        }
        v.t = now;
        return if v.ok { Some((v.origin, v.extent)) } else { None };
    }
    let r = actor_bounds(ptr);
    cache.push(VehInfo {
        ptr,
        idx,
        origin: r.map(|x| x.0).unwrap_or_default(),
        extent: r.map(|x| x.1).unwrap_or_default(),
        t: now,
        ok: r.is_some(),
    });
    if cache.len() > 24 {
        cache.retain(|v| obj_valid(v.ptr, v.idx));
    }
    r
}

/// First component in the chain (itself or its parents) that simulates physics.
unsafe fn sim_component(comp: usize) -> usize {
    let mut cur = comp;
    for _ in 0..4 {
        if cur < 0x10000 {
            return 0;
        }
        let o = cur as *mut UObject;
        if (*o).class_private.is_null() {
            return 0;
        }
        if let Some(mut c) = FnCall::new(o, "IsSimulatingPhysics") {
            c.call();
            if c.ret_u8() != 0 {
                return cur;
            }
        }
        let Some(mut p) = FnCall::new(o, "GetAttachParent") else { return 0 };
        p.call();
        cur = p.ret_ptr();
    }
    0
}

/// Pushes the vehicle at the contact point (physics impulse), like a zombie leaning on the hull.
unsafe fn push_vehicle(z: &mut Z, clock: f32, dir: (f32, f32)) {
    let c = cfg();
    if !c.vehicle_push || z.aim_comp == 0 || clock - z.last_push < 0.45 {
        return;
    }
    z.last_push = clock;
    let comp = sim_component(z.aim_comp);
    if comp == 0 {
        if TOOLS.push_logs < 6 {
            TOOLS.push_logs += 1;
            ilog!("empurrao: componente {} nao simula fisica (nem os pais); sem impulso", class_name_of(z.aim_comp as *mut UObject));
        }
        return;
    }
    let o = comp as *mut UObject;
    let mut mag = c.vehicle_push_impulse * (0.8 + 0.4 * rand01());
    if c.vehicle_guard {
        // a shove on a car at speed, or on a light loose part, sends it flying
        if physics::speed_near(&z.aim_hit) > c.horde_push_max_speed {
            return;
        }
        mag = mag.min(logic::push_caps(call_f32(o, "GetMass").unwrap_or(0.0)).0);
        if mag <= 0.0 {
            return;
        }
    }
    let imp = FVector { x: dir.0 * mag, y: dir.1 * mag, z: 0.0 };
    if let Some(mut f) = FnCall::new(o, "AddImpulseAtLocation") {
        f.vec("Impulse", &imp);
        f.vec("Location", &z.aim_hit);
        f.call();
        if TOOLS.push_logs < 6 {
            TOOLS.push_logs += 1;
            ilog!(
                "empurrao aplicado: componente={} massa={:?} impulso={:.0} no ponto ({:.0},{:.0},{:.0})",
                class_name_of(o),
                call_f32(o, "GetMass"),
                mag,
                z.aim_hit.x,
                z.aim_hit.y,
                z.aim_hit.z
            );
        }
    }
}

/// Scales the swing damage (MeleeDamage on the CDOs) right before swinging.
unsafe fn set_melee_mult(cdos: &[usize], mult: f32) {
    for p in cdos {
        if let Some((_, orig)) = MELEE_ORIG.iter().find(|(q, _)| q == p) {
            write_f32(*p as *mut UObject, "MeleeDamage", *orig * mult);
        }
    }
}

/// Records (once) a vehicle that was seen and dumps its class to the log for later fine-tuning.
unsafe fn note_vehicle(ptr: usize, why: &str) {
    if ptr < 0x10000 {
        return;
    }
    let o = ptr as *mut UObject;
    if TOOLS.veh_dumped {
        return;
    }
    TOOLS.veh_dumped = true;
    ilog!("VEICULO visto ({}): classe={} cadeia={}", why, class_name_of(o), if (*o).class_private.is_null() { String::new() } else { chain_string((*o).class_private as *mut UClass) });
    if let Some((og, ex)) = actor_bounds(ptr) {
        ilog!("VEICULO bounds: centro=({:.0},{:.0},{:.0}) meia-extensao=({:.0},{:.0},{:.0})", og.x, og.y, og.z, ex.x, ex.y, ex.z);
    }
    if !(*o).class_private.is_null() {
        dump_class_v((*o).class_private as *mut UClass, "VEICULO", true);
    }
}

// =============================================================================================
// class discovery
// =============================================================================================

const BAD_WORDS: &[&str] = &[
    "controller", "spawn", "gamemode", "game_mode", "mode", "state", "hud", "widget", "anim", "weapon",
    "manager", "gib", "ragdoll", "skeleton", "effect", "fx", "sound", "marker", "volume", "trigger", "boss",
    "action", "staticinfo", "team",
];

#[derive(Clone, Copy, PartialEq)]
enum ScanKind {
    ZombiePawn,
    AiController,
    Boss,
}

unsafe fn scan_for_class(kind: ScanKind) -> Option<Handle> {
    let c = cfg();
    let class_fn = FName::search_str("Class");
    let bgc_fn = FName::search_str("BlueprintGeneratedClass");
    let want = if kind == ScanKind::ZombiePawn { c.zombie_class.to_ascii_lowercase() } else { String::new() };

    let mut best: Option<(i32, usize, usize)> = None;
    let mut best_name = String::new();
    let mut others: Vec<(String, usize)> = Vec::new();

    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() {
            continue;
        }
        let cidx = (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index;
        if cidx != class_fn.comparison_index && cidx != bgc_fn.comparison_index {
            continue;
        }
        let name = safe_name(&o.name_private);
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("skel_") || lower.starts_with("reinst_") || lower.starts_with("default__") {
            continue;
        }
        let key = if !want.is_empty() { want.as_str() } else { "zombie" };
        if !lower.contains(key) {
            continue;
        }
        let cls = obj as *mut UClass;
        if kind == ScanKind::ZombiePawn && lower.contains("zombie") {
            others.push((name.clone(), obj as usize));
        }
        if !(*cls).ustruct.InheritsFrom_str("Actor") {
            continue;
        }
        let mut score = 0;
        match kind {
            ScanKind::ZombiePawn => {
                let is_pawn = (*cls).ustruct.InheritsFrom_str("Pawn");
                if want.is_empty() && (!is_pawn || BAD_WORDS.iter().any(|w| lower.contains(w))) {
                    dlog!("IGNORADO {} (pawn={})", name, is_pawn);
                    continue;
                }
                if (*cls).ustruct.InheritsFrom_str("Character") {
                    score += 1;
                }
                if !want.is_empty() && lower == want {
                    score += 10;
                }
            }
            ScanKind::Boss => {
                if !lower.contains("boss") || !(*cls).ustruct.InheritsFrom_str("Pawn") {
                    continue;
                }
                if (*cls).ustruct.InheritsFrom_str("Character") {
                    score += 1;
                }
            }
            ScanKind::AiController => {
                if !lower.contains("controller") || !(*cls).ustruct.InheritsFrom_str("Controller") {
                    continue;
                }
                if (*cls).ustruct.InheritsFrom_str("AIController") {
                    score += 1;
                }
            }
        }
        dlog!("CANDIDATO {}", name);
        if lower.ends_with("_c") {
            score += 2;
        }
        let better = match best {
            None => true,
            Some((bs, bl, _)) => score > bs || (score == bs && name.len() < bl),
        };
        if better {
            best = Some((score, name.len(), obj as usize));
            best_name = name;
        }
    }

    if kind == ScanKind::ZombiePawn && c.dump_classes {
        for (n, p) in others.iter() {
            dump_class(*p as *mut UClass, n);
        }
    }

    best.map(|(_, _, ptr)| {
        ilog!("classe escolhida = {}", best_name);
        handle_of(ptr as *mut UObject)
    })
}

/// Attack function (tolerates only a ReturnValue parameter): prefers PerformMeleeAction.
unsafe fn find_attack_fn(cls: *mut UClass) -> Option<&'static str> {
    let c = cfg();
    let want = c.attack_function.trim().to_string();
    if want.eq_ignore_ascii_case("none") || want.is_empty() {
        return None;
    }
    let mut found: Vec<(String, bool)> = Vec::new();
    let mut cur = &(*cls).ustruct as *const UStruct;
    let mut depth = 0;
    while !cur.is_null() && depth < 8 {
        let cname = safe_name(&(*cur).ufield.uobject.name_private);
        if matches!(cname.as_str(), "Character" | "Pawn" | "Actor" | "Object") {
            break;
        }
        let mut f = (*cur).children;
        let mut n = 0;
        while !f.is_null() && n < 400 {
            let name = safe_name(&(*f).uobject.name_private);
            let lower = name.to_ascii_lowercase();
            // only functions without input parameters count (the return value is allowed)
            let mut only_ret = true;
            let mut p = (*(f as *const UFunction)).ustruct.child_properties as *const FProperty;
            let mut k = 0;
            while !p.is_null() && k < 24 {
                if safe_name(&(*p).field.name_private) != "ReturnValue" {
                    only_ret = false;
                }
                p = (*p).field.next as *const FProperty;
                k += 1;
            }
            if !want.eq_ignore_ascii_case("auto") {
                if lower == want.to_ascii_lowercase() {
                    found.push((name, only_ret));
                }
            } else {
                let noise = lower.starts_with("server")
                    || lower.starts_with("client")
                    || lower.starts_with("multicast")
                    || lower.starts_with("onrep")
                    || lower.starts_with("is")
                    || lower.starts_with("get")
                    || lower.starts_with("can")
                    || lower.starts_with("on")
                    || lower.contains("ubergraph");
                if !noise && (lower.contains("melee") || lower.contains("attack")) {
                    found.push((name, only_ret));
                }
            }
            f = (*f).next;
            n += 1;
        }
        cur = (*cur).super_struct;
        depth += 1;
    }
    for (n, ok) in found.iter() {
        ilog!("ATAQUE candidato {} ({})", n, if *ok { "sem parametros de entrada" } else { "tem parametros, ignorado" });
    }
    let mut ok: Vec<String> = found.into_iter().filter(|(_, ok)| *ok).map(|(n, _)| n).collect();
    ok.sort_by_key(|n| {
        let l = n.to_ascii_lowercase();
        (l != "performmeleeaction", l != "attack", n.len())
    });
    ok.into_iter().next().map(|n| {
        ilog!("funcao de ataque escolhida = {}", n);
        &*Box::leak(n.into_boxed_str())
    })
}

/// Reads the zombie swing numbers (MeleeAction), applies zombie_damage_mult and derives range/duration.
unsafe fn read_melee_info(st: &mut State) {
    st.melee_done = true;
    let c = cfg();
    let mut trigger = c.attack_range;
    for (name, label) in [("Default__BP_ZombieMeleeAction_C", "zumbi"), ("Default__BP_ZombieBossMeleeAction_C", "chefe")] {
        let Some(h) = find_object_by_name(name) else {
            ilog!("golpe do {}: objeto {} nao encontrado", label, name);
            continue;
        };
        let o = h.ptr as *mut UObject;
        if !st.melee_cdos.contains(&h.ptr) {
            st.melee_cdos.push(h.ptr);
        }
        let dmg = read_f32(o, "MeleeDamage");
        let t = read_f32(o, "ApplyDamageTime");
        let sd = read_f32(o, "DamageSweepDistance");
        let sr = read_f32(o, "DamageSweepRadius");
        let len = read_f32(o, "ActionLength");
        let rate = read_f32(o, "PlayRate");
        ilog!(
            "golpe do {}: MeleeDamage={:?} ApplyDamageTime={:?} DamageSweepDistance={:?} DamageSweepRadius={:?} ActionLength={:?} PlayRate={:?}",
            label, dmg, t, sd, sr, len, rate
        );
        if label == "zumbi" {
            if let (Some(d0), Some(r0)) = (sd, sr) {
                // the swing sweeps in front of the character: useful reach ~ distance + radius
                trigger = trigger.min((d0 + r0).max(90.0));
            }
            if let Some(d0) = dmg {
                if d0 > 0.0 && d0 < 10.0 {
                    st.melee_damage = d0;
                }
            }
            if let Some(l) = len {
                st.melee_len = (l / rate.unwrap_or(1.0).max(0.1)).clamp(0.4, 4.0);
            }
        }
        if let Some(d0) = dmg {
            let orig = match MELEE_ORIG.iter().find(|(p, _)| *p == h.ptr) {
                Some((_, v)) => *v,
                None => {
                    MELEE_ORIG.push((h.ptr, d0));
                    d0
                }
            };
            if (c.zombie_damage_mult - 1.0).abs() > 0.001 || d0 != orig {
                if write_f32(o, "MeleeDamage", orig * c.zombie_damage_mult) {
                    ilog!("golpe do {}: dano {} -> {} (x{})", label, orig, orig * c.zombie_damage_mult, c.zombie_damage_mult);
                }
            }
        }
    }
    st.melee_trigger = trigger;
    ilog!("alcance de ataque usado = {:.0}cm, duracao do golpe = {:.2}s", st.melee_trigger, st.melee_len);
}

// =============================================================================================
// the game's AI controller / taking over a zombie
// =============================================================================================

unsafe fn read_brain(ctrl: *mut UObject) -> *mut UObject {
    if ctrl.is_null() {
        return core::ptr::null_mut();
    }
    read_ptr(ctrl, "BrainComponent")
}

unsafe fn is_running(brain: *mut UObject) -> Option<bool> {
    if brain.is_null() {
        return None;
    }
    call_bool(brain, "IsRunning")
}

/// A zombie spawned with SpawnActor can be born WITHOUT a controller (no AI => it neither walks nor falls).
unsafe fn ensure_controller(st: &mut State, a: *mut AActor) -> bool {
    let c = cfg();
    if !c.fix_controller {
        return true;
    }
    let verbose = st.spawn_logs < 4;
    let mut ctrl = controller_of(a);
    let had = !ctrl.is_null();
    if !had {
        (*a).uobject.CallFunction("SpawnDefaultController", core::ptr::null_mut::<u8>());
        ctrl = controller_of(a);
    }
    if verbose {
        dlog!(
            "controlador: ja_tinha={} resultado={} autoridade_zumbi={}",
            had,
            if ctrl.is_null() { String::from("NENHUM") } else { class_name_of(ctrl) },
            has_authority(a as *mut UObject)
        );
    }
    !ctrl.is_null()
}

unsafe fn set_focus(ctrl: *mut UObject, target: *mut AActor) {
    if ctrl.is_null() || target.is_null() {
        return;
    }
    if let Some(mut f) = FnCall::new(ctrl, "K2_SetFocus") {
        f.ptr("NewFocus", target as usize);
        f.call();
    }
}

/// 0 = failed, 1 = ok, 2 = pending (the game has not switched yet; checked later)
/// SpawnActor with every byte of the parameters defined.
///
/// UE 4.27 keeps two things after `OverrideLevel`: one byte with the collision handling and another with the
/// bits `bRemoteOwned`, `bNoFail`, `bDeferConstruction`. BrickRust declares only the first (`flags`), so the
/// second was struct padding with whatever was on the stack: random zombies came out "remotely owned" (no
/// authority, never move, invisible to clients) or not fully constructed. Zeroed memory fixes both.
unsafe fn spawn_actor(class: *mut UClass, loc: &FVector, rot: &FRotator, collision: u8) -> *mut AActor {
    let mut memory = [0u64; 16]; // larger than the struct, 8-byte aligned
    let params = memory.as_mut_ptr() as *mut FActorSpawnParameters;
    core::ptr::addr_of_mut!((*params).flags).write(collision);
    GWorld().SpawnActor(class, loc, rot, params)
}

unsafe fn swap_controller(z: &mut Z, target: *mut AActor, now: f32) -> u8 {
    let Some(cls) = TOOLS.plain_ai.filter(|h| obj_valid(h.ptr, h.idx)) else { return 0 };
    let a = z.ptr as *mut AActor;
    let old = controller_of(a);
    let loc = FVector::default();
    let rot = FRotator::default();
    let newc = spawn_actor(cls.ptr as *mut UClass, &loc, &rot, 1); // AlwaysSpawn
    if newc.is_null() {
        ilog!("zumbi #{}: nao consegui criar o AIController simples", z.id);
        return 0;
    }
    let nu = newc as *mut UObject;
    if !has_authority(nu) {
        ilog!("zumbi #{}: AIController nasceu sem autoridade; descartado", z.id);
        destroy_actor(&handle_of(nu));
        return 0;
    }
    let Some(mut p) = FnCall::new(nu, "Possess") else {
        ilog!("zumbi #{}: AIController sem funcao Possess", z.id);
        destroy_actor(&handle_of(nu));
        return 0;
    };
    p.ptr("InPawn", a as usize);
    // release the pawn from the game's controller before the new one takes it
    if !old.is_null() && has_function(old, "UnPossess") {
        (*old).CallFunction("UnPossess", core::ptr::null_mut::<u8>());
    }
    p.call();
    if controller_of(a) as usize == nu as usize {
        finish_swap(z, nu, old, target);
        return 1;
    }
    // Possess may be applied a little later: do not destroy the new one now, check during maintenance
    z.swap_new = nu as usize;
    z.swap_new_idx = (*nu).internal_index;
    z.swap_old = old as usize;
    z.swap_old_idx = if old.is_null() { -1 } else { (*old).internal_index };
    z.swap_deadline = now + 0.7;
    2
}

unsafe fn finish_swap(z: &mut Z, nu: *mut UObject, old: *mut UObject, target: *mut AActor) {
    if !old.is_null() && old != nu && obj_valid(old as usize, (*old).internal_index) {
        (*old).CallFunction("K2_DestroyActor", core::ptr::null_mut::<u8>());
    }
    z.ctrl = nu as usize;
    z.ctrl_idx = (*nu).internal_index;
    z.own = true;
    z.swapped = true;
    z.swap_new = 0;
    set_focus(nu, target);
}

/// StopLogic alone often does not stick (the tree reports running again): also stop the component's tick.
unsafe fn freeze_brain(brain: *mut UObject) {
    if !brain.is_null() && has_function(brain, "SetComponentTickEnabled") {
        let mut p = RawParams::new(); // bEnabled = false
        (*brain).CallFunction("SetComponentTickEnabled", &mut p as *mut RawParams);
    }
}

/// Plan B: the game's controller stays, but its behavior tree is stopped (StopLogic).
unsafe fn take_over_stop(st: &State, z: &mut Z, target: *mut AActor) {
    let a = z.ptr as *mut AActor;
    let ctrl = controller_of(a);
    let brain = read_brain(ctrl);
    if brain.is_null() {
        ilog!("zumbi #{} sem BrainComponent (controlador={}); nao deu para desligar a IA do jogo", z.id, class_name_of(ctrl));
        return;
    }
    let before = is_running(brain);
    // The game's controller has bStopAILogicOnUnposses=true and bStartAILogicOnPossess=false:
    // releasing and taking the pawn back cleans up the behavior tree and it does not start again.
    if has_function(ctrl, "UnPossess") {
        if let Some(mut p) = FnCall::new(ctrl, "Possess") {
            p.ptr("InPawn", a as usize);
            (*ctrl).CallFunction("UnPossess", core::ptr::null_mut::<u8>());
            p.call();
            if controller_of(a) != ctrl {
                ilog!("zumbi #{}: o controlador do jogo nao reassumiu o zumbi", z.id);
            }
        }
    }
    let mut how = "nenhuma";
    let mut empty = RawParams::new();
    if has_function(brain, "StopLogic") {
        (*brain).CallFunction("StopLogic", &mut empty as *mut RawParams);
        how = "StopLogic";
    }
    z.own = how != "nenhuma";
    freeze_brain(brain);
    z.ctrl = ctrl as usize;
    z.ctrl_idx = if ctrl.is_null() { -1 } else { (*ctrl).internal_index };
    set_focus(ctrl, target);
    let _ = st;
    ilog!("zumbi #{} assumido (plano B): IA do jogo parada via {} (rodava={:?}, agora={:?})", z.id, how, before, is_running(brain));
}

/// The game's AI does not move the zombie: swaps the controller (or, failing that, stops the tree with StopLogic).
unsafe fn take_over(st: &State, z: &mut Z) {
    let c = cfg();
    z.took = true;
    z.took_at = st.clock;
    let target = st.players.first().map(|p| p.ptr as *mut AActor).unwrap_or(core::ptr::null_mut());
    if c.swap_controller {
        match swap_controller(z, target, st.clock) {
            1 => {
                ilog!("zumbi #{} assumido: controlador trocado por AIController simples (sem arvore de comportamento)", z.id);
                return;
            }
            2 => {
                ilog!("zumbi #{}: Possess ainda nao refletiu; confiro em 0.7s antes de desistir", z.id);
                return;
            }
            _ => {}
        }
    }
    take_over_stop(st, z, target);
}

/// Syncs the controller rotation and focus with the body (the zombie's head/aim follows where it looks).
unsafe fn sync_ctrl(z: &mut Z, clock: f32, yaw_deg: f32, pitch_deg: f32, look: &FVector) {
    if !cfg().face_control || clock < z.ctrl_t {
        return;
    }
    z.ctrl_t = clock + 0.05;
    if z.ctrl == 0 || !obj_valid(z.ctrl, z.ctrl_idx) {
        let found = controller_of(z.ptr as *mut AActor);
        if found.is_null() {
            return;
        }
        z.ctrl = found as usize;
        z.ctrl_idx = (*found).internal_index;
    }
    let ctrl = z.ctrl as *mut UObject;
    if let Some(mut f) = FnCall::new(ctrl, "SetControlRotation") {
        f.vec("NewRotation", &FVector { x: pitch_deg, y: yaw_deg, z: 0.0 });
        f.call();
    }
    if let Some(mut f) = FnCall::new(ctrl, "K2_SetFocalPoint") {
        f.vec("FP", look);
        f.call();
    }
}

static mut VIEW_LOGS: u8 = 0;
/// offset of RemoteViewYaw in the zombie (all zombies share the class layout)
static mut VIEW_OFF: Option<(usize, usize)> = None; // (class, offset)

/// `ABaseCharacter::RemoteViewYaw` (replicated, so guests see it too): where the zombie's head points.
unsafe fn set_view_yaw(z: &Z, a: *mut AActor, yaw: f32) {
    if !cfg().face_control {
        return;
    }
    let class = (*(a as *mut UObject)).class_private as usize;
    if VIEW_OFF.map_or(true, |v| v.0 != class) {
        VIEW_OFF = find_prop(a as *mut UObject, "RemoteViewYaw").filter(|p| p.1 == 1).map(|p| (class, p.0));
    }
    if let Some((_, off)) = VIEW_OFF {
        let at = (a as *mut u8).add(off);
        if VIEW_LOGS < 6 && z.attack_ok == 0 {
            VIEW_LOGS += 1;
            ilog!("olhar: zumbi #{} RemoteViewYaw antes={:.0}gr, corpo={:.0}gr", z.id, *at as f32 * 360.0 / 256.0, yaw.rem_euclid(360.0));
        }
        *at = logic::angle_byte(yaw);
    }
}

// =============================================================================================
// movement
// =============================================================================================

unsafe fn set_actor_rotation(a: *mut AActor, pitch: f32, yaw: f32, roll: f32) {
    let mut p = RawParams::new();
    let f = p.buf.as_mut_ptr() as *mut f32;
    f.write(pitch);
    f.add(1).write(yaw);
    f.add(2).write(roll);
    (*a).uobject.CallFunction("K2_SetActorRotation", &mut p as *mut RawParams);
}

unsafe fn set_actor_location(a: *mut AActor, loc: &FVector, sweep: bool) {
    let mut p = RawParams::new();
    let b = p.buf.as_mut_ptr();
    let f = b as *mut f32;
    f.write(loc.x);
    f.add(1).write(loc.y);
    f.add(2).write(loc.z);
    *b.add(12) = sweep as u8;
    (*a).uobject.CallFunction("K2_SetActorLocation", &mut p as *mut RawParams);
}

/// Smoothly turns the zombie toward `target_deg` (degrees).
unsafe fn face_angle(z: &mut Z, a: *mut AActor, target_deg: f32, dt: f32) {
    let c = cfg();
    if !z.yaw_init {
        let mut r = RetVec { value: FVector::default() };
        (*a).uobject.CallFunction("K2_GetActorRotation", &mut r as *mut RetVec);
        z.yaw = r.value.y; // FRotator: x=pitch y=yaw z=roll
        z.yaw_init = true;
    }
    let diff = (target_deg - z.yaw + 540.0).rem_euclid(360.0) - 180.0;
    let step = c.turn_speed * dt.min(0.1);
    if diff.abs() <= step {
        z.yaw = target_deg;
    } else {
        z.yaw += step * diff.signum();
    }
    z.yaw = (z.yaw + 540.0).rem_euclid(360.0) - 180.0;
    set_actor_rotation(a, 0.0, z.yaw, 0.0);
}

/// Tries to re-enable the game's movement physics on a zombie with a broken CMC.
unsafe fn revive_cmc(st: &State, z: &mut Z) {
    let a = z.ptr as *mut AActor;
    let u = a as *mut UObject;
    let cmc = read_ptr(u, "CharacterMovement");
    z.revived = true;
    if cmc.is_null() {
        ilog!("zumbi #{} revive: sem CharacterMovement; indo direto para o movimento proprio", z.id);
        return;
    }
    ilog!("zumbi #{} revive ANTES: {}", z.id, cmc_state(cmc));
    let mut p = RawParams::new();
    if has_function(cmc, "SetActive") {
        p.buf[0] = 1;
        (*cmc).CallFunction("SetActive", &mut p as *mut RawParams);
    }
    let mut p = RawParams::new();
    if has_function(cmc, "SetComponentTickEnabled") {
        p.buf[0] = 1;
        (*cmc).CallFunction("SetComponentTickEnabled", &mut p as *mut RawParams);
    }
    let mut p = RawParams::new();
    if has_function(cmc, "SetMovementMode") {
        p.buf[0] = 3; // MOVE_Falling
        (*cmc).CallFunction("SetMovementMode", &mut p as *mut RawParams);
    }
    ilog!("zumbi #{} revive DEPOIS: {} (clock={:.1})", z.id, cmc_state(cmc), st.clock);
}

unsafe fn enter_kinematic(z: &mut Z) {
    let a = z.ptr as *mut AActor;
    z.kin = true;
    z.vz = 0.0;
    let cmc = read_ptr(a as *mut UObject, "CharacterMovement");
    z.cmc = cmc as usize;
    z.vel_off = find_prop(cmc, "Velocity").filter(|(_, sz)| *sz == 12).map(|(o, _)| o).unwrap_or(0);
    ilog!("zumbi #{} -> movimento proprio (CMC={} velocidade_para_animacao={})", z.id, if cmc.is_null() { "NENHUM" } else { "ok" }, z.vel_off != 0);
}

/// Kinematic movement: only for zombies whose game physics is broken.
unsafe fn kinematic_step(z: &mut Z, dir: (f32, f32), speed: f32, moving: bool, dt: f32) {
    let c = cfg();
    let a = z.ptr as *mut AActor;
    let Some(zp) = get_actor_location(a) else { return };
    let dt = dt.min(0.05);
    z.vz = (z.vz - c.gravity * dt).max(-3000.0);
    let (mx, my) = if moving { (dir.0 * speed * dt, dir.1 * speed * dt) } else { (0.0, 0.0) };
    // two separate sweeps: a single diagonal one stops at the floor and loses the horizontal step
    if moving {
        set_actor_location(a, &FVector { x: zp.x + mx, y: zp.y + my, z: zp.z }, true);
    }
    let Some(mid) = get_actor_location(a) else { return };
    let target = FVector { x: mid.x, y: mid.y, z: mid.z + z.vz * dt };
    set_actor_location(a, &target, true);
    let Some(after) = get_actor_location(a) else { return };
    if z.vz < 0.0 && after.z > target.z + 0.05 {
        z.vz = 0.0;
        z.grounded = true;
    } else if z.vz > 1.0 || after.z < zp.z - 1.0 {
        z.grounded = false;
    }
    if moving {
        let want = (mx * mx + my * my).sqrt();
        if want > 0.0 && dist2(&after, &zp) < want * 0.3 {
            let up = FVector { x: after.x + mx, y: after.y + my, z: after.z + 45.0 };
            set_actor_location(a, &up, true);
        }
    }
    if z.cmc != 0 && z.vel_off != 0 {
        let v = (z.cmc as *mut u8).add(z.vel_off) as *mut f32;
        if moving {
            v.write(dir.0 * speed);
            v.add(1).write(dir.1 * speed);
        } else {
            v.write(0.0);
            v.add(1).write(0.0);
        }
        v.add(2).write(0.0);
    }
}

unsafe fn apply_damage(victim: *mut AActor, causer: *mut AActor, dmg: f32) {
    let Some(h) = TOOLS.gs.filter(|h| obj_valid(h.ptr, h.idx)) else { return };
    if let Some(mut c) = FnCall::new(h.ptr as *mut UObject, "ApplyDamage") {
        c.ptr("DamagedActor", victim as usize);
        c.put("BaseDamage", 4, &dmg.to_ne_bytes());
        c.ptr("DamageCauser", causer as usize);
        c.call();
    }
}

// =============================================================================================
// players and targeting
// =============================================================================================

unsafe fn is_dead_actor(p: *mut AActor) -> bool {
    call_bool(p as *mut UObject, "IsDead") == Some(true)
}

/// Lists the pawns of ALL players (includes connected friends when we are the host).
/// GetNumPlayerControllers does not exist in this game version: iterates GetPlayerPawn(0..7).
unsafe fn refresh_players(st: &mut State, pc: *mut UObject, local: *mut AActor) {
    let mut list: Vec<Handle> = Vec::new();
    if let Some(gs) = TOOLS.gs.filter(|h| obj_valid(h.ptr, h.idx)) {
        let gso = gs.ptr as *mut UObject;
        for i in 0..8 {
            let Some(mut c) = FnCall::new(gso, "GetPlayerPawn") else { break };
            c.ptr("WorldContextObject", pc as usize);
            c.i32_("PlayerIndex", i);
            c.call();
            let p = c.ret_ptr();
            if p > 0x10000 {
                let o = p as *mut UObject;
                if !(*o).class_private.is_null() && !list.iter().any(|h| h.ptr == p) {
                    list.push(handle_of(o));
                }
            }
        }
    }
    if list.is_empty() && !local.is_null() {
        list.push(handle_of(local as *mut UObject));
    }
    let old = core::mem::take(&mut st.players);
    for h in list {
        if is_dead_actor(h.ptr as *mut AActor) {
            continue;
        }
        let prev = old.iter().find(|p| p.ptr == h.ptr).copied();
        let pos = get_actor_location(h.ptr as *mut AActor).or(prev.map(|p| p.pos)).unwrap_or_default();
        let veh = is_vehicle_actor(h.ptr);
        match st.known_players.iter().position(|(p, _)| *p == h.ptr) {
            None => {
                ilog!(
                    "jogador na lista: pawn={} ({:#x}) veiculo={} pos=({:.0},{:.0},{:.0}) | total de jogadores agora={}",
                    class_name_of(h.ptr as *mut UObject),
                    h.ptr,
                    veh,
                    pos.x,
                    pos.y,
                    pos.z,
                    st.players.len() + 1
                );
                if st.known_players.len() > 64 {
                    st.known_players.clear();
                }
                st.known_players.push((h.ptr, veh));
                if veh {
                    note_vehicle(h.ptr, "pawn do jogador e um veiculo (dirigindo)");
                }
            }
            Some(_) => {}
        }
        st.players.push(Player {
            ptr: h.ptr,
            idx: h.idx,
            pos,
            vx: prev.map(|p| p.vx).unwrap_or(0.0),
            vy: prev.map(|p| p.vy).unwrap_or(0.0),
            speed: prev.map(|p| p.speed).unwrap_or(0.0),
            veh,
        });
    }
}

/// Player position and (smoothed) velocity, every frame.
unsafe fn update_player_motion(st: &mut State, dt: f32) {
    for p in st.players.iter_mut() {
        if !obj_valid(p.ptr, p.idx) {
            continue;
        }
        if let Some(v) = get_actor_location(p.ptr as *mut AActor) {
            if dt > 0.0001 {
                let (rx, ry) = ((v.x - p.pos.x) / dt, (v.y - p.pos.y) / dt);
                if (rx * rx + ry * ry).sqrt() < 9000.0 {
                    // ignore teleports; exponential filter (~0.35 s)
                    let a = 1.0 - (-dt / 0.35).exp();
                    p.vx += (rx - p.vx) * a;
                    p.vy += (ry - p.vy) * a;
                }
            }
            p.pos = v;
            p.speed = (p.vx * p.vx + p.vy * p.vy).sqrt();
        }
    }
}

/// Target: nearest player, keeping the current one unless another is `hysteresis`x closer.
fn pick_target(players: &[Player], z: &Z, zp: &FVector, hyst: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    let mut cur: Option<(usize, f32)> = None;
    for (i, p) in players.iter().enumerate() {
        let dz = (p.pos.z - zp.z).abs();
        let d = dist2(&p.pos, zp) + dz * 0.5;
        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
            best = Some((i, d));
        }
        if p.ptr == z.target {
            cur = Some((i, d));
        }
    }
    match (best, cur) {
        (Some((bi, bd)), Some((ci, cd))) => Some(if cd <= bd * hyst { ci } else { bi }),
        (Some((bi, _)), None) => Some(bi),
        _ => None,
    }
}

// =============================================================================================
// spawning
// =============================================================================================

unsafe fn spawn_one(st: &mut State, boss: bool) -> bool {
    const HALF_Z: f32 = 90.0;
    let c = cfg();
    let class_src = if boss { st.boss_class } else { st.class };
    if !h_valid(&class_src) || st.players.is_empty() {
        return false;
    }
    let class = class_src.unwrap().ptr as *mut UClass;
    let pl = st.players[(rand01() * st.players.len() as f32) as usize % st.players.len()];
    let wc = pl.ptr as *mut UObject;
    // zombies that were left behind reappear ahead of the player (far away and to the sides)
    let use_ahead = !boss && c.spawn_ahead && (st.requeued > 0 || c.spawn_ahead_all) && pl.speed >= c.spawn_ahead_min_speed;
    let mut spot: Option<(FVector, f32, bool)> = None;
    let mut ahead_info = (0.0f32, 0.0f32, 0.0f32);
    for attempt in 0..8 {
        let (x, y, r);
        if use_ahead {
            let heading = pl.vy.atan2(pl.vx);
            let phi = (c.spawn_side_min_deg + (c.spawn_side_max_deg - c.spawn_side_min_deg) * rand01()).to_radians();
            let side = if rand01() < 0.5 { 1.0f32 } else { -1.0 };
            let lead = pl.speed * c.spawn_lead_time;
            let max_r = 0.85 * (c.despawn_distance + lead);
            let base = c.min_radius * 0.6 + (c.max_radius * 0.9 - c.min_radius * 0.6) * rand01();
            let mut f = lead + base;
            let mut rr = f / phi.cos();
            if rr > max_r {
                rr = max_r;
                f = rr * phi.cos();
            }
            let l = f * phi.tan();
            let (fx, fy) = (heading.cos(), heading.sin());
            let (rx, ry) = (heading.sin(), -heading.cos());
            x = pl.pos.x + fx * f + rx * l * side;
            y = pl.pos.y + fy * f + ry * l * side;
            r = rr;
            ahead_info = (f, l * side, phi.to_degrees());
        } else {
            let ang = rand01() * 2.0 * PI;
            r = c.min_radius + (c.max_radius - c.min_radius) * rand01();
            x = pl.pos.x + r * ang.cos();
            y = pl.pos.y + r * ang.sin();
        }
        if physics::spawn_blocked(x, y) {
            continue;
        }
        // the point was chosen around one player: it must not be on top of another one
        if st.players.iter().any(|p| ((p.pos.x - x).powi(2) + (p.pos.y - y).powi(2)).sqrt() < c.min_radius * 0.6) {
            continue;
        }
        if c.ground_spawn && TOOLS.trace_ok {
            let far = r > 4000.0;
            let (ztop, zbot) = (pl.pos.z + if far { 600.0 } else { 220.0 }, pl.pos.z - if far { 2500.0 } else { 700.0 });
            if let Some(g) = find_ground(wc, x, y, ztop, zbot) {
                // first tries: same level as the player (not on a roof or down a pit)
                if attempt < 5 && (g - (pl.pos.z - HALF_Z)).abs() > 350.0 {
                    continue;
                }
                // clearance for the capsule (free height)
                let head = trace(wc, &FVector { x, y, z: g + 40.0 }, &FVector { x, y, z: g + 190.0 });
                if !head {
                    spot = Some((FVector { x, y, z: g + 92.0 }, r, true));
                    break;
                }
            }
        } else {
            spot = Some((FVector { x, y, z: pl.pos.z + c.spawn_z_offset }, r, false));
            break;
        }
    }
    let Some((loc, r, grounded)) = spot else {
        if st.spawn_logs < 12 {
            dlog!("spawn: nao achei chao livre em 8 tentativas; tento de novo no proximo intervalo");
            st.spawn_logs += 1;
        }
        return false;
    };
    let yaw = (pl.pos.y - loc.y).atan2(pl.pos.x - loc.x).to_degrees();
    let rot = FRotator { pitch: 0.0, yaw, roll: 0.0 };
    let a = spawn_actor(class, &loc, &rot, 2); // AdjustIfPossibleButAlwaysSpawn
    if a.is_null() {
        dlog!("SpawnActor devolveu null (local bloqueado?)");
        return false;
    }
    // a zombie without authority is a broken one (only the host sees it and it never acts): never keep it
    if !has_authority(a as *mut UObject) {
        ilog!("zumbi nasceu sem autoridade; descartado, tento de novo no proximo intervalo");
        destroy_actor(&handle_of(a as *mut UObject));
        return false;
    }
    let ok = ensure_controller(st, a);
    if !ok {
        let h = handle_of(a as *mut UObject);
        destroy_actor(&h);
        st.ctrl_fails += 1;
        if st.ctrl_fails == 3 {
            ilog!("3 zumbis sem controlador seguidos; pausando o spawn por 10s");
        }
        if st.ctrl_fails >= 3 {
            st.spawn_timer = 10.0;
        }
        return false;
    }
    st.ctrl_fails = 0;
    if c.speed_multiplier != 1.0 {
        (*a).CustomTimeDilation = c.speed_multiplier.to_bits();
    }
    let id = st.next_id;
    st.next_id += 1;
    let mut z = Z {
        ptr: a as usize,
        idx: (*a).uobject.internal_index,
        id,
        born: st.clock,
        boss,
        last_pos: loc,
        stuck: 0,
        forced: false,
        forced_at: 0.0,
        fstuck: 0,
        revived: false,
        kin: false,
        took: false,
        own: false,
        swapped: false,
        took_at: 0.0,
        brain_rechecked: false,
        ctrl: 0,
        ctrl_idx: -1,
        vz: 0.0,
        grounded: false,
        cmc: 0,
        vel_off: 0,
        yaw,
        yaw_init: true,
        last_attack: -100.0,
        attack_until: 0.0,
        attack_ok: 0,
        attack_fail: 0,
        speed_mult: 1.0 - c.speed_variation * rand01(),
        flank: (rand01() - 0.5) * 2.0,
        target: pl.ptr,
        steer_ang: yaw.to_radians(),
        steer_init: true,
        plan_ang: yaw.to_radians(),
        plan_jump: false,
        next_plan: 0.0,
        commit_off: 0.0,
        commit_until: 0.0,
        last_jump: -10.0,
        avoid_dir: 1.0,
        prog_pos: loc,
        sidestep_fail: 0,
        ctrl_t: 0.0,
        swap_new: 0,
        swap_new_idx: -1,
        swap_old: 0,
        swap_old_idx: -1,
        swap_deadline: 0.0,
        aim_actor: 0,
        aim_idx: -1,
        aim_dist: f32::MAX,
        aim_hit: FVector::default(),
        aim_comp: 0,
        blk_veh: 0,
        blk_idx: -1,
        blk_seen: -100.0,
        best_d: f32::MAX,
        best_t: st.clock,
        breach_until: 0.0,
        last_push: -10.0,
        snap: 0,
        dead: false,
        variant: 0,
        emerge_t: 0.0,
        emerge_dur: 0.0,
        fx_t: 0.0,
        mesh_base: FVector::default(),
        mesh_rot: FVector::default(),
        walk: 0.0,
        knock_t: 0.0,
        knock: (0.0, 0.0),
        hit_cd: 0.0,
        idle_t: 0.0,
        act_t: 0.0,
        act_ok: 0,
        idle_pos: FVector::default(),
        x: Default::default(),
    };
    if c.walk_speed > 0.0 {
        let cmc = read_ptr(a as *mut UObject, "CharacterMovement");
        if !cmc.is_null() {
            write_f32(cmc, "MaxWalkSpeed", c.walk_speed * (0.9 + 0.2 * rand01()));
        }
    }
    // map without a navmesh: the game's pathing AI will never move the zombie => take over right away
    if c.ai_takeover && c.takeover_immediate && st.navmesh == Some(false) {
        take_over(st, &mut z);
    }
    horde::on_spawn(st, &mut z, loc, grounded);
    if use_ahead {
        st.ahead_spawns += 1;
        if st.requeued > 0 {
            st.requeued -= 1;
        }
        if st.ahead_spawns <= 12 {
            ilog!(
                "spawn A FRENTE: zumbi #{} | jogador {:.0}cm/s rumo={:.0}gr | frente={:.0}cm lado={:.0}cm angulo={:.0}gr dist={:.0}cm | restam reaparecer={}",
                id,
                pl.speed,
                pl.vy.atan2(pl.vx).to_degrees(),
                ahead_info.0,
                ahead_info.1,
                ahead_info.2,
                r,
                st.requeued
            );
        }
    } else if st.spawn_logs < 8 {
        st.spawn_logs += 1;
        dlog!(
            "zumbi #{} spawnado ({}) em ({:.0},{:.0},{:.0}) a {:.0}cm do jogador, chao={} ",
            id,
            if boss { "CHEFE" } else { "normal" },
            loc.x,
            loc.y,
            loc.z,
            r,
            grounded
        );
    }
    st.zombies.push(z);
    true
}

// =============================================================================================
// per-frame AI
// =============================================================================================

fn controlled(c: &Config, z: &Z) -> bool {
    !z.dead && (c.chase_mode == 2 || c.chase_mode == 3 || z.forced || z.kin || z.own)
}

static mut HIT_CLASSES: Vec<String> = Vec::new();

/// diagnostics: records (once per class) what the rays hit
unsafe fn note_hit_class(actor: usize, ctx: &str) {
    if actor < 0x10000 || HIT_CLASSES.len() >= 30 {
        return;
    }
    let name = class_name_of(actor as *mut UObject);
    if !HIT_CLASSES.contains(&name) {
        ilog!("raio acertou objeto da classe {} (contexto: {}) veiculo={}", name, ctx, is_vehicle_actor(actor));
        HIT_CLASSES.push(name);
    }
}

fn inside_box(p: &FVector, b: &Option<(FVector, FVector)>) -> bool {
    match b {
        Some((o, e)) => (p.x - o.x).abs() <= e.x + 90.0 && (p.y - o.y).abs() <= e.y + 90.0 && (p.z - o.z).abs() <= e.z + 90.0,
        None => false,
    }
}

/// Starts breaking a vehicle that blocks the way (the zombie turns to it and hits it).
unsafe fn start_breach(z: &mut Z, clock: f32) {
    z.aim_actor = z.blk_veh;
    z.aim_idx = z.blk_idx;
    z.aim_dist = f32::MAX;
    z.aim_comp = 0;
    z.breach_until = clock + 8.0;
    z.commit_until = 0.0;
}

/// picks the walking direction using rays: straight if clear; otherwise goes around (and commits to one side).
/// Returns true if it decided to break a vehicle that blocks the way.
unsafe fn plan_steer(z: &mut Z, zp: &FVector, goal: &FVector, d: f32, clock: f32, aim_box: Option<(FVector, FVector)>) -> bool {
    let c = cfg();
    let mut base = (goal.y - zp.y).atan2(goal.x - zp.x);
    base += c.flank_amount * z.flank * ((d - 500.0) / 1500.0).clamp(0.0, 1.0);
    z.plan_jump = false;
    if !c.obstacle_avoid || !TOOLS.trace_ok {
        z.plan_ang = base;
        z.commit_until = 0.0;
        z.aim_dist = f32::MAX;
        return false;
    }
    let wc = z.ptr as *mut UObject;
    let chest = FVector { x: zp.x, y: zp.y, z: zp.z + 20.0 };

    if z.aim_actor != 0 {
        // the target is a vehicle: the ray to its center tells where the surface is
        match trace_hit(wc, &chest, goal) {
            Some((true, Some(h))) if h.actor == z.aim_actor || inside_box(&h.loc, &aim_box) => {
                note_hit_class(h.actor, "superficie do veiculo alvo");
                z.aim_dist = h.dist;
                z.aim_hit = h.loc;
                z.aim_comp = h.comp;
                z.plan_ang = base;
                z.commit_until = 0.0;
                return false;
            }
            Some((true, _)) => {
                z.aim_dist = f32::MAX; // something else is in the way: go around
            }
            _ => {
                // the ray did not see the vehicle (collision on another channel?): use the bounding box as an approximation
                if let Some((o, e)) = aim_box {
                    let np = FVector {
                        x: zp.x.clamp(o.x - e.x, o.x + e.x),
                        y: zp.y.clamp(o.y - e.y, o.y + e.y),
                        z: zp.z.clamp(o.z - e.z, o.z + e.z),
                    };
                    let hd = ((np.x - zp.x).powi(2) + (np.y - zp.y).powi(2) + (np.z - zp.z).powi(2)).sqrt();
                    z.aim_dist = if hd <= 900.0 { hd } else { f32::MAX };
                    z.aim_hit = np;
                    z.aim_comp = 0;
                } else if d <= 300.0 {
                    z.aim_dist = d;
                    z.aim_hit = *goal;
                } else {
                    z.aim_dist = f32::MAX;
                }
            }
        }
    } else if d <= 260.0 {
        // close to the target and NO wall in between: go straight (the player does not count as a wall)
        let (dx, dy) = (base.cos(), base.sin());
        let to = FVector { x: zp.x + dx * (d - 60.0).max(10.0), y: zp.y + dy * (d - 60.0).max(10.0), z: zp.z + 20.0 };
        if !trace(wc, &chest, &to) {
            z.plan_ang = base;
            z.commit_until = 0.0;
            return false;
        }
    }
    let len = c.trace_length.min((d - 60.0).max(120.0)).max(120.0);
    // 1) committed to one side: keep going until the timer ends while it stays clear
    if z.commit_until > clock {
        let ang = base + z.commit_off;
        let p = probe(wc, zp, ang, len, c.cliff_avoid);
        if !p.mid && !p.cliff {
            z.plan_ang = ang;
            z.plan_jump = p.low;
            return false;
        }
    }
    // 2) is the direct line clear? (keeps the hit object: if it is a vehicle, remember it)
    let (p0, h0) = probe_v(wc, zp, base, len, c.cliff_avoid, c.vehicle_attack);
    if p0.mid && c.vehicle_attack {
        if let Some(h) = h0 {
            note_hit_class(h.actor, "parede/obstaculo no caminho");
            if h.actor != 0 && h.actor != z.aim_actor && is_vehicle_actor(h.actor) {
                z.blk_veh = h.actor;
                z.blk_idx = (*(h.actor as *mut UObject)).internal_index;
                z.blk_seen = clock;
            }
        }
    }
    if !p0.mid && !p0.cliff {
        z.plan_ang = base;
        z.plan_jump = p0.low;
        z.commit_until = 0.0;
        return false;
    }
    // 3) go around: look for the smallest clear detour on both sides
    let steps = [0.35f32, 0.7, 1.05, 1.45, 1.95];
    let mut found: [Option<f32>; 2] = [None, None]; // [left, right]
    for (si, sign) in [1.0f32, -1.0].iter().enumerate() {
        for k in steps.iter() {
            let p = probe(wc, zp, base + sign * k, len, c.cliff_avoid);
            if !p.mid && !p.cliff {
                found[si] = Some(sign * k);
                break;
            }
        }
    }
    let off = match (found[0], found[1]) {
        (Some(l), Some(r)) => {
            if z.commit_off.signum() == l.signum() && z.commit_off != 0.0 {
                l
            } else if z.commit_off.signum() == r.signum() && z.commit_off != 0.0 {
                r
            } else if l.abs() < r.abs() - 0.01 {
                l
            } else if r.abs() < l.abs() - 0.01 {
                r
            } else if rand01() < 0.5 {
                l
            } else {
                r
            }
        }
        (Some(l), None) => l,
        (None, Some(r)) => r,
        (None, None) => {
            // no way through: if the blocker is a vehicle, break it; otherwise turn around for a while
            if c.vehicle_attack && z.aim_actor == 0 && z.blk_seen > clock - 0.8 && z.blk_veh != 0 && obj_valid(z.blk_veh, z.blk_idx) {
                start_breach(z, clock);
                return true;
            }
            let s = if rand01() < 0.5 { 1.0 } else { -1.0 };
            s * 1.9
        }
    };
    z.commit_off = off;
    z.commit_until = clock + 1.1;
    z.plan_ang = base + off;
    false
}

unsafe fn drive_zombies(st: &mut State, dt: f32) {
    let c = cfg();
    let clock = st.clock;
    let atk = st.attack_fn;
    if st.players.is_empty() {
        return;
    }
    st.prog_timer += dt;
    let prog_check = st.prog_timer >= 0.5;
    if prog_check {
        st.prog_timer = 0.0;
    }

    let n = st.zombies.len();
    let mut locs: Vec<Option<FVector>> = Vec::with_capacity(n);
    for z in st.zombies.iter() {
        locs.push(if controlled(c, z) && obj_valid(z.ptr, z.idx) && z.emerge_dur <= 0.0 && z.knock_t <= 0.0 && !is_down(z.ptr as *mut UObject) { get_actor_location(z.ptr as *mut AActor) } else { None });
    }

    for i in 0..n {
        let Some(zp) = locs[i] else { continue };
        // ---- target: nearest player (with hysteresis) ----
        let ti = match pick_target(&st.players, &st.zombies[i], &zp, c.target_hysteresis) {
            Some(t) => t,
            None => continue, // no living player: stand still
        };
        let tgt = st.players[ti];
        let z = &mut st.zombies[i];
        // did the last swing really hurt? if the game did not apply it, the mod does
        if let Some((at, who, widx, before)) = z.x.swing {
            if clock >= at {
                z.x.swing = None;
                // an old swing (the zombie was knocked down in the middle of it) must not hurt later
                let still_there = clock - at < 0.5 && who == tgt.ptr && !tgt.veh && obj_valid(who, widx);
                let (dx, dy) = (tgt.pos.x - zp.x, tgt.pos.y - zp.y);
                let near = (dx * dx + dy * dy).sqrt() <= st.melee_trigger + 30.0 && (tgt.pos.z - zp.z).abs() <= c.attack_height;
                if still_there && near && ang_diff(dy.atan2(dx), z.yaw.to_radians()).abs().to_degrees() <= 70.0 {
                    let o = who as *mut UObject;
                    if let Some(now) = call_f32(o, "GetHealth") {
                        if now > 0.0 && now >= before - 0.005 {
                            let amount = st.melee_damage * c.zombie_damage_mult * horde::VARIANTS[z.variant].damage;
                            apply_damage(who as *mut AActor, z.ptr as *mut AActor, amount);
                            st.fallback_hits += 1;
                            if st.fallback_hits <= 10 {
                                ilog!("DANO zumbi #{}: o golpe do jogo nao tirou vida ({:.3}); mod aplicou {:.2} -> vida {:?}", z.id, before, amount, call_f32(o, "GetHealth"));
                            }
                        }
                    }
                }
            }
        }
        if z.target != tgt.ptr {
            if z.target != 0 {
                st.target_switches += 1;
            }
            z.target = tgt.ptr;
            if z.ctrl != 0 && obj_valid(z.ctrl, z.ctrl_idx) {
                set_focus(z.ctrl as *mut UObject, tgt.ptr as *mut AActor);
            }
        }
        let a = z.ptr as *mut AActor;

        // the player got in or out of a vehicle (or the target changed): forget everything about the old goal
        if z.x.goal_key != (tgt.ptr, tgt.veh) {
            if z.x.goal_key.0 != 0 {
                z.aim_actor = 0;
                z.aim_comp = 0;
                z.aim_dist = f32::MAX;
                z.breach_until = 0.0;
                z.blk_veh = 0;
                z.blk_seen = -100.0;
                z.best_d = f32::MAX;
                z.best_t = clock;
                z.commit_until = 0.0;
                z.commit_off = 0.0;
                z.next_plan = 0.0;
                z.stuck = 0;
            }
            z.x.goal_key = (tgt.ptr, tgt.veh);
        }

        // ---- effective target: vehicle (occupied by the player / blocking the way) or the player itself ----
        if z.breach_until > 0.0 && !z.x.breach_forced && z.aim_actor != 0 && z.aim_actor != tgt.ptr && obj_valid(z.aim_actor, z.aim_idx) {
            if let Some((o, e)) = veh_info(&mut st.vehicles, clock, z.aim_actor, z.aim_idx) {
                if logic::box_dist((tgt.pos.x, tgt.pos.y), (o.x, o.y), (e.x, e.y)) > 700.0 {
                    z.breach_until = clock;
                }
            }
        }
        if z.breach_until > 0.0 && clock >= z.breach_until {
            z.breach_until = 0.0;
            z.best_t = clock;
            z.best_d = f32::MAX;
            if z.aim_actor != tgt.ptr {
                z.aim_actor = 0;
                z.aim_comp = 0;
            }
        }
        if c.vehicle_attack {
            if tgt.veh && z.breach_until <= 0.0 && z.aim_actor != tgt.ptr {
                z.aim_actor = tgt.ptr;
                z.aim_idx = tgt.idx;
                z.aim_dist = f32::MAX;
                z.aim_comp = 0;
            } else if !tgt.veh && z.breach_until <= 0.0 && z.aim_actor != 0 {
                z.aim_actor = 0;
                z.aim_comp = 0;
            }
        } else {
            z.aim_actor = 0;
        }
        if z.aim_actor != 0 && !obj_valid(z.aim_actor, z.aim_idx) {
            z.aim_actor = 0;
            z.aim_comp = 0;
            z.breach_until = 0.0;
        }
        let mut goal = tgt.pos;
        let mut goal_is_veh = false;
        let mut aim_box: Option<(FVector, FVector)> = None;
        if z.aim_actor != 0 {
            match veh_info(&mut st.vehicles, clock, z.aim_actor, z.aim_idx) {
                Some((o, e)) => {
                    goal = o;
                    goal_is_veh = true;
                    aim_box = Some((o, e));
                }
                None => {
                    z.aim_actor = 0;
                    z.breach_until = 0.0;
                }
            }
        }
        let (dx, dy) = (goal.x - zp.x, goal.y - zp.y);
        let d = (dx * dx + dy * dy).sqrt();
        let bearing = dy.atan2(dx);
        let use_kin = c.chase_mode == 3 || z.kin;

        // ---- direction planning (rays) at ~trace_hz ----
        if clock >= z.next_plan {
            // far zombies think less often: with big hordes the rays were the main cost
            let far = if d > 4000.0 { 3.0 } else if d > 2000.0 { 2.0 } else { 1.0 };
            z.next_plan = clock + far / c.trace_hz + rand01() * 0.03;
            let mut walk_to = goal;
            if c.intercept && !goal_is_veh && !tgt.veh && d > c.face_range {
                let p = logic::lead_point((goal.x, goal.y), (tgt.vx, tgt.vy), d, c.zombie_speed);
                walk_to.x = p.0;
                walk_to.y = p.1;
            }
            if c.intercept && goal_is_veh && tgt.veh && z.aim_actor == tgt.ptr && d > 700.0 {
                let p = logic::lead_point((goal.x, goal.y), (tgt.vx, tgt.vy), d, c.zombie_speed);
                walk_to.x = p.0;
                walk_to.y = p.1;
            }
            // a car seen in the way a moment ago: head for the corner that leads around it
            let mut around = None;
            if !goal_is_veh && z.breach_until <= 0.0 && z.blk_seen > clock - 1.5 && z.blk_veh != 0 && obj_valid(z.blk_veh, z.blk_idx) {
                if let Some((o, e)) = veh_info(&mut st.vehicles, clock, z.blk_veh, z.blk_idx) {
                    around = logic::box_detour((zp.x, zp.y), (goal.x, goal.y), (o.x, o.y), (e.x, e.y));
                }
            }
            let breached = if let Some((wx, wy)) = around {
                let ang = (wy - zp.y).atan2(wx - zp.x);
                let len = ((wx - zp.x).powi(2) + (wy - zp.y).powi(2)).sqrt().min(c.trace_length).max(60.0);
                let pr = probe(a as *mut UObject, &zp, ang, len, c.cliff_avoid);
                if !pr.mid && !pr.cliff {
                    z.plan_ang = ang;
                    z.plan_jump = false;
                    z.commit_until = 0.0;
                    z.blk_seen = z.blk_seen.max(clock - 1.0); // still going around it
                    false
                } else {
                    plan_steer(z, &zp, &walk_to, d, clock, aim_box)
                }
            } else {
                plan_steer(z, &zp, &walk_to, d, clock, aim_box)
            };
            z.x.direct = around.is_none() && !breached && ang_diff(z.plan_ang, (walk_to.y - zp.y).atan2(walk_to.x - zp.x)).abs() < 0.05;
            if breached {
                z.x.breach_forced = true;
                st.breaches += 1;
                if st.breaches <= 20 {
                    ilog!("zumbi #{}: sem passagem; vai QUEBRAR o veiculo {:#x} ({}) que bloqueia o caminho (total={})", z.id, z.blk_veh, class_name_of(z.blk_veh as *mut UObject), st.breaches);
                }
                note_vehicle(z.blk_veh, "bloqueando o caminho de um zumbi");
            }
        }
        if z.x.direct && !goal_is_veh && d <= 1500.0 {
            z.plan_ang = bearing;
        }
        // progress toward the player: a long time without getting closer and blocked by a vehicle => break it
        if d < z.best_d - 120.0 {
            z.best_d = d;
            z.best_t = clock;
        }
        if c.vehicle_attack
            && !goal_is_veh
            && z.breach_until <= 0.0
            && clock - z.best_t > c.vehicle_breach_after
            && z.blk_seen > clock - 1.5
            && z.blk_veh != 0
            && obj_valid(z.blk_veh, z.blk_idx)
            && veh_info(&mut st.vehicles, clock, z.blk_veh, z.blk_idx).map_or(false, |(o, e)| {
                let car = ((o.x, o.y), (e.x, e.y));
                logic::should_breach(
                    logic::box_dist((zp.x, zp.y), car.0, car.1),
                    logic::box_dist((tgt.pos.x, tgt.pos.y), car.0, car.1),
                    clock - z.best_t,
                    c.vehicle_breach_after,
                )
            })
        {
            start_breach(z, clock);
            z.x.breach_forced = false;
            st.breaches += 1;
            if st.breaches <= 20 {
                ilog!(
                    "zumbi #{}: {:.1}s sem chegar mais perto e bloqueado por veiculo {:#x} ({}): vai QUEBRAR (total={})",
                    z.id,
                    c.vehicle_breach_after,
                    z.blk_veh,
                    class_name_of(z.blk_veh as *mut UObject),
                    st.breaches
                );
            }
            note_vehicle(z.blk_veh, "bloqueando o caminho de um zumbi");
        }
        if !z.steer_init {
            z.steer_ang = bearing;
            z.steer_init = true;
        }
        // smoothly turn the walking direction toward the planned one (420 deg/s)
        {
            let diff = ang_diff(z.plan_ang, z.steer_ang);
            let step = 7.3 * dt.min(0.1);
            z.steer_ang = if diff.abs() <= step { z.plan_ang } else { z.steer_ang + step * diff.signum() };
        }

        let aim_known = goal_is_veh && z.aim_dist < 1.0e8;
        let hit_bearing = if aim_known { (z.aim_hit.y - zp.y).atan2(z.aim_hit.x - zp.x) } else { bearing };
        let attacking0 = z.own && z.attack_until > clock;
        let near_veh = goal_is_veh && z.aim_dist <= 350.0;
        // close, attacking, or already walking roughly at the player: look AT the player, not past him
        let at_player = !goal_is_veh && d <= 2500.0 && ang_diff(z.steer_ang, bearing).abs() <= 1.0;
        let face_target = attacking0 || near_veh || at_player || (!goal_is_veh && d <= c.face_range);

        // ---- rotation: face the target; otherwise face where it walks ----
        if z.own || use_kin || c.chase_mode == 2 {
            let fb = if face_target { hit_bearing } else { z.steer_ang };
            face_angle(z, a, fb.to_degrees(), dt);
            // the head and torso follow the game's view angles, which nothing else updates for zombies
            set_view_yaw(z, a, z.yaw);
            let rise = if face_target { ((goal.z - zp.z) / d.max(100.0)).clamp(-0.8, 0.8) } else { 0.0 };
            let yr = z.yaw.to_radians();
            let look = FVector { x: zp.x + yr.cos() * 1000.0, y: zp.y + yr.sin() * 1000.0, z: zp.z + 60.0 + rise * 1000.0 };
            let yaw = z.yaw;
            sync_ctrl(z, clock, yaw, rise.atan().to_degrees(), &look);
            physics::face_check(z, clock);
        }

        // ---- can it hit? vehicle: surface in reach; player: 3D reach, height, facing and no wall ----
        let mut can_hit = false;
        let mut yaw_err = 0.0f32;
        let mut dist_log = 0.0f32;
        let mut dz_log = 0.0f32;
        if goal_is_veh {
            if aim_known && z.aim_dist <= c.vehicle_reach && (z.aim_hit.z - zp.z).abs() <= 160.0 {
                yaw_err = ang_diff(hit_bearing, z.yaw.to_radians()).abs().to_degrees();
                can_hit = yaw_err <= c.attack_face_angle + 15.0;
                dist_log = z.aim_dist;
                dz_log = z.aim_hit.z - zp.z;
            }
        } else {
            let dz = goal.z - zp.z;
            let d3 = (d * d + dz * dz).sqrt();
            let lx = goal.x + tgt.vx * 0.25 - zp.x;
            let ly = goal.y + tgt.vy * 0.25 - zp.y;
            if logic::swing_in_reach(d3, (lx * lx + ly * ly + dz * dz).sqrt(), st.melee_trigger) && dz.abs() <= c.attack_height {
                yaw_err = ang_diff(bearing, z.yaw.to_radians()).abs().to_degrees();
                let los_clear = if c.attack_los && TOOLS.trace_ok {
                    let (ux, uy) = (bearing.cos(), bearing.sin());
                    let from = FVector { x: zp.x, y: zp.y, z: zp.z + 20.0 };
                    let end = FVector { x: zp.x + ux * (d - 55.0).max(5.0), y: zp.y + uy * (d - 55.0).max(5.0), z: goal.z + 20.0 };
                    !trace(a as *mut UObject, &from, &end)
                } else {
                    true
                };
                can_hit = yaw_err <= c.attack_face_angle && los_clear;
                dist_log = d3;
                dz_log = dz;
            }
        }

        // ---- attack ----
        if !can_hit {
            if clock - z.last_attack > c.attack_interval + 0.5 {
                z.x.ready_at = 0.0;
            }
        } else if z.x.ready_at == 0.0 {
            z.x.ready_at = clock + 0.05 + rand01() * 0.3;
        }
        if z.own && can_hit && clock >= z.x.ready_at && clock - z.last_attack >= c.attack_interval {
            let u = a as *mut UObject;
            let busy = call_bool(u, "IsPerformingMeleeAction").unwrap_or(false);
            if !busy {
                z.last_attack = clock;
                let mult = (if goal_is_veh { c.vehicle_damage_mult } else { c.zombie_damage_mult }) * horde::VARIANTS[z.variant].damage;
                let scale_dmg = (mult - c.zombie_damage_mult).abs() > 0.001;
                if scale_dmg {
                    set_melee_mult(&st.melee_cdos, mult);
                }
                let health_before = if goal_is_veh { None } else { call_f32(tgt.ptr as *mut UObject, "GetHealth") };
                let mut ok = true;
                if let Some(f) = atk {
                    ok = call_bool(u, f).unwrap_or(true);
                    // PerformMeleeAction always failing: try the server version of the same swing
                    if !ok && z.attack_fail >= 3 && has_function(u, "ServerPerformMeleeAction") {
                        (*u).CallFunction("ServerPerformMeleeAction", core::ptr::null_mut::<u8>());
                        ok = true;
                        if z.attack_fail == 3 {
                            ilog!("zumbi #{}: PerformMeleeAction devolveu false 3x; usando ServerPerformMeleeAction", z.id);
                        }
                    }
                }
                if scale_dmg {
                    horde::scale_active_actions(u, &st.melee_cdos, mult);
                    set_melee_mult(&st.melee_cdos, c.zombie_damage_mult);
                }
                if ok {
                    z.attack_until = clock + st.melee_len;
                    z.attack_ok += 1;
                    st.attacks_ok += 1;
                    if goal_is_veh {
                        st.veh_swings += 1;
                        push_vehicle(z, clock, (hit_bearing.cos(), hit_bearing.sin()));
                    }
                } else {
                    z.attack_fail += 1;
                    st.attacks_fail += 1;
                    z.last_attack = clock - c.attack_interval + 0.4;
                }
                if st.attacks_ok + st.attacks_fail <= 12 || (goal_is_veh && st.veh_swings <= 12) {
                    ilog!(
                        "ataque: zumbi #{} -> {} em {} (dist={:.0} dz={:.0} erro_de_mira={:.0}gr) resultado={}",
                        z.id,
                        atk.unwrap_or("(so dano proprio)"),
                        if goal_is_veh { "VEICULO" } else { "jogador" },
                        dist_log,
                        dz_log,
                        yaw_err,
                        ok
                    );
                }
                if c.damage_fallback && c.own_damage <= 0.0 && ok {
                    z.x.swing = health_before.map(|h| (clock + 0.55, tgt.ptr, tgt.idx, h));
                }
                if c.own_damage > 0.0 && ok && !goal_is_veh {
                    apply_damage(tgt.ptr as *mut AActor, a, c.own_damage * horde::VARIANTS[z.variant].damage);
                }
            }
        }
        let attacking = z.own && z.attack_until > clock;

        // ---- movement ----
        // keeps walking in while it swings, until it is really next to the target
        let close = c.stop_distance.min(c.attack_close) * horde::VARIANTS[z.variant].scale.max(1.0);
        // being under (or over) the player is not "there": keep moving instead of standing and staring
        let height = if goal_is_veh { 0.0 } else { goal.z - zp.z };
        let at_reach = if goal_is_veh { aim_known && z.aim_dist <= c.vehicle_reach * 0.55 } else { (d < close && height.abs() <= c.attack_height) || d < 1.0 };
        if at_reach || (attacking && !(c.face_control && face_target)) {
            if use_kin {
                kinematic_step(z, (0.0, 0.0), 0.0, false, dt);
            }
            z.prog_pos = zp;
            continue;
        }
        let mut vx = z.steer_ang.cos();
        let mut vy = z.steer_ang.sin();
        if c.smart_steering && c.separation_radius > 1.0 {
            let crowding = d < 350.0 && !goal_is_veh;
            let radius = if crowding { c.separation_radius.min(85.0) } else { c.separation_radius };
            let (fx, fy) = (vx, vy);
            let (mut px, mut py) = (0.0f32, 0.0f32);
            for (j, l) in locs.iter().enumerate() {
                if j == i {
                    continue;
                }
                if let Some(p) = l {
                    let (ox, oy) = (zp.x - p.x, zp.y - p.y);
                    let od = (ox * ox + oy * oy).sqrt();
                    if od > 1.0 && od < radius {
                        let w = (1.0 - od / radius) * 1.2;
                        px += ox / od * w;
                        py += oy / od * w;
                    }
                }
            }
            (vx, vy) = logic::with_separation((fx, fy), (px, py));
        }
        let speed = c.zombie_speed * z.speed_mult * horde::VARIANTS[z.variant].speed;
        if use_kin {
            kinematic_step(z, (vx, vy), speed, true, dt);
        } else if c.chase_mode == 2 || z.forced || z.own {
            let mut p = AddMoveInput { dir: FVector { x: vx, y: vy, z: 0.0 }, scale: (c.chase_scale * z.speed_mult).min(1.0), force: false };
            (*a).uobject.CallFunction("AddMovementInput", &mut p as *mut AddMoveInput);
        }

        // ---- jump: low obstacle ahead (rays) ----
        if c.jump_when_stuck && z.plan_jump && d > 200.0 && !(goal_is_veh && z.aim_dist < 500.0) && clock - z.last_jump > 0.9 {
            z.last_jump = clock;
            if use_kin {
                if z.grounded {
                    z.vz = c.kinematic_jump.max(horde::VARIANTS[z.variant].jump_z);
                    z.grounded = false;
                }
            } else {
                if TOOLS.jump_ok.is_none() {
                    TOOLS.jump_ok = Some(has_function(a as *mut UObject, "Jump"));
                    ilog!("funcao Jump disponivel no zumbi: {:?}", TOOLS.jump_ok);
                }
                if TOOLS.jump_ok == Some(true) {
                    (*a).uobject.CallFunction("Jump", core::ptr::null_mut::<u8>());
                }
            }
        }

        // the player is just above (crate, low roof, truck bed): try to jump up
        if c.jump_when_stuck && !use_kin && z.own && !goal_is_veh && d < 220.0 && height > c.attack_height && height < 400.0 && clock - z.last_jump > 1.5 {
            z.last_jump = clock;
            if has_function(a as *mut UObject, "Jump") {
                (*a).uobject.CallFunction("Jump", core::ptr::null_mut::<u8>());
            }
        }

        // ---- no rays: use progress to sidestep/jump (every 0.5 s) ----
        if prog_check && !(c.obstacle_avoid && TOOLS.trace_ok) {
            let moved = dist2(&zp, &z.prog_pos);
            if moved < 25.0 && d > c.attack_range + 40.0 {
                z.sidestep_fail = z.sidestep_fail.saturating_add(1);
                if z.sidestep_fail == 1 {
                    z.avoid_dir = if rand01() < 0.5 { 1.0 } else { -1.0 };
                    z.commit_off = z.avoid_dir * 1.2;
                    z.commit_until = clock + 0.9;
                } else {
                    if c.jump_when_stuck && d > c.jump_min_distance && !use_kin {
                        (*a).uobject.CallFunction("Jump", core::ptr::null_mut::<u8>());
                    }
                    z.commit_off = -z.commit_off;
                    z.commit_until = clock + 0.9;
                    if z.sidestep_fail >= 4 {
                        z.sidestep_fail = 0;
                    }
                }
            } else {
                z.sidestep_fail = 0;
            }
        }
        if prog_check {
            z.prog_pos = zp;
        }
    }
}

// =============================================================================================
// main logic
// =============================================================================================

unsafe fn player_pos(pc: *mut UObject) -> Option<(*mut AActor, FVector)> {
    let mut pawn = RetPtr { value: core::ptr::null_mut() };
    (*pc).CallFunction("K2_GetPawn", &mut pawn as *mut RetPtr);
    get_actor_location(pawn.value).map(|p| (pawn.value, p))
}

unsafe fn maintenance(st: &mut State) {
    let c = cfg();
    let now = st.clock;
    let old = core::mem::take(&mut st.zombies);
    let mut kept: Vec<Z> = Vec::with_capacity(old.len());
    let mut finished = 0u32;
    let mut requeue = 0u32;
    let mut new_corpses: Vec<(Handle, f32)> = Vec::new();

    for mut z in old.into_iter() {
        if !obj_valid(z.ptr, z.idx) {
            finished += 1;
            continue;
        }
        let a = z.ptr as *mut AActor;
        let u = a as *mut UObject;

        if call_bool(u, "IsDead") == Some(true) {
            finished += 1;
            dlog!("zumbi #{} morreu (onda {}; golpes ok={} falhos={})", z.id, st.wave, z.attack_ok, z.attack_fail);
            new_corpses.push((Handle { ptr: z.ptr, idx: z.idx }, now));
            continue;
        }
        // knocked out zombies held a slot and could keep a wave from ever ending
        if is_down(u) && !panel::FROZEN {
            z.x.downed += 1.0;
            if c.downed_timeout > 0.0 && z.x.downed >= c.downed_timeout {
                destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
                finished += 1;
                dlog!("zumbi #{} nocauteado ha {:.0}s: conta como morte", z.id, z.x.downed);
                continue;
            }
        } else {
            z.x.downed = 0.0;
        }
        let Some(zp) = get_actor_location(a) else {
            kept.push(z);
            continue;
        };
        if panel::FROZEN || z.emerge_dur > 0.0 || z.knock_t > 0.0 || is_down(u) {
            z.stuck = 0;
            z.fstuck = 0;
            z.last_pos = zp;
            kept.push(z);
            continue;
        }
        // nearest player and its distance limit (grows with speed: a fast car leaves zombies behind)
        let (mut d, mut lim) = (f32::MAX, c.despawn_distance);
        for p in st.players.iter() {
            let dd = dist2(&zp, &p.pos);
            if dd < d {
                d = dd;
                lim = c.despawn_distance + p.speed * c.spawn_lead_time;
            }
        }
        if d == f32::MAX {
            d = 0.0;
        }
        if d > lim {
            destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
            if z.boss {
                st.boss_pending = true;
            } else {
                requeue += 1;
            }
            continue;
        }
        // old AND not fighting AND away from everyone: comes back instead of vanishing from the wave
        if c.zombie_lifetime > 0.0 && now - z.born > c.zombie_lifetime && now - z.last_attack > 30.0 && d > c.face_range * 2.0 {
            destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
            if z.boss {
                st.boss_pending = true;
            } else {
                requeue += 1;
            }
            dlog!("zumbi #{} reciclado por tempo de vida (volta a nascer)", z.id);
            continue;
        }

        // swinging does not count as stuck (falling in place does)
        let cmc = read_ptr(u, "CharacterMovement");
        let busy = z.attack_until > now || (z.own && call_bool(u, "IsPerformingMeleeAction") == Some(true));
        let moved = dist2(&zp, &z.last_pos);
        if d > c.stop_distance * 3.0 && moved < 40.0 && !busy {
            z.stuck = z.stuck.saturating_add(1);
        } else if moved >= 40.0 {
            z.stuck = 0;
        }
        z.last_pos = zp;

        // stuck for a long time far from the player: recycle (respawns, ahead if spawn_ahead)
        if c.recycle_stuck > 0.0 && z.stuck as f32 >= c.recycle_stuck && d > c.face_range * 2.0 {
            ilog!("zumbi #{} preso ha {}s a {:.0}cm do jogador: reciclado (volta a nascer)", z.id, z.stuck, d);
            destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
            if z.boss {
                st.boss_pending = true;
            } else {
                requeue += 1;
            }
            st.recycled += 1;
            continue;
        }

        // first try to get loose (sidestep + jump), long before the observer has to remove it
        if z.own && !z.kin && (z.stuck == 3 || z.stuck == 6) {
            z.commit_off = if rand01() < 0.5 { 1.5 } else { -1.5 };
            z.commit_until = now + 1.2;
            z.next_plan = 0.0;
            if c.jump_when_stuck && has_function(u, "Jump") {
                (*a).uobject.CallFunction("Jump", core::ptr::null_mut::<u8>());
            }
        }

        // pending controller swap: Possess may only have taken effect later
        if z.swap_new != 0 && now >= z.swap_deadline {
            let target = st.players.first().map(|p| p.ptr as *mut AActor).unwrap_or(core::ptr::null_mut());
            let cur = controller_of(a);
            if cur as usize == z.swap_new && obj_valid(z.swap_new, z.swap_new_idx) {
                let old_c = if obj_valid(z.swap_old, z.swap_old_idx) { z.swap_old as *mut UObject } else { core::ptr::null_mut() };
                finish_swap(&mut z, cur, old_c, target);
                ilog!("zumbi #{} assumido (Possess refletiu com atraso): controlador trocado", z.id);
            } else {
                ilog!("zumbi #{}: troca de controlador NAO pegou (atual={}); usando StopLogic", z.id, class_name_of(cur));
                destroy_actor(&Handle { ptr: z.swap_new, idx: z.swap_new_idx });
                z.swap_new = 0;
                // give the pawn back to the old controller if it was left without one
                if controller_of(a).is_null() && obj_valid(z.swap_old, z.swap_old_idx) {
                    if let Some(mut p) = FnCall::new(z.swap_old as *mut UObject, "Possess") {
                        p.ptr("InPawn", a as usize);
                        p.call();
                    }
                }
                take_over_stop(st, &mut z, target);
            }
        }

        // 1) the game's AI does not move the zombie: take over
        if (c.chase_mode == 1 || c.chase_mode == 2) && !z.forced && z.stuck >= 2 {
            z.forced = true;
            z.forced_at = now;
            if !z.own {
                ilog!("zumbi #{} parado a {:.0}cm: o mod assume o controle (IA do jogo nao o move)", z.id, d);
            }
        }
        if z.forced && c.ai_takeover && !z.took {
            take_over(st, &mut z);
        }

        // 2) game physics broken (inactive CMC / mode None) => revive and, failing that, own movement
        let cmc_broken = !cmc.is_null()
            && (call_bool(cmc, "IsActive") == Some(false) || read_u8(cmc, "MovementMode") == Some(0))
            || cmc.is_null();
        if z.own && !z.kin && c.chase_mode != 3 && cmc_broken {
            z.fstuck = z.fstuck.saturating_add(1);
            if z.fstuck >= 2 {
                if c.revive_cmc && !z.revived {
                    revive_cmc(st, &mut z);
                    z.fstuck = 0;
                } else {
                    enter_kinematic(&mut z);
                }
            }
        } else if z.own && !z.kin && z.stuck >= 8 && !z.revived {
            // stuck for a long time with no explanation
            ilog!("zumbi #{} parado ha {}s mesmo assumido: tentando reviver a fisica", z.id, z.stuck);
            revive_cmc(st, &mut z);
            z.stuck = 0;
        } else if z.own && !z.kin && z.stuck >= 8 && z.revived {
            enter_kinematic(&mut z);
            z.stuck = 0;
        }

        // 3) old controller kept (StopLogic): check whether the tree came back
        if z.own && !z.swapped && now - z.took_at >= 1.5 && z.ctrl != 0 && obj_valid(z.ctrl, z.ctrl_idx) {
            let ctrl = z.ctrl as *mut UObject;
            let brain = read_brain(ctrl);
            let running = is_running(brain);
            if !z.brain_rechecked {
                z.brain_rechecked = true;
                ilog!("zumbi #{} IA do jogo 1.5s depois do StopLogic: rodando={:?}", z.id, running);
            }
            if running == Some(true) && has_function(brain, "StopLogic") {
                let mut empty = RawParams::new();
                (*brain).CallFunction("StopLogic", &mut empty as *mut RawParams);
                freeze_brain(brain);
            }
            if let Some(t) = st.players.iter().find(|p| p.ptr == z.target) {
                set_focus(ctrl, t.ptr as *mut AActor);
            }
        }

        // 4) diagnostic snapshots of the first zombies
        if c.diag_snapshots && z.id <= 4 {
            let age = now - z.born;
            let want = if age >= 8.0 { 3 } else if age >= 4.0 { 2 } else if age >= 1.0 { 1 } else { 0 };
            while z.snap < want {
                z.snap += 1;
                diag_zombie(st, &z, match z.snap { 1 => "t+1s", 2 => "t+4s", _ => "t+8s" });
            }
        }
        kept.push(z);
    }
    st.zombies = kept;
    st.killed_total += finished;
    // each wave only gets a limited number of respawns, otherwise zombies that keep getting stuck
    // are recycled forever and the wave never ends
    if c.wave_mode {
        let allowed = st.wave_size.saturating_mul(2).saturating_sub(st.wave_requeued);
        if requeue > allowed {
            ilog!("onda {}: limite de reaparecimentos atingido; {} zumbi(s) removido(s) sem voltar", st.wave, requeue - allowed);
            requeue = allowed;
        }
        st.wave_requeued += requeue;
        st.to_spawn += requeue;
    }
    st.requeued += requeue;

    // player health: logs every time it changes (to tune the damage)
    if c.player_log {
        for p in st.players.iter() {
            if let Some(h) = call_f32(p.ptr as *mut UObject, "GetHealth") {
                match st.player_hp.iter_mut().find(|(k, _)| *k == p.ptr) {
                    Some((_, last)) => {
                        if (h - *last).abs() > 0.004 {
                            let near = st.zombies.iter().filter(|z| z.target == p.ptr && z.own).count();
                            ilog!("jogador {:#x}: vida {:.3} -> {:.3} (zumbis atacando: {})", p.ptr, *last, h, near);
                            *last = h;
                        }
                    }
                    None => st.player_hp.push((p.ptr, h)),
                }
            }
        }
    }

    st.corpses.extend(new_corpses);
    if c.corpse_lifetime > 0.0 {
        let life = c.corpse_lifetime;
        let mut rest: Vec<(Handle, f32)> = Vec::new();
        for (h, t) in st.corpses.drain(..) {
            if !obj_valid(h.ptr, h.idx) {
                continue;
            }
            if now - t >= life {
                destroy_actor(&h);
            } else {
                rest.push((h, t));
            }
        }
        st.corpses = rest;
    } else {
        st.corpses.clear();
    }
}

unsafe fn begin_wave(st: &mut State, wave: u32) {
    let c = cfg();
    st.wave = wave;
    st.wave_requeued = 0;
    st.requeued = 0;
    st.wave_size = logic::wave_size(c.wave_start, c.wave_growth, wave, st.players.len() as u32, c.players_scale, c.max_wave_size);
    st.to_spawn = st.wave_size;
    st.boss_tries = 0;
    st.spawn_timer = 0.0;
    st.phase = Phase::Active;
    st.boss_pending = c.boss_every_waves > 0 && wave % c.boss_every_waves == 0;
    ilog!(
        "onda {} comecou ({} zumbis{}) | jogadores={} | mortos ate agora: {} | golpes ok/falhos: {}/{} | golpes em veiculo={} | quebras={} | trocas de alvo: {} | spawns a frente={} | reciclados={}",
        wave,
        if c.wave_mode { st.to_spawn } else { 0 },
        if st.boss_pending { " + chefe" } else { "" },
        st.players.len(),
        st.killed_total,
        st.attacks_ok,
        st.attacks_fail,
        st.veh_swings,
        st.breaches,
        st.target_switches,
        st.ahead_spawns,
        st.recycled
    );
    if wave <= 2 {
        st.navmesh = Some(world_survey(&format!("onda {}", wave)));
    }
}

static mut HUD_TICK: Option<std::time::Instant> = None;

unsafe fn update(pc: *mut UObject, dt: f32) {
    // a listen server ticks one PlayerController per connected player: run only for the local one
    if call_bool(pc, "IsLocalController") == Some(false) {
        if has_authority(pc) {
            net::host_remote_tick(pc);
        }
        return;
    }
    let host = has_authority(pc);
    panel::IS_HOST = Some(host);
    // host AND guest: make sure there is a HUD to draw on, follow the game's language, look for updates
    if HUD_TICK.map_or(true, |t| t.elapsed().as_secs_f32() >= 1.0) {
        HUD_TICK = Some(std::time::Instant::now());
        ensure_tools();
        brickhud::runtime::ensure_hud_for(pc);
        lang::refresh();
        if cfg().update_check {
            update::check_once();
        }
    }
    if !host {
        net::client_tick(pc);
        sync::guest_tick();
        return; // only the host runs the zombies
    }
    let c = cfg();
    panel::sync_melee();
    if !c.enabled {
        panel::disable();
        return;
    }
    let t_start = std::time::Instant::now();
    let st = STATE.get_or_insert_with(State::new);

    let Some((ppawn, ppos)) = player_pos(pc) else {
        return; // menu / no character
    };
    if !st.pawn_logged {
        st.pawn_logged = true;
        ensure_tools();
        ilog!(
            "jogador local: pawn={} pos=({:.0},{:.0},{:.0}) vida={:?} autoridade_pc={:?}",
            class_name_of(ppawn as *mut UObject),
            ppos.x,
            ppos.y,
            ppos.z,
            call_f32(ppawn as *mut UObject, "GetHealth"),
            call_bool(pc, "HasAuthority")
        );
        calibrate_trace(ppawn as *mut UObject, &ppos);
    }
    // players (pawn list at ~4 Hz, position every frame)
    st.player_timer -= dt;
    // getting in or out of a vehicle changes the pawn: do not wait for the next refresh
    let pawn_changed = st.local_pawn != ppawn as usize;
    st.local_pawn = ppawn as usize;
    if st.player_timer <= 0.0 || st.players.is_empty() || pawn_changed {
        st.player_timer = 0.25;
        refresh_players(st, pc, ppawn);
    }
    update_player_motion(st, dt);
    panel::run_commands(st);
    physics::refresh_ray_ignore(st);
    physics::refresh_cars(st);
    physics::guard(st, dt);
    if !panel::FROZEN {
        horde::frame(st, dt);
    }
    if !panel::FROZEN && !st.zombies.is_empty() {
        drive_zombies(st, dt);
    }

    st.accum += dt;
    if st.accum < 0.1 {
        return;
    }
    let step = st.accum.min(1.0);
    st.accum = 0.0;

    panel::update_radar(st, ppos);

    st.clock += step;
    st.maint_timer += step;
    st.scan_timer -= step;

    if !h_valid(&st.class) {
        st.class = None;
        if st.scan_timer <= 0.0 {
            st.scan_timer = 5.0;
            st.class = scan_for_class(ScanKind::ZombiePawn);
            if st.class.is_none() && !st.logged_no_class {
                st.logged_no_class = true;
                ilog!("nenhuma classe de zumbi carregada ainda; vou procurar a cada 5s");
            }
        }
        if st.class.is_none() {
            return;
        }
    }
    if !st.attack_scanned {
        st.attack_scanned = true;
        st.attack_fn = find_attack_fn(st.class.unwrap().ptr as *mut UClass);
        if st.attack_fn.is_none() {
            ilog!("nenhuma funcao de ataque encontrada (so dano proprio se own_damage>0)");
        }
    }
    if !st.melee_done {
        read_melee_info(st);
    }
    if c.boss_every_waves > 0 && !h_valid(&st.boss_class) {
        st.boss_class = None;
        st.boss_scan_timer -= step;
        if st.boss_scan_timer <= 0.0 {
            st.boss_scan_timer = 5.0;
            st.boss_class = scan_for_class(ScanKind::Boss);
        }
    }
    if c.fix_controller && !h_valid(&st.ai_class) {
        st.ai_class = None;
        st.ai_scan_timer -= step;
        if st.ai_scan_timer <= 0.0 {
            st.ai_scan_timer = 5.0;
            st.ai_class = scan_for_class(ScanKind::AiController);
        }
    }

    if st.maint_timer >= 1.0 {
        st.maint_timer = 0.0;
        maintenance(st);
        horde::watchdog(st);
        physics::refresh_ray_ignore(st);
    }

    match st.phase {
        Phase::Delay => {
            if st.clock >= c.start_delay && !panel::PAUSED {
                begin_wave(st, 1);
            }
        }
        Phase::Pause => {
            if !panel::PAUSED {
                st.phase_timer -= step;
            }
            if st.phase_timer <= 0.0 {
                let next = st.wave + 1;
                begin_wave(st, next);
            }
        }
        Phase::Active => {
            st.spawn_timer -= step;
            let can_spawn = !panel::PAUSED && st.zombies.len() < c.max_alive && (!c.wave_mode || st.to_spawn > 0);
            if st.spawn_timer <= 0.0 && can_spawn {
                st.spawn_timer = c.spawn_interval;
                if spawn_one(st, false) && c.wave_mode {
                    st.to_spawn -= 1;
                }
            }
            if !panel::PAUSED && st.boss_pending && st.spawn_timer <= 0.0 && st.zombies.len() < c.max_alive + 1 {
                if h_valid(&st.boss_class) && spawn_one(st, true) {
                    ilog!("chefe spawnado na onda {}", st.wave);
                    st.boss_pending = false;
                    st.boss_tries = 0;
                } else {
                    // no free ground right now (or class still loading): try again instead of losing the boss
                    st.boss_tries += 1;
                    st.spawn_timer = 1.0;
                    if st.boss_tries >= 15 {
                        ilog!("onda {}: nao consegui criar o chefe; seguindo sem ele", st.wave);
                        st.boss_pending = false;
                    }
                }
            }
            if c.wave_mode && st.to_spawn == 0 && st.zombies.is_empty() && !st.boss_pending {
                ilog!("onda {} concluida (mortos no total: {})", st.wave, st.killed_total);
                st.phase = Phase::Pause;
                st.phase_timer = c.wave_pause;
            }
        }
    }

    // performance
    if c.perf_log {
        let ms = t_start.elapsed().as_secs_f32() * 1000.0;
        st.perf_sum += ms;
        st.perf_max = st.perf_max.max(ms);
        st.perf_n += 1;
        st.perf_t += step;
        if st.perf_t >= 30.0 && st.perf_n > 0 {
            let tr = TOOLS.traces - st.traces_at_last;
            ilog!(
                "desempenho (30s): update medio={:.3}ms maximo={:.2}ms | raios={} ({:.0}/s) | zumbis vivos={} jogadores={}",
                st.perf_sum / st.perf_n as f32,
                st.perf_max,
                tr,
                tr as f32 / st.perf_t,
                st.zombies.len(),
                st.players.len()
            );
            st.traces_at_last = TOOLS.traces;
            st.perf_t = 0.0;
            st.perf_sum = 0.0;
            st.perf_max = 0.0;
            st.perf_n = 0;
        }
    }
}

// =============================================================================================
// hooks
// =============================================================================================

unsafe extern "C" fn event_hook(obj: *mut UObject, function: *mut UFunction, params: *mut ()) {
    let vt = (*obj).vtable as usize;
    let mut orig = 0usize;
    for (v, o) in EVENT_HOOKS.iter() {
        if *v == vt {
            orig = *o;
            break;
        }
    }
    if net::on_event(obj, function, params) {
        return; // a message between copies of the mod: the game must not see it
    }
    if orig != 0 {
        let f: unsafe extern "C" fn(*mut UObject, *mut UFunction, *mut ()) = transmute(orig);
        f(obj, function, params);
    }
}

unsafe extern "C" fn tick_hook(act: *mut AActor, dt: f32) {
    let vt = (*act).uobject.vtable as usize;
    let mut orig = 0usize;
    for (v, o) in TICK_HOOKS.iter() {
        if *v == vt {
            orig = *o;
            break;
        }
    }
    if orig != 0 {
        let f: unsafe extern "C" fn(*mut AActor, f32) = transmute(orig);
        f(act, dt);
    }
    update(&mut (*act).uobject as *mut UObject, dt);
}

unsafe fn on_construct(params: *mut FStaticConstructObjectParameters, obj: *mut UObjectBase) {
    brickhud::runtime::on_construct(params, obj);
    if obj.is_null() {
        return;
    }
    let o = &*obj;
    if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
        return;
    }
    if !o.IsA("APlayerController") {
        return;
    }
    let idx = offset_of!(AActorVTable, Tick) / size_of::<usize>();
    let (newvt, count) = copy_vtable_estimate_size(o.vtable);
    if idx >= count {
        ilog!("vtable pequena demais ({}), nao consigo ligar o Tick", count);
        return;
    }
    let orig = *newvt.add(idx);
    *newvt.add(idx) = tick_hook as *const () as usize;
    let slot = offset_of!(UObjectVTable, ProcessEvent) / size_of::<usize>();
    if slot < count {
        EVENT_HOOKS.push((newvt as usize, *newvt.add(slot)));
        *newvt.add(slot) = event_hook as *const () as usize;
    }
    TICK_HOOKS.push((newvt as usize, orig));
    (*obj).vtable = newvt;
    ilog!("Tick do PlayerController ligado");
}

unsafe fn on_load_map() {
    STATE = Some(State::new());
    // CDOs and classes may have been recreated: look them up again
    TOOLS.looked = false;
    TOOLS.calibrated = false;
    TOOLS.trace_ok = false;
    FN_CACHE.clear();
    physics::reset();
    net::reset();
    panel::reset();
    brickhud::runtime::on_load_map();
    ilog!("mapa carregado, estado reiniciado");
}

unsafe fn on_engine_init() {
    ilog!("engine iniciada");
}

#[no_mangle]
pub unsafe extern "C" fn mod_init() {
    static mut INITED: bool = false;
    if INITED {
        return;
    }
    INITED = true;

    T0 = Some(std::time::Instant::now());
    // o log da sessao anterior (ex.: de um crash) nao e mais apagado ao abrir o jogo
    let _ = std::fs::rename("zombie_anymap.log", "zombie_anymap.anterior.log");
    LOGFILE = std::fs::File::create("zombie_anymap.log").ok();

    brickrust::init();
    CFG = Some(Config::load());
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        RNG ^= d.as_nanos() as u64 | 1;
    }
    ilog!("Zombie AnyMap v{} carregado | pasta de trabalho: {:?}", VERSION, std::env::current_dir().ok());
    ilog!("configuracao: {:?}", cfg());
    brickrust::hook_construct_uobject(on_construct);
    brickrust::hook_post_load_map(on_load_map);
    brickrust::hook_post_engine_init(on_engine_init);
    panel::init(mod_init as *const () as usize);
}
