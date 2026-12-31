//! v0.9: spawn animation (rising from the ground), zombie variants and vehicle/zombie physics.
use super::*;
use crate::{logic, physics, ragdoll};

pub(crate) struct Variant {
    pub(crate) name: &'static str,
    pub(crate) speed: f32,
    pub(crate) damage: f32,
    pub(crate) scale: f32,
    /// how many "common zombies" this one is worth when pushing a vehicle
    pub(crate) push: f32,
    /// CharacterMovement JumpZVelocity (0 = keep the game's)
    pub(crate) jump_z: f32,
    /// uses the boss StaticInfo (10x MaxHealth)
    pub(crate) tough: bool,
    /// linear RGB for Shirt_Color and Pants_Color of M_Zombie (None = game's clothes); the skin is always SKIN
    pub(crate) colors: Option<[[f32; 3]; 2]>,
}

pub(crate) const VARIANTS: [Variant; 5] = [
    Variant { name: "comum", speed: 1.0, damage: 1.0, scale: 1.0, push: 1.0, jump_z: 0.0, tough: false, colors: None },
    // red shirt
    Variant { name: "corredor", speed: 1.45, damage: 0.7, scale: 0.92, push: 0.7, jump_z: 0.0, tough: false,
        colors: Some([[0.80, 0.02, 0.02], [0.03, 0.03, 0.03]]) },
    // big, blue shirt, grey skin
    Variant { name: "tanque", speed: 0.65, damage: 1.3, scale: 1.3, push: 3.0, jump_z: 0.0, tough: true,
        colors: Some([[0.01, 0.04, 0.30], [0.02, 0.02, 0.05]]) },
    // black shirt, orange pants
    Variant { name: "bruto", speed: 0.9, damage: 1.8, scale: 1.12, push: 1.8, jump_z: 0.0, tough: false,
        colors: Some([[0.005, 0.005, 0.005], [0.70, 0.18, 0.0]]) },
    // purple
    Variant { name: "saltador", speed: 1.15, damage: 0.9, scale: 0.97, push: 0.9, jump_z: 750.0, tough: false,
        colors: Some([[0.25, 0.01, 0.45], [0.12, 0.01, 0.22]]) },
];

/// every zombie has the same green skin
const SKIN: [f32; 3] = [0.12, 0.36, 0.10];

/// depth (relative units) the mesh starts below its normal position
const DEPTH: f32 = 180.0;
const HALF_HEIGHT: f32 = 88.0;

static mut FX_DIRT: Option<Handle> = None;
static mut KNOCK_LOGS: u32 = 0;
static mut FX_SOUND: Option<Handle> = None;
static mut TOUGH_INFO: Option<Handle> = None;

/// Set by the panel's "spawn now" buttons.
pub(crate) static mut FORCE: Option<usize> = None;

/// Weighted choice; variants unlock as the waves go by.
fn pick_variant(wave: u32) -> usize {
    if let Some(v) = unsafe { FORCE } {
        return v.min(VARIANTS.len() - 1);
    }
    let c = cfg();
    if !c.variants {
        return 0;
    }
    let w = [
        c.weight_common,
        c.weight_runner,
        if wave >= 3 { c.weight_tank } else { 0.0 },
        if wave >= 2 { c.weight_brute } else { 0.0 },
        if wave >= 2 { c.weight_jumper } else { 0.0 },
    ];
    let total: f32 = w.iter().map(|x| x.max(0.0)).sum();
    if total <= 0.0 {
        return 0;
    }
    let mut r = rand01() * total;
    for (i, x) in w.iter().enumerate() {
        r -= x.max(0.0);
        if r < 0.0 {
            return i;
        }
    }
    0
}

/// Assets that were not found, and when: searching walks every object in the game (stutter).
static mut MISSING: Vec<(&str, std::time::Instant)> = Vec::new();

