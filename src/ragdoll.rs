//! Being run over: a slow car shoves the zombie, a fast one turns it into a ragdoll that later gets up.
//! The game has no get-up animation, so standing up is done by hand: the model is laid flat where the
//! ragdoll stopped and tipped back upright around its feet.
use super::*;
use crate::{logic, physics};

const NO_COLLISION: u8 = 0;
const RISE_SECONDS: f32 = 1.8;

#[derive(Clone, Copy)]
pub(crate) struct Rag {
    /// seconds in the current phase
    t: f32,
    rising: bool,
    mesh_loc: FVector,
    mesh_rot: FVector,
    profile: u64,
    /// the model's own collision settings, put back one by one (the profile name alone may be "Custom")
    responses: [u8; 32],
    object_type: u8,
    mesh_collision: u8,
    capsule_collision: u8,
    start: FVector,
    last: FVector,
    still: f32,
    /// how it was thrown (guests need it to do the same)
    launch: FVector,
}

impl Rag {
    pub(crate) fn look(&self) -> (u8, FVector) {
        (if self.rising { crate::wire::Z_RISING } else { crate::wire::Z_RAGDOLL }, self.launch)
    }
}

unsafe fn call_u8(o: *mut UObject, func: &'static str, param: &str, v: u8) {
    if let Some(mut f) = FnCall::new(o, func) {
        f.u8_(param, v);
        f.call();
    }
}

unsafe fn get_u8(o: *mut UObject, func: &'static str) -> Option<u8> {
    let mut f = FnCall::new(o, func)?;
    f.call();
    Some(f.ret_u8())
}

unsafe fn profile_of(comp: *mut UObject) -> Option<u64> {
    let mut f = FnCall::new(comp, "GetCollisionProfileName")?;
    f.call();
    let (off, 8) = f.find("ReturnValue")? else { return None };
    Some(*(f.buf.buf.as_ptr().add(off) as *const u64))
}

unsafe fn responses_of(comp: *mut UObject) -> [u8; 32] {
    let mut out = [u8::MAX; 32];
    for (ch, slot) in out.iter_mut().enumerate() {
        if let Some(mut f) = FnCall::new(comp, "GetCollisionResponseToChannel") {
            f.u8_("Channel", ch as u8);
            f.call();
            *slot = f.ret_u8();
        }
    }
    out
}

unsafe fn restore_responses(comp: *mut UObject, r: &Rag) {
    for (ch, &resp) in r.responses.iter().enumerate() {
        if resp == u8::MAX {
            continue;
        }
        if let Some(mut f) = FnCall::new(comp, "SetCollisionResponseToChannel") {
            f.u8_("Channel", ch as u8);
            f.u8_("NewResponse", resp);
            f.call();
        }
    }
    if r.object_type != u8::MAX {
        call_u8(comp, "SetCollisionObjectType", "Channel", r.object_type);
    }
}

unsafe fn set_profile(comp: *mut UObject, name: u64) {
    if let Some(mut f) = FnCall::new(comp, "SetCollisionProfileName") {
        f.put("InCollisionProfileName", 8, &name.to_ne_bytes());
        f.u8_("bUpdateOverlaps", 0);
        f.call();
    }
}

unsafe fn velocity(comp: *mut UObject, v: &FVector) {
    if let Some(mut f) = FnCall::new(comp, "SetAllPhysicsLinearVelocity") {
        f.vec("NewVel", v);
        f.call();
    }
}

/// Starts the ragdoll. Returns false when the engine functions are missing (the caller shoves instead).
pub(crate) unsafe fn knock_down(z: &mut Z, launch: &FVector) -> bool {
    let Some(rag) = start_body(z.ptr as *mut UObject, launch) else { return false };
    z.x.rag = Some(rag);
    z.attack_until = 0.0;
    z.knock_t = 1.0;
    z.knock = (0.0, 0.0);
    true
}

