//! v1.0.4: things that keep zombies and vehicles from breaking each other, and the visual facing check.
use super::*;
use crate::logic;

/// Per-zombie state added in 1.0.4.
#[derive(Clone, Copy, Default)]
pub(crate) struct Extra {
    /// what the zombie was chasing last frame: (player pawn, is it a vehicle)
    pub(crate) goal_key: (usize, bool),
    /// the running breach started because there was no way through at all
    pub(crate) breach_forced: bool,
    face_t: f32,
    face_last: f32,
    face_votes: u8,
    face_fixes: u8,
    face_done: bool,
    pub(crate) rag: Option<crate::ragdoll::Rag>,
    /// a swing on a player waiting to be checked: (when, target pawn, its index, health before)
    pub(crate) swing: Option<(f32, usize, i32, f32)>,
    /// earliest moment for the first swing after getting in reach (so a group does not hit as one)
    pub(crate) ready_at: f32,
    /// seconds lying unconscious
    pub(crate) downed: f32,
    /// last plan was a straight line to the target
    pub(crate) direct: bool,
}

// ---------------------------------------------------------------------------------------------
// rays must not treat zombies (living or dead) as walls
// ---------------------------------------------------------------------------------------------

/// Actors every line trace ignores. Rebuilt every frame: it must only hold objects that still exist.
pub(crate) static mut RAY_IGNORE: Vec<usize> = Vec::new();

pub(crate) unsafe fn refresh_ray_ignore(st: &State) {
    RAY_IGNORE.clear();
    let living = st.zombies.iter().map(|z| (z.ptr, z.idx));
    let dead = st.corpses.iter().map(|(h, _)| (h.ptr, h.idx));
    // players on foot are not walls either
    let players = st.players.iter().filter(|p| !p.veh).map(|p| (p.ptr, p.idx));
    for (ptr, idx) in living.chain(dead).chain(players) {
        if obj_valid(ptr, idx) {
            RAY_IGNORE.push(ptr);
        }
    }
}

/// Fills the `ActorsToIgnore` TArray (data, num, max). The engine only reads it.
pub(crate) unsafe fn put_ignore(c: &mut FnCall) {
    if RAY_IGNORE.is_empty() {
        return;
    }
    let n = RAY_IGNORE.len() as i32;
    let mut b = [0u8; 16];
    b[0..8].copy_from_slice(&(RAY_IGNORE.as_ptr() as usize).to_ne_bytes());
    b[8..12].copy_from_slice(&n.to_ne_bytes());
    b[12..16].copy_from_slice(&n.to_ne_bytes());
    c.put("ActorsToIgnore", 16, &b);
}

// ---------------------------------------------------------------------------------------------
// vehicle guard
// ---------------------------------------------------------------------------------------------

/// A box this big that is standing still is a building made of bricks, not a car.
fn is_structure(k: &Car) -> bool {
    k.speed < 50.0 && k.half.0.max(k.half.1) > 900.0
}

struct Car {
    center: (f32, f32),
    half: (f32, f32),
    z: f32,
    half_z: f32,
    vel: (f32, f32),
    speed: f32,
}

/// A zombie whose capsule/mesh currently lets vehicles through, with the responses to restore.
struct Ghost {
    ptr: usize,
    idx: i32,
    saved: Vec<(usize, i32, u8, u8)>, // component, its GObjects index, channel, original response
    calm: f32,
}

static mut CARS: Vec<Car> = Vec::new();
static mut GHOSTS: Vec<Ghost> = Vec::new();
/// ECollisionChannel bits treated as "vehicle": PhysicsBody(5), Vehicle(6), Destructible(7) + what is observed
static mut CHANNELS: u32 = 1 << 5 | 1 << 6 | 1 << 7;
static mut SEEN_TYPES: u32 = 0;
static mut GHOST_LOGS: u32 = 0;

pub(crate) unsafe fn reset() {
    RAY_IGNORE.clear();
    CARS.clear();
    GHOSTS.clear();
    BONES = None;
    BONE_TRIES = 0;
}