unsafe fn cached(slot: &mut Option<Handle>, name: &'static str, class: bool) -> Option<Handle> {
    if !h_valid(slot) {
        if MISSING.iter().any(|(n, t)| *n == name && t.elapsed().as_secs() < 20) {
            return None;
        }
        *slot = if class { find_class_exact(name) } else { find_object_by_name(name) };
        MISSING.retain(|(n, _)| *n != name);
        if slot.is_none() {
            MISSING.push((name, std::time::Instant::now()));
        }
    }
    *slot
}

unsafe fn set_color(mid: *mut UObject, name: &'static str, rgb: [f32; 3]) {
    let Some(mut f) = FnCall::new(mid, "SetVectorParameterValue") else { return };
    let mut n = [0u8; 8];
    n[0..4].copy_from_slice(&(FName::search_str(name).comparison_index as u32).to_ne_bytes());
    let mut v = [0u8; 16];
    v[0..4].copy_from_slice(&rgb[0].to_ne_bytes());
    v[4..8].copy_from_slice(&rgb[1].to_ne_bytes());
    v[8..12].copy_from_slice(&rgb[2].to_ne_bytes());
    v[12..16].copy_from_slice(&1.0f32.to_ne_bytes());
    f.put("ParameterName", 8, &n);
    f.put("Value", 16, &v);
    f.call();
}

pub(crate) unsafe fn paint(mesh: *mut UObject, colors: Option<[[f32; 3]; 2]>) {
    let mut count = 1i32;
    if let Some(mut f) = FnCall::new(mesh, "GetNumMaterials") {
        f.call();
        if let Some((o, 4)) = f.find("ReturnValue") {
            count = *(f.buf.buf.as_ptr().add(o) as *const i32);
        }
    }
    for i in 0..count.clamp(1, 4) {
        let Some(mut f) = FnCall::new(mesh, "CreateDynamicMaterialInstance") else { return };
        f.i32_("ElementIndex", i);
        f.call();
        let mid = f.ret_ptr();
        if mid > 0x10000 {
            let mid = mid as *mut UObject;
            set_color(mid, "Skin_Color", SKIN);
            if let Some([shirt, pants]) = colors {
                set_color(mid, "Shirt_Color", shirt);
                set_color(mid, "Pants_Color", pants);
            }
        }
    }
}

pub(crate) unsafe fn set_mesh(mesh: *mut UObject, loc: &FVector, rot: &FVector) {
    if let Some(mut f) = FnCall::new(mesh, "K2_SetRelativeLocation") {
        f.vec("NewLocation", loc);
        f.call();
    }
    if let Some(mut f) = FnCall::new(mesh, "K2_SetRelativeRotation") {
        f.vec("NewRotation", rot);
        f.call();
    }
}

/// Dirt burst and (optionally) a dirt sound, using the game's own impact assets.
pub(crate) unsafe fn dirt(wc: *mut UObject, at: &FVector, size: f32, sound: bool) {
    let Some(gs) = TOOLS.gs.filter(|h| obj_valid(h.ptr, h.idx)) else { return };
    let gso = gs.ptr as *mut UObject;
    if let Some(fx) = cached(&mut FX_DIRT, "P_Impact_Dirt", false) {
        if let Some(mut f) = FnCall::new(gso, "SpawnEmitterAtLocation") {
            f.ptr("WorldContextObject", wc as usize);
            f.ptr("EmitterTemplate", fx.ptr);
            f.vec("Location", at);
            f.vec("Scale", &FVector { x: size, y: size, z: size });
            f.u8_("bAutoDestroy", 1);
            f.u8_("bAutoActivateSystem", 1);
            f.call();
        }
    }
    if sound {
        if let Some(s) = cached(&mut FX_SOUND, "Impact_Dirt_Cue", false) {
            if let Some(mut f) = FnCall::new(gso, "PlaySoundAtLocation") {
                f.ptr("WorldContextObject", wc as usize);
                f.ptr("Sound", s.ptr);
                f.vec("Location", at);
                f.put("VolumeMultiplier", 4, &1.5f32.to_ne_bytes());
                f.put("PitchMultiplier", 4, &0.7f32.to_ne_bytes());
                f.call();
            }
        }
    }
}