/// The physical part, on any machine: the model becomes a ragdoll.
pub(crate) unsafe fn start_body(u: *mut UObject, launch: &FVector) -> Option<Rag> {
    let mesh = read_ptr(u, "Mesh");
    let capsule = read_ptr(u, "CapsuleComponent");
    let cmc = read_ptr(u, "CharacterMovement");
    if mesh.is_null() || capsule.is_null() || cmc.is_null() || !has_function(mesh, "SetAllBodiesSimulatePhysics") {
        return None;
    }
    let ragdoll = FName::search_str("Ragdoll");
    if ragdoll.comparison_index == 0 || physics::body_points(mesh).is_none() {
        return None;
    }
    let (Some(mesh_loc), Some(mesh_rot), Some(profile), Some(start)) = (
        read_vec(mesh, "RelativeLocation"),
        read_vec(mesh, "RelativeRotation"),
        profile_of(mesh),
        get_actor_location(u as *mut AActor),
    ) else {
        return None;
    };
    let mesh_collision = get_u8(mesh, "GetCollisionEnabled").unwrap_or(1);
    let capsule_collision = get_u8(capsule, "GetCollisionEnabled").unwrap_or(3);
    physics::release(u as usize); // give back the normal collision responses before changing profiles
    let responses = responses_of(mesh);
    let object_type = get_u8(mesh, "GetCollisionObjectType").unwrap_or(u8::MAX);
    call_u8(capsule, "SetCollisionEnabled", "NewType", NO_COLLISION);
    call_u8(cmc, "SetMovementMode", "NewMovementMode", 0);
    set_profile(mesh, *(&ragdoll as *const FName as *const u64));
    physics::ignore_vehicles(mesh); // the car must not collide with the body: the mod gives it its speed
    call_u8(mesh, "SetAllBodiesSimulatePhysics", "bNewSimulate", 1);
    velocity(mesh, launch);
    Some(Rag {
        launch: *launch,
        t: 0.0,
        rising: false,
        mesh_loc,
        mesh_rot,
        profile,
        responses,
        object_type,
        mesh_collision,
        capsule_collision,
        start,
        last: start,
        still: 0.0,
    })
}

/// Guest side: the host says it is getting up. Physics off, then the same get-up movement.
pub(crate) unsafe fn guest_rise(u: *mut UObject, r: &mut Rag) {
    let (mesh, capsule) = (read_ptr(u, "Mesh"), read_ptr(u, "CapsuleComponent"));
    if mesh.is_null() || capsule.is_null() || r.rising {
        return;
    }
    stop_physics(mesh, capsule, r);
    r.rising = true;
    r.t = 0.0;
    pose(mesh, r, 0.0, 0.0);
}

/// Guest side, every frame. Returns false when the zombie is standing again (or died).
pub(crate) unsafe fn guest_update(u: *mut UObject, r: &mut Rag, dt: f32) -> bool {
    r.t += dt;
    if call_bool(u, "IsDead") == Some(true) {
        return false; // the game's own death takes over
    }
    if !r.rising {
        // the "get up" message got lost: do not leave it on the floor forever
        if r.t > 17.0 {
            guest_rise(u, r);
        }
        return true;
    }
    let mesh = read_ptr(u, "Mesh");
    if mesh.is_null() {
        return false;
    }
    let p = r.t / RISE_SECONDS;
    if p < 1.0 {
        pose(mesh, r, p, r.t);
        return true;
    }
    horde::set_mesh(mesh, &r.mesh_loc, &r.mesh_rot);
    let capsule = read_ptr(u, "CapsuleComponent");
    if !capsule.is_null() {
        call_u8(capsule, "SetCollisionEnabled", "NewType", r.capsule_collision);
    }
    false
}

/// Turns physics off and puts the model back on the capsule.
unsafe fn stop_physics(mesh: *mut UObject, capsule: *mut UObject, r: &Rag) {
    call_u8(mesh, "SetAllBodiesSimulatePhysics", "bNewSimulate", 0);
    call_u8(mesh, "SetSimulatePhysics", "bSimulate", 0);
    set_profile(mesh, r.profile);
    restore_responses(mesh, r);
    call_u8(mesh, "SetCollisionEnabled", "NewType", r.mesh_collision);
    if let Some(mut f) = FnCall::new(mesh, "K2_AttachToComponent") {
        f.ptr("Parent", capsule as usize);
        f.u8_("LocationRule", 0); // keep relative
        f.u8_("RotationRule", 0);
        f.u8_("ScaleRule", 0);
        f.call();
    }
}