unsafe fn learn_channel(comp: usize) {
    if comp < 0x10000 {
        return;
    }
    let Some(mut f) = FnCall::new(comp as *mut UObject, "GetCollisionObjectType") else { return };
    f.call();
    let t = f.ret_u8() as u32;
    if t >= 32 || SEEN_TYPES & (1 << t) != 0 {
        return;
    }
    SEEN_TYPES |= 1 << t;
    // never ignore WorldStatic (the floor), Pawn, Visibility or Camera
    if !matches!(t, 0 | 2 | 3 | 4) {
        CHANNELS |= 1 << t;
    }
    ilog!("GUARDA veiculo: componente {} usa o canal de colisao {}", class_name_of(comp as *mut UObject), t);
}

/// Position, size and speed of every vehicle the mod knows about (players' and the ones zombies saw).
pub(crate) unsafe fn refresh_cars(st: &mut State) {
    CARS.clear();
    let clock = st.clock;
    let players: Vec<(usize, i32)> = st.players.iter().filter(|p| p.veh).map(|p| (p.ptr, p.idx)).collect();
    for (ptr, idx) in players.iter() {
        veh_info(&mut st.vehicles, clock, *ptr, *idx); // remembered after the player gets out
    }
    for i in 0..st.vehicles.len() {
        let (ptr, idx) = (st.vehicles[i].ptr, st.vehicles[i].idx);
        if !obj_valid(ptr, idx) {
            continue;
        }
        let v = call_vec(ptr as *mut UObject, "GetVelocity").unwrap_or_default();
        let speed = (v.x * v.x + v.y * v.y).sqrt();
        // a parked car may use the cached box; a moving one needs this frame's
        let bounds = if speed > 100.0 { actor_bounds(ptr) } else { veh_info(&mut st.vehicles, clock, ptr, idx) };
        let Some((o, e)) = bounds else { continue };
        learn_channel(read_ptr(ptr as *mut UObject, "RootComponent") as usize);
        CARS.push(Car { center: (o.x, o.y), half: (e.x, e.y), z: o.z, half_z: e.z, vel: (v.x, v.y), speed });
    }
}

/// Is this a bad place to spawn (inside a vehicle or on the road of a moving one)?
pub(crate) unsafe fn spawn_blocked(x: f32, y: f32) -> bool {
    let c = cfg();
    c.vehicle_guard && CARS.iter().any(|k| !is_structure(k) && logic::spot_unsafe((x, y), k.center, k.half, k.vel, c.spawn_anim_time + 2.0))
}

/// Speed of the vehicle closest to a point that is touching it (used to stop pushing fast cars).
pub(crate) unsafe fn speed_near(p: &FVector) -> f32 {
    CARS.iter().filter(|k| logic::box_dist((p.x, p.y), k.center, k.half) < 200.0).map(|k| k.speed).fold(0.0, f32::max)
}

/// Is a vehicle on top of (or right against) this point?
pub(crate) unsafe fn car_over(p: &FVector) -> bool {
    CARS.iter().any(|k| !is_structure(k) && (p.z - k.z).abs() < k.half_z + 150.0 && logic::box_dist((p.x, p.y), k.center, k.half) < 30.0)
}

/// The engine's character movement shoves physics objects it touches: turn that off.
pub(crate) unsafe fn disarm_movement(cmc: *mut UObject) {
    if cmc.is_null() || !cfg().vehicle_guard {
        return;
    }
    for name in [
        "InitialPushForceFactor", "PushForceFactor", "TouchForceFactor", "MinTouchForce", "MaxTouchForce",
        "RepulsionForce", "StandingDownwardForceScale",
    ] {
        write_f32(cmc, name, 0.0);
    }
}