/// Applies the variant and starts the rising animation. Called once, right after SpawnActor.
pub(crate) unsafe fn on_spawn(st: &mut State, z: &mut Z, loc: FVector, grounded: bool) {
    let c = cfg();
    let a = z.ptr as *mut AActor;
    let u = a as *mut UObject;
    z.variant = if z.boss { 0 } else { pick_variant(st.wave) };
    let v = &VARIANTS[z.variant];
    let mesh = read_ptr(u, "Mesh");
    let cmc = read_ptr(u, "CharacterMovement");

    if v.scale != 1.0 {
        if let Some(mut f) = FnCall::new(u, "SetActorScale3D") {
            f.vec("NewScale3D", &FVector { x: v.scale, y: v.scale, z: v.scale });
            f.call();
            // the capsule grows from its center: lift it so the feet stay on the ground
            if grounded && v.scale > 1.0 {
                let up = FVector { x: loc.x, y: loc.y, z: loc.z + HALF_HEIGHT * (v.scale - 1.0) };
                set_actor_location(a, &up, false);
            }
        }
    }
    if v.tough {
        match cached(&mut TOUGH_INFO, "BP_ZombieBoss_StaticInfo_C", true) {
            Some(info) => {
                if let Some((off, 8)) = find_prop(u, "StaticInfoClass") {
                    *((u as *mut u8).add(off) as *mut usize) = info.ptr;
                }
            }
            None => ilog!("zumbi #{}: StaticInfo do chefe nao carregado; tanque fica com vida normal", z.id),
        }
    }
    if !mesh.is_null() {
        paint(mesh, v.colors);
    }
    st.spawned.push((z.ptr, z.idx));
    physics::disarm_movement(cmc);
    if c.mesh_yaw_fix != 0.0 && !mesh.is_null() {
        physics::rotate_mesh(mesh, c.mesh_yaw_fix);
    }
    if !cmc.is_null() {
        let speed = v.speed * logic::wave_speed(c.speed_per_wave, st.wave);
        if speed != 1.0 {
            if let Some(s) = read_f32(cmc, "MaxWalkSpeed") {
                write_f32(cmc, "MaxWalkSpeed", s * speed);
            }
        }
        if v.jump_z > 0.0 {
            write_f32(cmc, "JumpZVelocity", v.jump_z);
        }
    }

    if c.spawn_animation && grounded && !mesh.is_null() {
        if let (Some(base), Some(rot)) = (read_vec(mesh, "RelativeLocation"), read_vec(mesh, "RelativeRotation")) {
            z.mesh_base = base;
            z.mesh_rot = rot;
            z.emerge_t = 0.0;
            z.emerge_dur = c.spawn_anim_time;
            z.fx_t = 0.0;
            if !cmc.is_null() {
                z.walk = read_f32(cmc, "MaxWalkSpeed").unwrap_or(0.0);
                write_f32(cmc, "MaxWalkSpeed", 0.0);
            }
            set_mesh(mesh, &FVector { x: base.x, y: base.y, z: base.z - DEPTH }, &rot);
            let ground = FVector { x: loc.x, y: loc.y, z: loc.z - HALF_HEIGHT };
            dirt(u, &ground, 3.0, true);
        }
    }
    if z.variant != 0 {
        dlog!("zumbi #{} variante: {}", z.id, v.name);
    }
}