/// The ragdoll came to rest: stand the capsule at the feet and lay the upright model down on top of the spot.
unsafe fn begin_rising(z: &mut Z, r: &mut Rag, mesh: *mut UObject, capsule: *mut UObject) {
    let u = z.ptr as *mut UObject;
    let (spine, head) = physics::body_points(mesh).unwrap_or((r.last, r.last));
    let scale = horde::VARIANTS[z.variant].scale;
    let (mut dx, mut dy) = (head.x - spine.x, head.y - spine.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len > 5.0 {
        dx /= len;
        dy /= len;
    } else {
        (dx, dy) = (1.0, 0.0);
    }
    let from = FVector { x: spine.x, y: spine.y, z: spine.z + 60.0 };
    let to = FVector { x: spine.x, y: spine.y, z: spine.z - 500.0 };
    let ground = match trace_hit(u, &from, &to) {
        Some((true, Some(h))) => h.loc.z,
        // nothing below (fell through something): go back to where it was hit
        _ => r.start.z - 88.0 * scale,
    };
    let fell_through = spine.z < r.start.z - 1500.0;
    let feet = if fell_through {
        FVector { x: r.start.x, y: r.start.y, z: r.start.z - 88.0 * scale }
    } else {
        FVector { x: spine.x - dx * 95.0 * scale, y: spine.y - dy * 95.0 * scale, z: ground }
    };
    stop_physics(mesh, capsule, r);
    // on its back: the head is behind the direction it faces
    let yaw = (-dy).atan2(-dx).to_degrees();
    if let Some(mut f) = FnCall::new(u, "K2_TeleportTo") {
        f.vec("DestLocation", &FVector { x: feet.x, y: feet.y, z: feet.z + 90.0 * scale });
        f.vec("DestRotation", &FVector { x: 0.0, y: yaw, z: 0.0 });
        f.call();
    }
    z.yaw = yaw;
    r.rising = true;
    r.t = 0.0;
    pose(mesh, r, 0.0, 0.0);
}

/// p = 0 lying flat, 1 standing
unsafe fn pose(mesh: *mut UObject, r: &Rag, p: f32, time: f32) {
    // slow start, a small slip back half way, then up
    let rise = (p * p * (3.0 - 2.0 * p) - 0.06 * (p * PI * 4.0).sin() * (1.0 - p)).clamp(0.0, 1.0);
    let tip = 90.0 * (1.0 - rise);
    let (pitch, roll) = logic::tip_back(tip, r.mesh_rot.y);
    let shake = (time * 19.0).sin() * (1.0 - p) * p;
    let loc = FVector { x: r.mesh_loc.x, y: r.mesh_loc.y, z: r.mesh_loc.z + 18.0 * tip.to_radians().sin() };
    let rot = FVector { x: r.mesh_rot.x + pitch, y: r.mesh_rot.y + shake * 9.0, z: r.mesh_rot.z + roll + shake * 8.0 };
    horde::set_mesh(mesh, &loc, &rot);
}

/// Every frame, for a zombie that was knocked down.
pub(crate) unsafe fn update(z: &mut Z, dt: f32) {
    let Some(mut r) = z.x.rag else { return };
    let u = z.ptr as *mut UObject;
    let mesh = read_ptr(u, "Mesh");
    let capsule = read_ptr(u, "CapsuleComponent");
    let cmc = read_ptr(u, "CharacterMovement");
    // a dead one stays a ragdoll: the game takes over from here
    if mesh.is_null() || capsule.is_null() || (!r.rising && call_bool(u, "IsDead") == Some(true)) {
        z.x.rag = None;
        return;
    }
    r.t += dt;
    z.knock_t = 1.0; // keeps the AI, the attack and the other systems away from it
    if !r.rising {
        if let Some((spine, _)) = physics::body_points(mesh) {
            let moved = ((spine.x - r.last.x).powi(2) + (spine.y - r.last.y).powi(2) + (spine.z - r.last.z).powi(2)).sqrt();
            r.still = if dt > 0.0 && moved / dt < 80.0 { r.still + dt } else { 0.0 };
            r.last = spine;
        }
        // standing up inside a car would fling it: wait until it is gone
        let under_a_car = physics::car_over(&r.last);
        if (r.t > 1.2 && (r.still > 0.5 || r.t > 6.0) && !under_a_car) || r.t > 15.0 {
            begin_rising(z, &mut r, mesh, capsule);
        }
        z.x.rag = Some(r);
        return;
    }
    let p = (r.t / RISE_SECONDS).min(1.0);
    let dead = call_bool(u, "IsDead") == Some(true);
    if p < 1.0 && !dead {
        pose(mesh, &r, p, r.t);
        z.x.rag = Some(r);
        return;
    }
    if !dead {
        horde::set_mesh(mesh, &r.mesh_loc, &r.mesh_rot);
        call_u8(capsule, "SetCollisionEnabled", "NewType", r.capsule_collision);
        if !cmc.is_null() {
            call_u8(cmc, "SetMovementMode", "NewMovementMode", 1);
        }
    }
    z.x.rag = None;
    z.knock_t = 0.0;
    z.stuck = 0;
    z.best_d = f32::MAX;
    z.next_plan = 0.0;
}