unsafe fn make_ghost(ptr: usize, idx: i32) -> Ghost {
    let mut saved = Vec::new();
    for part in ["CapsuleComponent", "Mesh"] {
        let comp = read_ptr(ptr as *mut UObject, part);
        if comp.is_null() {
            continue;
        }
        for ch in 0u8..32 {
            if CHANNELS & (1 << ch) == 0 {
                continue;
            }
            let Some(mut get) = FnCall::new(comp, "GetCollisionResponseToChannel") else { break };
            get.u8_("Channel", ch);
            get.call();
            let old = get.ret_u8();
            if old == 0 {
                continue; // already ignored
            }
            let Some(mut set) = FnCall::new(comp, "SetCollisionResponseToChannel") else { break };
            set.u8_("Channel", ch);
            set.u8_("NewResponse", 0); // ECR_Ignore
            set.call();
            saved.push((comp as usize, (*comp).internal_index, ch, old));
        }
    }
    Ghost { ptr, idx, saved, calm: 0.0 }
}

/// Gives back the collision of a zombie that is letting vehicles through.
pub(crate) unsafe fn release(ptr: usize) {
    if let Some(i) = GHOSTS.iter().position(|g| g.ptr == ptr) {
        restore(&GHOSTS.swap_remove(i));
    }
}

/// Makes one component ignore vehicles (not restored: the caller changes the whole profile back).
pub(crate) unsafe fn ignore_vehicles(comp: *mut UObject) {
    if !cfg().vehicle_guard {
        return;
    }
    for ch in 0u8..32 {
        if CHANNELS & (1 << ch) == 0 {
            continue;
        }
        let Some(mut set) = FnCall::new(comp, "SetCollisionResponseToChannel") else { return };
        set.u8_("Channel", ch);
        set.u8_("NewResponse", 0);
        set.call();
    }
}

/// Does this vehicle's body actually reach a zombie at `p`? Rays go from the zombie towards where the car
/// comes from, so only the real shape counts (its bounding box is far bigger when it is turned).
pub(crate) unsafe fn car_reaches(zombie: *mut UObject, p: &FVector, veh: usize, vel: &FVector, speed: f32, dt: f32, scale: f32) -> bool {
    let (ux, uy) = (vel.x / speed, vel.y / speed);
    let radius = 40.0 * scale;
    let len = radius + speed * dt.min(0.05) * 1.5;
    for side in [0.0f32, -32.0, 32.0] {
        for height in [-45.0f32, 15.0] {
            let from = FVector { x: p.x - uy * side * scale, y: p.y + ux * side * scale, z: p.z + height * scale };
            let to = FVector { x: from.x - ux * len, y: from.y - uy * len, z: from.z };
            if let Some((true, Some(h))) = trace_hit(zombie, &from, &to) {
                if h.actor == veh {
                    return true;
                }
            }
        }
    }
    false
}

/// World position of the chest and the head, from the skeleton.
pub(crate) unsafe fn body_points(mesh: *mut UObject) -> Option<(FVector, FVector)> {
    if BONES.is_none() && BONE_TRIES < 3 {
        BONE_TRIES += 1;
        BONES = find_bones(mesh);
    }
    let b = BONES?;
    let (spine, head) = b.body?;
    Some((socket(mesh, spine)?, socket(mesh, head)?))
}

unsafe fn reassert(g: &Ghost) {
    set_responses(g, false);
}

unsafe fn restore(g: &Ghost) {
    set_responses(g, true);
}

unsafe fn set_responses(g: &Ghost, original: bool) {
    for &(comp, cidx, ch, old) in g.saved.iter() {
        if !obj_valid(comp, cidx) {
            continue;
        }
        if let Some(mut set) = FnCall::new(comp as *mut UObject, "SetCollisionResponseToChannel") {
            set.u8_("Channel", ch);
            set.u8_("NewResponse", if original { old } else { 0 });
            set.call();
        }
    }
}