/// One frame of the rising animation: slow push, struggle, then a final burst out of the ground.
unsafe fn emerge(z: &mut Z, dt: f32) {
    let a = z.ptr as *mut AActor;
    let u = a as *mut UObject;
    let mesh = read_ptr(u, "Mesh");
    z.emerge_t += dt;
    let p = (z.emerge_t / z.emerge_dur).min(1.0);
    let Some(zp) = get_actor_location(a) else { return };
    let scale = VARIANTS[z.variant].scale;
    let ground = FVector { x: zp.x, y: zp.y, z: zp.z - HALF_HEIGHT * scale };
    let dead = call_bool(u, "IsDead") == Some(true);

    if p >= 1.0 || dead || mesh.is_null() {
        z.emerge_dur = 0.0;
        if !mesh.is_null() && !dead {
            set_mesh(mesh, &z.mesh_base, &z.mesh_rot);
            dirt(u, &ground, 4.0 * scale, true);
        }
        let cmc = read_ptr(u, "CharacterMovement");
        if !cmc.is_null() && z.walk > 0.0 {
            write_f32(cmc, "MaxWalkSpeed", z.walk);
        }
        return;
    }
    emerge_pose(mesh, &z.mesh_base, &z.mesh_rot, p, z.emerge_t);

    z.fx_t -= dt;
    if z.fx_t <= 0.0 {
        z.fx_t = 0.22;
        let at = FVector { x: ground.x + (rand01() - 0.5) * 90.0, y: ground.y + (rand01() - 0.5) * 90.0, z: ground.z };
        dirt(u, &at, 1.5 + rand01(), false);
    }
}

/// The model on its way out of the ground: three heaves (up, small slip back, up again), shaking.
pub(crate) unsafe fn emerge_pose(mesh: *mut UObject, base: &FVector, rot: &FVector, p: f32, t: f32) {
    let rise = (p * p * (3.0 - 2.0 * p) + 0.07 * (p * PI * 6.0).sin() * (1.0 - p)).clamp(0.0, 1.0);
    let shake = (t * 23.0).sin() * (1.0 - p);
    let loc = FVector { x: base.x + shake * 4.0, y: base.y, z: base.z - DEPTH * (1.0 - rise) };
    // FRotator layout: x = pitch, y = yaw, z = roll
    let rot = FVector { x: rot.x, y: rot.y + shake * 10.0, z: rot.z + shake * 14.0 };
    set_mesh(mesh, &loc, &rot);
}

unsafe fn force_at(comp: *mut UObject, func: &'static str, param: &str, v: &FVector, at: &FVector) {
    if let Some(mut f) = FnCall::new(comp, func) {
        f.vec(param, v);
        f.vec("Location", at);
        f.call();
    }
}

/// Simulating component of a vehicle: the one hit by the ray, otherwise the root.
unsafe fn vehicle_body(veh: usize, hit_comp: usize) -> usize {
    let c = sim_component(hit_comp);
    if c != 0 {
        return c;
    }
    sim_component(read_ptr(veh as *mut UObject, "RootComponent") as usize)
}

struct Shove {
    veh: usize,
    comp: usize,
    weight: f32,
    dir: (f32, f32),
    at: FVector,
    n: f32,
}

