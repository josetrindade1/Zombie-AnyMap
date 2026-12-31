//! Guests see the zombies the way the host does: variant colors and size, ragdoll, rising from the ground.
//!
//! All of that is drawn locally by each machine; the game replicates none of it. The host sends one small
//! engine message per change (`ClientReceiveLocalizedMessage` with no message class, which the guest's
//! hook swallows). Its object argument is the zombie itself, which the engine turns into the guest's own
//! copy of the same actor. Only guests that announced `HELLO_SYNC` ever receive it.
use super::*;
use crate::wire::{self, ZombieLook};
use std::time::Instant;

const PARAM_SWITCH: usize = 0x08;
const PARAM_OBJECT: usize = 0x20;
static mut BAD_RPC: bool = false;
/// the bits of a message that say WHAT changed (variant and state)
const WHAT: i32 = 0x1F;

// =============================================================================================
// host
// =============================================================================================

struct Sent {
    zombie: usize,
    idx: i32,
    code: i32,
    at: Instant,
    times: u8,
}

/// What one guest already knows.
#[derive(Default)]
pub(crate) struct Told {
    list: Vec<Sent>,
    /// sends left (refills 30 per second): the engine drops a connection that floods it
    budget: f32,
    last: Option<Instant>,
}

unsafe fn look_of(z: &Z) -> ZombieLook {
    let mut l = ZombieLook { variant: z.variant as u8, ..Default::default() };
    if let Some(r) = z.x.rag.as_ref() {
        let (state, v) = r.look();
        l.state = state;
        l.yaw = v.y.atan2(v.x).to_degrees();
        l.speed = (v.x * v.x + v.y * v.y).sqrt();
        l.up = v.z;
    } else if z.emerge_dur > 0.0 {
        l.state = wire::Z_EMERGING;
        // thousandths already done, so a late guest does not start from the beginning
        l.speed = (z.emerge_t / z.emerge_dur).clamp(0.0, 1.0) * 1000.0;
    }
    l
}

unsafe fn send(pc: *mut UObject, zombie: usize, code: i32) -> bool {
    let Some(mut f) = FnCall::new(pc, "ClientReceiveLocalizedMessage") else { return false };
    // both or nothing: without the mark the guest's game would receive an empty message
    if !f.put_at("OptionalObject", PARAM_OBJECT, &zombie.to_ne_bytes()) || !f.put_at("Switch", PARAM_SWITCH, &code.to_ne_bytes()) {
        if !BAD_RPC {
            BAD_RPC = true;
            ilog!("MULTIPLAYER: ClientReceiveLocalizedMessage tem outro formato; visuais nao serao enviados");
        }
        return false;
    }
    f.call();
    true
}

/// Every host tick of a guest's controller.
pub(crate) unsafe fn host_tick(pc: *mut UObject, told: &mut Told, st: &State) {
    let now = Instant::now();
    let dt = told.last.map_or(0.1, |t| now.duration_since(t).as_secs_f32());
    told.last = Some(now);
    told.budget = (told.budget + dt * 30.0).min(15.0);
    told.list.retain(|s| obj_valid(s.zombie, s.idx));
    // first what changed (a ragdoll must not wait), then new zombies and repeats
    for urgent in [true, false] {
        for z in st.zombies.iter() {
            if told.budget < 1.0 {
                return;
            }
            if !obj_valid(z.ptr, z.idx) {
                continue;
            }
            let code = wire::pack(&look_of(z));
            let known = told.list.iter().position(|s| s.zombie == z.ptr && s.idx == z.idx);
            let changed = known.map_or(false, |i| told.list[i].code & WHAT != code & WHAT);
            if urgent != changed {
                continue;
            }
            // repeated a few times: a zombie just spawned may not exist on the guest yet
            let due = changed
                || known.map_or(true, |i| {
                    let s = &told.list[i];
                    let wait = match s.times {
                        1 => 0.7,
                        2 => 2.0,
                        _ => 8.0,
                    };
                    now.duration_since(s.at).as_secs_f32() > wait
                });
            if !due || !send(pc, z.ptr, code) {
                continue;
            }
            told.budget -= 1.0;
            match known {
                Some(i) => {
                    let s = &mut told.list[i];
                    s.times = if changed { 1 } else { s.times.saturating_add(1) };
                    s.code = code;
                    s.at = now;
                }
                None => told.list.push(Sent { zombie: z.ptr, idx: z.idx, code, at: now, times: 1 }),
            }
        }
    }
}

// =============================================================================================
// guest
// =============================================================================================

enum Anim {
    None,
    Ragdoll(ragdoll::Rag),
    Emerging { t: f32, base: FVector, rot: FVector },
}

struct Seen {
    zombie: usize,
    idx: i32,
    variant: u8,
    state: u8,
    anim: Anim,
    /// the engine's smoothing mode, switched off while we move the model
    smoothing: Option<u8>,
}

/// Simulated characters get their model repositioned every tick by the network smoothing.
unsafe fn smoothing(u: *mut UObject, seen: &mut Option<u8>, off: bool) {
    let cmc = read_ptr(u, "CharacterMovement");
    let Some((at, 1)) = find_prop(cmc, "NetworkSmoothingMode") else { return };
    let value = (cmc as *mut u8).add(at);
    if off {
        seen.get_or_insert(*value);
        *value = 0;
    } else if let Some(old) = seen.take() {
        *value = old;
    }
}