/// Every frame: a zombie is a kinematic capsule (infinite mass for the physics engine), so a car that hits
/// one at speed is launched. While a vehicle is coming, or the zombie is still underground, it lets
/// vehicles through; the knockback code throws it instead.
pub(crate) unsafe fn guard(st: &mut State, dt: f32) {
    let c = cfg();
    if !c.vehicle_guard {
        for g in GHOSTS.drain(..) {
            restore(&g);
        }
        return;
    }
    GHOSTS.retain(|g| obj_valid(g.ptr, g.idx));
    let living = st.zombies.iter().filter(|z| z.x.rag.is_none()).map(|z| (z.ptr, z.idx, z.emerge_dur > 0.0));
    let dead = st.corpses.iter().map(|(h, _)| (h.ptr, h.idx, false));
    for (ptr, idx, emerging) in living.chain(dead) {
        if !obj_valid(ptr, idx) {
            continue;
        }
        let Some(p) = get_actor_location(ptr as *mut AActor) else { continue };
        let threat = emerging
            || CARS.iter().any(|k| (p.z - k.z).abs() < k.half_z + 250.0 && logic::vehicle_threatens((p.x, p.y), k.center, k.half, k.speed, c.knockback_min_speed));
        match GHOSTS.iter().position(|g| g.ptr == ptr) {
            None if threat => {
                let g = make_ghost(ptr, idx);
                if GHOST_LOGS < 6 {
                    GHOST_LOGS += 1;
                    ilog!("GUARDA veiculo: zumbi {:#x} deixa veiculos passarem ({} respostas mudadas, saindo_do_chao={})", ptr, g.saved.len(), emerging);
                }
                GHOSTS.push(g);
            }
            Some(i) => {
                // never turn collision back on while overlapping a car: the engine would fling it away
                let touching = CARS.iter().any(|k| !is_structure(k) && (p.z - k.z).abs() < k.half_z + 150.0 && logic::box_dist((p.x, p.y), k.center, k.half) < 70.0);
                if threat {
                    // dying switches the zombie to ragdoll collision: ask again (no-op when unchanged)
                    reassert(&GHOSTS[i]);
                }
                if threat || touching {
                    GHOSTS[i].calm = 0.0;
                } else {
                    GHOSTS[i].calm += dt;
                    if GHOSTS[i].calm > 0.4 {
                        restore(&GHOSTS.swap_remove(i));
                    }
                }
            }
            None => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// visual facing: the actor can point at the player while the drawn body does not
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Bones {
    shoulders: Option<(u64, u64)>, // right, left
    hands: Option<(u64, u64)>,
    body: Option<(u64, u64)>, // spine, head
}
static mut BONES: Option<Bones> = None;
static mut BONE_TRIES: u32 = 0;
static mut FACE_LOGS: u32 = 0;

unsafe fn find_bones(mesh: *mut UObject) -> Option<Bones> {
    let mut f = FnCall::new(mesh, "GetNumBones")?;
    f.call();
    let n = f.ret_u8() as i32; // skeletons here have far fewer than 255 bones
    let mut all: Vec<(String, u64)> = Vec::new();
    for i in 0..n {
        let mut g = FnCall::new(mesh, "GetBoneName")?;
        g.i32_("BoneIndex", i);
        g.call();
        let (off, 8) = g.find("ReturnValue")? else { return None };
        let raw = *(g.buf.buf.as_ptr().add(off) as *const u64);
        let name = safe_name(&*(g.buf.buf.as_ptr().add(off) as *const FName));
        all.push((name.to_ascii_lowercase(), raw));
    }
    if all.is_empty() {
        return None;
    }
    ilog!("VISUAL ossos da malha: {}", all.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "));
    let pair = |key: &str| {
        let side = |s: &str| all.iter().find(|(n, _)| n.contains(key) && n.ends_with(s)).map(|x| x.1);
        Some((side("_r")?, side("_l")?))
    };
    let one = |key: &str| all.iter().find(|(n, _)| n.starts_with(key)).map(|x| x.1);
    Some(Bones {
        body: one("spine").zip(one("head")),
        shoulders: pair("upper_arm").or_else(|| pair("upperarm")),
        hands: pair("hand").or_else(|| pair("lower_arm")).or_else(|| pair("lowerarm")).or_else(|| pair("forearm")),
    })
}

unsafe fn socket(mesh: *mut UObject, name: u64) -> Option<FVector> {
    let mut f = FnCall::new(mesh, "GetSocketLocation")?;
    f.put("InSocketName", 8, &name.to_ne_bytes());
    f.call();
    f.get_vec("ReturnValue")
}

pub(crate) unsafe fn rotate_mesh(mesh: *mut UObject, delta_yaw: f32) -> bool {
    let Some(mut rot) = read_vec(mesh, "RelativeRotation") else { return false };
    rot.y = logic::wrap_deg(rot.y + delta_yaw); // FRotator: x=pitch y=yaw z=roll
    let Some(mut f) = FnCall::new(mesh, "K2_SetRelativeRotation") else { return false };
    f.vec("NewRotation", &rot);
    f.call();
    true
}

/// Measures where the drawn body faces (from its bones) and turns the mesh if it does not match the actor.
pub(crate) unsafe fn face_check(z: &mut Z, clock: f32) {
    let c = cfg();
    if !c.face_fix || c.mesh_yaw_fix != 0.0 || z.x.face_done || !z.own || z.emerge_dur > 0.0 || z.knock_t > 0.0 || clock < z.x.face_t {
        return;
    }
    z.x.face_t = clock + 0.35;
    let u = z.ptr as *mut UObject;
    // the swing twists the torso, and an unseen mesh does not update its bones
    if z.attack_until > clock || call_bool(u, "IsPerformingMeleeAction") == Some(true) || call_bool(u, "IsDead") == Some(true) {
        return;
    }
    if let Some(mut f) = FnCall::new(u, "WasRecentlyRendered") {
        f.put("Tolerance", 4, &0.2f32.to_ne_bytes());
        f.call();
        if f.ret_u8() == 0 {
            return;
        }
    }
    let mesh = read_ptr(u, "Mesh");
    if mesh.is_null() {
        return;
    }
    if BONES.is_none() {
        if BONE_TRIES >= 3 {
            return;
        }
        BONE_TRIES += 1;
        BONES = find_bones(mesh);
    }
    let Some(b) = BONES else { return };
    let actor = {
        let mut r = RetVec { value: FVector::default() };
        (*u).CallFunction("K2_GetActorRotation", &mut r as *mut RetVec);
        r.value.y
    };
    let at = |p: Option<(u64, u64)>| p.and_then(|(r, l)| Some((socket(mesh, r)?, socket(mesh, l)?)));
    let sh = at(b.shoulders);
    let shoulders = sh.and_then(|(r, l)| logic::yaw_from_shoulders((r.x, r.y), (l.x, l.y)));
    let hands = match (at(b.hands), sh) {
        (Some((hr, hl)), Some((sr, sl))) => logic::yaw_of(((hr.x + hl.x - sr.x - sl.x) * 0.5, (hr.y + hl.y - sr.y - sl.y) * 0.5), 20.0),
        _ => None,
    };
    let Some(off) = logic::body_offset(shoulders, hands, actor) else {
        z.x.face_votes = 0;
        return;
    };
    if z.x.face_votes > 0 && (off - z.x.face_last).abs() < 1.0 {
        z.x.face_votes += 1;
    } else {
        z.x.face_votes = 1;
    }
    z.x.face_last = off;
    if z.x.face_votes < 3 {
        return;
    }
    z.x.face_votes = 0;
    if FACE_LOGS < 30 {
        FACE_LOGS += 1;
        ilog!(
            "VISUAL zumbi #{}: ator={:.0}gr ombros={:?} maos={:?} desvio_do_corpo={:.0}gr rotacao_da_malha={:?}",
            z.id,
            actor,
            shoulders.map(|v| v as i32),
            hands.map(|v| v as i32),
            off,
            read_vec(mesh, "RelativeRotation").map(|r| (r.x as i32, r.y as i32, r.z as i32))
        );
    }
    if off == 0.0 || z.x.face_fixes >= 2 {
        z.x.face_done = true;
    } else if rotate_mesh(mesh, -off) {
        z.x.face_fixes += 1;
        ilog!("VISUAL zumbi #{}: corpo estava virado {:.0}gr; malha corrigida", z.id, off);
    }
}