/// All zombies leaning on the same vehicle add up their strength.
unsafe fn horde_push(st: &mut State) {
    let c = cfg();
    let mut groups: Vec<Shove> = Vec::new();
    for z in st.zombies.iter() {
        if !z.own || z.emerge_dur > 0.0 || z.knock_t > 0.0 || z.aim_actor == 0 || z.aim_dist > c.vehicle_reach * 1.25 {
            continue;
        }
        if !obj_valid(z.ptr, z.idx) || !obj_valid(z.aim_actor, z.aim_idx) {
            continue;
        }
        let u = z.ptr as *mut UObject;
        if call_bool(u, "IsDead") == Some(true) || is_down(u) {
            continue;
        }
        let Some(zp) = get_actor_location(z.ptr as *mut AActor) else { continue };
        let (dx, dy) = (z.aim_hit.x - zp.x, z.aim_hit.y - zp.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1.0 || len > c.vehicle_reach * 1.6 {
            continue;
        }
        let w = VARIANTS[z.variant].push;
        let idx = match groups.iter().position(|g| g.veh == z.aim_actor) {
            Some(i) => i,
            None => {
                groups.push(Shove { veh: z.aim_actor, comp: z.aim_comp, weight: 0.0, dir: (0.0, 0.0), at: FVector::default(), n: 0.0 });
                groups.len() - 1
            }
        };
        let g = &mut groups[idx];
        if g.comp == 0 {
            g.comp = z.aim_comp;
        }
        g.weight += w;
        g.dir.0 += dx / len * w;
        g.dir.1 += dy / len * w;
        g.at.x += z.aim_hit.x;
        g.at.y += z.aim_hit.y;
        g.at.z += z.aim_hit.z;
        g.n += 1.0;
    }
    for g in groups {
        if g.weight < c.horde_push_min {
            continue;
        }
        let comp = vehicle_body(g.veh, g.comp);
        if comp == 0 {
            continue;
        }
        let o = comp as *mut UObject;
        let force_cap = if c.vehicle_guard {
            if call_vec(g.veh as *mut UObject, "GetVelocity").map_or(false, |v| (v.x * v.x + v.y * v.y).sqrt() > c.horde_push_max_speed) {
                continue;
            }
            logic::push_caps(call_f32(o, "GetMass").unwrap_or(0.0)).1
        } else {
            f32::MAX
        };
        // opposite sides cancel each other out; the total is capped
        let mag = (g.dir.0 * g.dir.0 + g.dir.1 * g.dir.1).sqrt();
        if mag < 0.2 {
            continue;
        }
        let strength = mag.min(c.horde_push_max);
        let (ux, uy) = (g.dir.0 / mag, g.dir.1 / mag);
        if let Some(vel) = call_vec(g.veh as *mut UObject, "GetVelocity") {
            if vel.x * ux + vel.y * uy > c.horde_push_max_speed {
                continue;
            }
        }
        let f = (c.horde_push_force * strength).min(force_cap);
        let at = FVector { x: g.at.x / g.n, y: g.at.y / g.n, z: g.at.z / g.n };
        // AddForce lasts one physics frame, so calling it every tick is frame-rate independent
        force_at(o, "AddForceAtLocation", "Force", &FVector { x: ux * f, y: uy * f, z: 0.0 }, &at);
    }
}

/// A moving vehicle throws the zombies it touches, and loses a bit of speed doing it.
unsafe fn knockback(st: &mut State, dt: f32) {
    let c = cfg();
    let mut list: Vec<(usize, i32)> = st.vehicles.iter().map(|v| (v.ptr, v.idx)).collect();
    for p in st.players.iter().filter(|p| p.veh) {
        if !list.iter().any(|(q, _)| *q == p.ptr) {
            list.push((p.ptr, p.idx));
        }
    }
    for (veh, idx) in list {
        if !obj_valid(veh, idx) {
            continue;
        }
        let Some(vel) = call_vec(veh as *mut UObject, "GetVelocity") else { continue };
        let speed = (vel.x * vel.x + vel.y * vel.y).sqrt();
        if speed < c.knockback_min_speed {
            continue;
        }
        let Some((o, e)) = actor_bounds(veh) else { continue };
        // cheap first test; the rays below decide
        let reach = 50.0 + speed * dt.min(0.05) * 1.5;
        for z in st.zombies.iter_mut() {
            if z.hit_cd > 0.0 || z.x.rag.is_some() || !obj_valid(z.ptr, z.idx) {
                continue;
            }
            let a = z.ptr as *mut AActor;
            let u = a as *mut UObject;
            let Some(zp) = get_actor_location(a) else { continue };
            let (dx, dy) = (zp.x - o.x, zp.y - o.y);
            if dx.abs() > e.x + reach || dy.abs() > e.y + reach || (zp.z - o.z).abs() > e.z + 100.0 {
                continue;
            }
            let scale = VARIANTS[z.variant].scale;
            let touching = if TOOLS.trace_ok {
                physics::car_reaches(u, &zp, veh, &vel, speed, dt, scale)
            } else {
                dx.abs() <= e.x + 40.0 && dy.abs() <= e.y + 40.0 && vel.x * dx + vel.y * dy > 0.0
            };
            if !touching {
                continue;
            }
            if z.emerge_dur > 0.0 {
                // hit while still coming out of the ground: finish the animation right away
                z.emerge_t = z.emerge_dur;
                emerge(z, 0.0);
            }
            let heavy = VARIANTS[z.variant].push;
            let keep = 1.0 / heavy.max(0.7).sqrt();
            let out = (2200.0 / speed).min(1.0) * keep;
            let launch = FVector { x: vel.x * out, y: vel.y * out, z: (180.0 + speed * 0.2).min(650.0) * keep };
            z.hit_cd = 2.5;
            let down = c.ragdoll && !z.kin && speed >= c.ragdoll_min_speed && ragdoll::knock_down(z, &launch);
            if !down {
                z.knock_t = 0.9;
                z.knock = (launch.x, launch.y);
                if z.kin {
                    z.vz = launch.z;
                    z.grounded = false;
                } else if let Some(mut f) = FnCall::new(u, "LaunchCharacter") {
                    f.vec("LaunchVelocity", &launch);
                    f.u8_("bXYOverride", 1);
                    f.u8_("bZOverride", 1);
                    f.call();
                }
            }
            if KNOCK_LOGS < 30 {
                KNOCK_LOGS += 1;
                ilog!("ATROPELADO zumbi #{}: velocidade do veiculo={:.0} ragdoll={}", z.id, speed, down);
            }
            // the car loses a little speed: a velocity change through its centre of mass (no spin, no flip)
            let body = vehicle_body(veh, 0);
            if body != 0 {
                let dv = (speed * 0.01 * heavy).min(60.0) / speed;
                if let Some(mut f) = FnCall::new(body as *mut UObject, "AddImpulse") {
                    f.vec("Impulse", &FVector { x: -vel.x * dv, y: -vel.y * dv, z: 0.0 });
                    f.u8_("bVelChange", 1);
                    f.call();
                }
            }
            // the capsule no longer blocks the car, so the run-over damage comes from here
            if c.vehicle_guard && c.runover_damage > 0.0 && speed >= 900.0 {
                apply_damage(a, veh as *mut AActor, c.runover_damage * ((speed - 600.0) / 900.0).min(1.0) / heavy.max(1.0));
            }
        }
    }
}

/// Every frame, before the AI drives the zombies.
pub(crate) unsafe fn frame(st: &mut State, dt: f32) {
    let c = cfg();
    for z in st.zombies.iter_mut() {
        z.hit_cd = (z.hit_cd - dt).max(0.0);
        if !obj_valid(z.ptr, z.idx) {
            continue;
        }
        if z.emerge_dur > 0.0 {
            emerge(z, dt);
        }
        if z.x.rag.is_some() {
            ragdoll::update(z, dt);
            continue;
        }
        if z.knock_t > 0.0 {
            z.knock_t = (z.knock_t - dt).max(0.0);
            if z.kin {
                let (x, y) = z.knock;
                let s = (x * x + y * y).sqrt();
                if s > 1.0 {
                    kinematic_step(z, (x / s, y / s), s * (z.knock_t / 1.2), true, dt);
                }
            }
        }
    }
    if c.vehicle_knockback {
        knockback(st, dt);
    }
    if c.horde_push {
        horde_push(st);
    }
}

/// The swing may be a new action object: write the damage on it too, not only on the class defaults.
pub(crate) unsafe fn scale_active_actions(u: *mut UObject, cdos: &[usize], mult: f32) {
    let Some((off, 16)) = find_prop(u, "ActiveActions") else { return };
    let base = (u as *const u8).add(off);
    let data = *(base as *const *const usize);
    let num = *(base.add(8) as *const i32);
    if (data as usize) < 0x10000 || num <= 0 || num > 16 {
        return;
    }
    let Some(orig) = MELEE_ORIG.first().map(|x| x.1) else { return };
    for i in 0..num as usize {
        let p = *data.add(i);
        if p > 0x10000 && !cdos.contains(&p) && class_name_of(p as *mut UObject).contains("MeleeAction") {
            write_f32(p as *mut UObject, "MeleeDamage", orig * mult);
        }
    }
}

/// 1 Hz. Gets rid of "watcher" zombies: ones that only stand and stare, and ones the mod lost track of.
pub(crate) unsafe fn watchdog(st: &mut State) {
    let c = cfg();

    // 1) spawned by the mod, still alive in the world, but no longer in any list
    let tracked: Vec<usize> = st.zombies.iter().map(|z| z.ptr).chain(st.corpses.iter().map(|(h, _)| h.ptr)).collect();
    st.spawned.retain(|&(ptr, idx)| {
        if !obj_valid(ptr, idx) {
            return false;
        }
        let u = ptr as *mut UObject;
        if call_bool(u, "IsActorBeingDestroyed") == Some(true) {
            return false;
        }
        if tracked.contains(&ptr) {
            return true;
        }
        if call_bool(u, "IsDead") == Some(true) {
            return false;
        }
        ilog!("OBSERVADOR: zumbi fora da lista do mod; removendo");
        destroy_actor(&Handle { ptr, idx });
        true // checked again next second, in case the destroy did not take
    });

    // 2) tracked, but neither moving nor attacking for too long, at any distance
    if panel::FROZEN {
        return;
    }
    let now = st.clock;
    let mut gone: Vec<usize> = Vec::new();
    for z in st.zombies.iter_mut() {
        if !obj_valid(z.ptr, z.idx) {
            continue;
        }
        let a = z.ptr as *mut AActor;
        let u = a as *mut UObject;
        let Some(zp) = get_actor_location(a) else { continue };
        // a swing lasts about 1s; while the game thinks one is running it keeps movement switched off
        if call_bool(u, "IsPerformingMeleeAction") == Some(true) && z.attack_ok == z.act_ok {
            z.act_t += 1.0;
        } else {
            z.act_t = 0.0;
            z.act_ok = z.attack_ok;
        }
        if z.act_t >= 4.0 && call_bool(u, "IsDead") != Some(true) {
            ilog!("OBSERVADOR: zumbi #{} preso num golpe que nao termina; removido, volta a nascer", z.id);
            destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
            gone.push(z.ptr);
            continue;
        }
        let busy = z.emerge_dur > 0.0
            || z.knock_t > 0.0
            || z.attack_until > now
            || call_bool(u, "IsDead") == Some(true)
            || is_down(u);
        if busy || dist2(&zp, &z.idle_pos) > 80.0 {
            z.idle_t = 0.0;
            z.idle_pos = zp;
            continue;
        }
        z.idle_t += 1.0;
        if c.observer_timeout > 0.0 && z.idle_t >= c.observer_timeout {
            let cmc = read_ptr(u, "CharacterMovement");
            let near = st.players.iter().map(|p| dist2(&zp, &p.pos)).fold(f32::MAX, f32::min);
            ilog!(
                "OBSERVADOR: zumbi #{} parado {:.0}s a {:.0}cm | proprio={} cinematico={} trocou_ctrl={} controlador={} cmc_ativo={:?} modo={:?} | removido, volta a nascer",
                z.id,
                z.idle_t,
                near,
                z.own,
                z.kin,
                z.swapped,
                class_name_of(controller_of(a)),
                if cmc.is_null() { None } else { call_bool(cmc, "IsActive") },
                if cmc.is_null() { None } else { read_u8(cmc, "MovementMode") }
            );
            destroy_actor(&Handle { ptr: z.ptr, idx: z.idx });
            gone.push(z.ptr);
        }
    }
    if gone.is_empty() {
        return;
    }
    let bosses = st.zombies.iter().filter(|z| z.boss && gone.contains(&z.ptr)).count();
    if bosses > 0 {
        st.boss_pending = true;
    }
    st.zombies.retain(|z| !gone.contains(&z.ptr));
    if c.wave_mode {
        // same per-wave respawn limit as the other recycling
        let back = ((gone.len() - bosses) as u32).min(st.wave_size.saturating_mul(2).saturating_sub(st.wave_requeued));
        st.wave_requeued += back;
        st.to_spawn += back;
    }
}