static mut INBOX: Vec<(usize, i32, i32)> = Vec::new();
static mut SEEN: Vec<Seen> = Vec::new();
static mut LAST: Option<Instant> = None;
static mut LOGS: u8 = 0;

pub(crate) unsafe fn reset() {
    INBOX.clear();
    SEEN.clear();
    LAST = None;
}

/// From the guest's `ProcessEvent` hook. True = the message is ours (the game must not handle it).
/// Only queued here: the work happens on the next tick.
pub(crate) unsafe fn receive(params: *mut ()) -> bool {
    if params.is_null() {
        return false;
    }
    let p = params as *const u8;
    // no message class: the game itself never sends that
    if *(p as *const usize) != 0 {
        return false;
    }
    let code = *(p.add(PARAM_SWITCH) as *const i32);
    if wire::unpack(code).is_none() {
        return false;
    }
    let zombie = *(p.add(PARAM_OBJECT) as *const usize);
    // null = not replicated to us yet; the host repeats it
    if zombie > 0x10000 && INBOX.len() < 512 {
        INBOX.push((zombie, (*(zombie as *mut UObject)).internal_index, code));
    }
    true
}

unsafe fn apply(zombie: usize, idx: i32, look: ZombieLook) {
    if !obj_valid(zombie, idx) {
        return;
    }
    let u = zombie as *mut UObject;
    let mesh = read_ptr(u, "Mesh");
    let Some(v) = horde::VARIANTS.get(look.variant as usize) else { return };
    if mesh.is_null() || !class_name_of(u).contains("Zombie") {
        return;
    }
    let i = match SEEN.iter().position(|s| s.zombie == zombie && s.idx == idx) {
        Some(i) => i,
        None => {
            if v.scale != 1.0 {
                if let Some(mut f) = FnCall::new(u, "SetActorScale3D") {
                    f.vec("NewScale3D", &FVector { x: v.scale, y: v.scale, z: v.scale });
                    f.call();
                }
            }
            horde::paint(mesh, v.colors);
            if LOGS < 8 {
                LOGS += 1;
                ilog!("MULTIPLAYER: visual do zumbi recebido do host (variante {})", v.name);
            }
            SEEN.push(Seen { zombie, idx, variant: look.variant, state: wire::Z_NORMAL, anim: Anim::None, smoothing: None });
            SEEN.len() - 1
        }
    };
    let s = &mut SEEN[i];
    s.variant = look.variant;
    if s.state == look.state {
        return;
    }
    if look.state != wire::Z_NORMAL {
        smoothing(u, &mut s.smoothing, true);
    }
    s.state = look.state;
    match look.state {
        wire::Z_RAGDOLL => {
            let a = look.yaw.to_radians();
            let launch = FVector { x: a.cos() * look.speed, y: a.sin() * look.speed, z: look.up };
            physics::disarm_movement(read_ptr(u, "CharacterMovement"));
            if let Some(r) = ragdoll::start_body(u, &launch) {
                s.anim = Anim::Ragdoll(r);
            }
        }
        wire::Z_RISING => {
            if let Anim::Ragdoll(r) = &mut s.anim {
                ragdoll::guest_rise(u, r);
            }
        }
        wire::Z_EMERGING => {
            if let (Some(base), Some(rot)) = (read_vec(mesh, "RelativeLocation"), read_vec(mesh, "RelativeRotation")) {
                let t = look.speed / 1000.0 * cfg().spawn_anim_time;
                s.anim = Anim::Emerging { t, base, rot };
                horde::emerge_pose(mesh, &base, &rot, look.speed / 1000.0, t);
                if let Some(at) = get_actor_location(u as *mut AActor) {
                    let ground = FVector { x: at.x, y: at.y, z: at.z - 88.0 * v.scale };
                    horde::dirt(u, &ground, 3.0, true);
                }
            }
        }
        // the "get up" message was skipped
        _ => {
            if let Anim::Ragdoll(r) = &mut s.anim {
                ragdoll::guest_rise(u, r);
            }
        }
    }
}

/// Tick of the guest's local controller: apply what arrived and run the animations.
pub(crate) unsafe fn guest_tick() {
    let now = Instant::now();
    let dt = LAST.map_or(0.016, |t| now.duration_since(t).as_secs_f32()).min(0.1);
    LAST = Some(now);
    for (zombie, idx, code) in std::mem::take(&mut INBOX) {
        if let Some(look) = wire::unpack(code) {
            apply(zombie, idx, look);
        }
    }
    SEEN.retain(|s| obj_valid(s.zombie, s.idx));
    let duration = cfg().spawn_anim_time.max(0.1);
    for s in SEEN.iter_mut() {
        let u = s.zombie as *mut UObject;
        let done = match &mut s.anim {
            Anim::None => false,
            Anim::Ragdoll(r) => !ragdoll::guest_update(u, r, dt),
            Anim::Emerging { t, base, rot } => {
                *t += dt;
                let p = (*t / duration).min(1.0);
                let mesh = read_ptr(u, "Mesh");
                if mesh.is_null() || call_bool(u, "IsDead") == Some(true) {
                    true
                } else if p >= 1.0 {
                    horde::set_mesh(mesh, base, rot);
                    true
                } else {
                    horde::emerge_pose(mesh, base, rot, p, *t);
                    false
                }
            }
        };
        if done {
            s.anim = Anim::None;
            smoothing(u, &mut s.smoothing, false);
        }
    }
}
