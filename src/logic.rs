//! Pure geometry and decision rules (no engine calls), so they can be tested without the game:
//! `rustc --edition 2021 --test src/logic.rs -o /tmp/logic && /tmp/logic`

pub type P2 = (f32, f32);

/// Normalizes an angle in degrees to [-180, 180).
pub fn wrap_deg(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// World yaw (degrees) of a horizontal vector, if it is long enough to mean something.
pub fn yaw_of(v: P2, min_len: f32) -> Option<f32> {
    if (v.0 * v.0 + v.1 * v.1).sqrt() < min_len {
        return None;
    }
    Some(v.1.atan2(v.0).to_degrees())
}

/// Forward yaw of a body from its two shoulders. Unreal: +X forward, +Y right (yaw 0).
pub fn yaw_from_shoulders(right: P2, left: P2) -> Option<f32> {
    let r = (right.0 - left.0, right.1 - left.1);
    yaw_of((r.1, -r.0), 8.0)
}

/// How far (0, +-90 or 180 degrees) the visible body is turned away from the actor.
/// `hands` (yaw of shoulders->hands, a zombie holds its arms forward) is the stronger clue because it
/// does not depend on which bone is called left or right. Returns None when the clues disagree.
pub fn body_offset(shoulders: Option<f32>, hands: Option<f32>, actor_yaw: f32) -> Option<f32> {
    let snap = |yaw: f32| {
        let d = wrap_deg(yaw - actor_yaw);
        let s = (d / 90.0).round() * 90.0;
        // only trust a clear answer (within 35 degrees of a multiple of 90)
        if (d - s).abs() > 35.0 {
            None
        } else {
            Some(wrap_deg(s))
        }
    };
    match (hands, shoulders) {
        (Some(h), s) => {
            let h = snap(h)?;
            match s.and_then(snap) {
                // a 180 disagreement only means the bone names are mirrored
                Some(s) if wrap_deg(h - s).abs() > 1.0 && (wrap_deg(h - s).abs() - 180.0).abs() > 1.0 => None,
                _ => Some(h),
            }
        }
        (None, Some(s)) => snap(s),
        _ => None,
    }
}

/// Horizontal distance from a point to an axis-aligned box (0 inside).
pub fn box_dist(p: P2, center: P2, half: P2) -> f32 {
    let dx = ((p.0 - center.0).abs() - half.0).max(0.0);
    let dy = ((p.1 - center.1).abs() - half.1).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// Distance from a point to a segment.
pub fn seg_dist(p: P2, a: P2, b: P2) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let l2 = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if l2 < 1.0 { 0.0 } else { (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / l2).clamp(0.0, 1.0) };
    let q = (a.0 + ab.0 * t, a.1 + ab.1 * t);
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// A spawn point is unsafe inside/against a vehicle, or on the road of a moving one.
pub fn spot_unsafe(spot: P2, center: P2, half: P2, vel: P2, seconds: f32) -> bool {
    if box_dist(spot, center, half) < 150.0 {
        return true;
    }
    if (vel.0 * vel.0 + vel.1 * vel.1).sqrt() < 300.0 {
        return false;
    }
    let end = (center.0 + vel.0 * seconds, center.1 + vel.1 * seconds);
    seg_dist(spot, center, end) < half.0.max(half.1) + 350.0
}

/// Could this moving vehicle reach the point within the next instants?
pub fn vehicle_threatens(p: P2, center: P2, half: P2, speed: f32, min_speed: f32) -> bool {
    speed >= min_speed && box_dist(p, center, half) < speed * 0.6 + 250.0
}

/// Does the segment a->b go through the box? (slab test)
pub fn crosses_box(a: P2, b: P2, center: P2, half: P2) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (s, d, c, h) in [(a.0, b.0 - a.0, center.0, half.0), (a.1, b.1 - a.1, center.1, half.1)] {
        if d.abs() < 1e-4 {
            if (s - c).abs() >= h {
                return false;
            }
        } else {
            let (mut n, mut f) = ((c - h - s) / d, (c + h - s) / d);
            if n > f {
                core::mem::swap(&mut n, &mut f);
            }
            t0 = t0.max(n);
            t1 = t1.min(f);
            if t0 >= t1 {
                return false;
            }
        }
    }
    true
}

/// Next waypoint to walk around a vehicle: the corner giving the shortest path that does not cut
/// through it. None when the straight line is already free.
pub fn box_detour(from: P2, to: P2, center: P2, half: P2) -> Option<P2> {
    let body = (half.0 + 45.0, half.1 + 45.0);
    if !crosses_box(from, to, center, body) {
        return None;
    }
    let out = (half.0 + 100.0, half.1 + 100.0);
    let corners = [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(x, y)| (center.0 + x * out.0, center.1 + y * out.1));
    let len = |a: P2, b: P2| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    // cost from a corner to the target, allowing one more corner on the way
    let tail = |c: P2| {
        if !crosses_box(c, to, center, body) {
            return len(c, to);
        }
        corners
            .iter()
            .filter(|n| len(**n, c) > 1.0 && !crosses_box(c, **n, center, body))
            .map(|n| len(c, *n) + len(*n, to) + if crosses_box(*n, to, center, body) { 2000.0 } else { 0.0 })
            .fold(f32::MAX, f32::min)
    };
    corners
        .iter()
        .filter(|c| len(from, **c) > 60.0 && !crosses_box(from, **c, center, body))
        .map(|c| (*c, len(from, *c) + tail(*c)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

/// Break an EMPTY vehicle only when the zombie is against it, the player is hiding right behind it and
/// going around has not worked for a while.
pub fn should_breach(zombie_to_car: f32, player_to_car: f32, stalled: f32, after: f32) -> bool {
    stalled > after && zombie_to_car < 220.0 && player_to_car < 500.0
}

/// Where to walk to cut off a moving player (only used while still far away).
pub fn lead_point(pos: P2, vel: P2, dist: f32, chaser_speed: f32) -> P2 {
    let t = (dist / chaser_speed.max(50.0)).min(1.2);
    let (mut x, mut y) = (vel.0 * t, vel.1 * t);
    let l = (x * x + y * y).sqrt();
    let cap = (dist * 0.5).min(600.0);
    if l > cap && l > 0.0 {
        x *= cap / l;
        y *= cap / l;
    }
    (pos.0 + x, pos.1 + y)
}

/// Largest push a part of the given mass may receive: (impulse, force). Light loose parts get none.
pub fn push_caps(mass: f32) -> (f32, f32) {
    if !(mass >= 200.0) {
        return (0.0, 0.0);
    }
    (mass * 20.0, mass * 300.0)
}

/// (pitch, roll) to add to a mesh turned `mesh_yaw` (a multiple of 90) so it tips `tip` degrees onto its back.
pub fn tip_back(tip: f32, mesh_yaw: f32) -> (f32, f32) {
    let y = mesh_yaw.to_radians();
    (tip * y.cos().round(), tip * y.sin().round())
}

/// Should a swing start? Where the target will be when the blow lands matters more than where it is now.
pub fn swing_in_reach(now: f32, at_impact: f32, trigger: f32) -> bool {
    at_impact <= trigger && now <= trigger + 60.0
}

/// Close to the target, neighbours may push a zombie sideways but never backwards.
pub fn sideways_only(push: P2, forward: P2) -> P2 {
    let back = push.0 * forward.0 + push.1 * forward.1;
    if back >= 0.0 {
        push
    } else {
        (push.0 - forward.0 * back, push.1 - forward.1 * back)
    }
}

/// Walking direction with the crowd's push added. The push can only bend the path: it is limited and
/// never points backwards, so a big horde cannot send a zombie the wrong way.
pub fn with_separation(forward: P2, push: P2) -> P2 {
    let (mut px, mut py) = sideways_only(push, forward);
    let n = (px * px + py * py).sqrt();
    if n > 0.7 {
        px *= 0.7 / n;
        py *= 0.7 / n;
    }
    let (x, y) = (forward.0 + px, forward.1 + py);
    let len = (x * x + y * y).sqrt();
    if len > 0.001 {
        (x / len, y / len)
    } else {
        forward
    }
}

/// Degrees to the byte Unreal uses for replicated view angles.
pub fn angle_byte(deg: f32) -> u8 {
    ((deg.rem_euclid(360.0) * 256.0 / 360.0).round() as u32 & 0xFF) as u8
}

/// Zombies in a wave: grows with the wave and with every extra player, optionally capped.
pub fn wave_size(start: u32, growth: u32, wave: u32, players: u32, per_player: f32, cap: u32) -> u32 {
    let base = start.saturating_add(growth.saturating_mul(wave.saturating_sub(1)));
    let scale = 1.0 + players.saturating_sub(1) as f32 * per_player.max(0.0);
    let n = (base as f32 * scale).round() as u32;
    if cap > 0 {
        n.min(cap)
    } else {
        n
    }
}

/// Speed factor of a wave (never more than +25%).
pub fn wave_speed(per_wave: f32, wave: u32) -> f32 {
    1.0 + (per_wave.max(0.0) * wave.saturating_sub(1) as f32).min(0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shoulders_give_forward() {
        // yaw 0: right shoulder is at +Y
        assert!(yaw_from_shoulders((0.0, 30.0), (0.0, -30.0)).unwrap().abs() < 0.1);
        // yaw 90: right shoulder is at -X
        assert!((yaw_from_shoulders((-30.0, 0.0), (30.0, 0.0)).unwrap() - 90.0).abs() < 0.1);
    }

    #[test]
    fn offset_is_detected_and_snapped() {
        assert_eq!(body_offset(Some(97.0), None, 0.0), Some(90.0));
        assert_eq!(body_offset(Some(8.0), Some(-5.0), 0.0), Some(0.0));
        assert_eq!(body_offset(Some(180.0), Some(2.0), 0.0), Some(0.0)); // mirrored names
        assert_eq!(body_offset(Some(0.0), Some(92.0), 0.0), None); // clues disagree
        assert_eq!(body_offset(Some(45.0), None, 0.0), None); // unclear
        assert_eq!(body_offset(Some(-175.0), None, 95.0), Some(90.0)); // wraps
        assert_eq!(body_offset(None, None, 0.0), None);
    }

    #[test]
    fn spawn_safety() {
        let (c, h) = ((0.0, 0.0), (330.0, 120.0));
        assert!(spot_unsafe((350.0, 0.0), c, h, (0.0, 0.0), 4.0)); // against a parked car
        assert!(!spot_unsafe((2000.0, 0.0), c, h, (0.0, 0.0), 4.0));
        assert!(spot_unsafe((9000.0, 100.0), c, h, (5000.0, 0.0), 4.0)); // on the road
        assert!(!spot_unsafe((9000.0, 4000.0), c, h, (5000.0, 0.0), 4.0)); // to the side
        assert!(!spot_unsafe((-3000.0, 0.0), c, h, (5000.0, 0.0), 4.0)); // behind
    }

    #[test]
    fn threat_radius_grows_with_speed() {
        let (c, h) = ((0.0, 0.0), (330.0, 120.0));
        assert!(!vehicle_threatens((500.0, 0.0), c, h, 100.0, 300.0));
        assert!(vehicle_threatens((3000.0, 0.0), c, h, 5000.0, 300.0));
        assert!(!vehicle_threatens((3000.0, 0.0), c, h, 800.0, 300.0));
    }

    #[test]
    fn walks_around_a_car_from_any_side() {
        let (c, h) = ((0.0, 0.0), (330.0, 120.0));
        for (mut z, p) in [((0.0, -400.0), (0.0, 400.0)), ((-600.0, 0.0), (600.0, 10.0)), ((250.0, -200.0), (-250.0, 200.0))] {
            let mut steps = 0;
            while let Some(w) = box_detour(z, p, c, h) {
                let d = ((w.0 - z.0).powi(2) + (w.1 - z.1).powi(2)).sqrt();
                let s = 30.0f32.min(d);
                z = (z.0 + (w.0 - z.0) / d * s, z.1 + (w.1 - z.1) / d * s);
                assert!(box_dist(z, c, h) > 0.0, "walked into the car at {:?}", z);
                steps += 1;
                assert!(steps < 200, "never got around, stuck at {:?}", z);
            }
        }
        assert!(box_detour((0.0, 400.0), (500.0, 400.0), c, h).is_none());
    }

    #[test]
    fn empty_car_is_only_broken_when_it_makes_sense() {
        assert!(should_breach(100.0, 200.0, 5.0, 4.0));
        assert!(!should_breach(100.0, 1700.0, 30.0, 4.0)); // player walked away (the reported bug)
        assert!(!should_breach(800.0, 200.0, 30.0, 4.0));
        assert!(!should_breach(100.0, 200.0, 1.0, 4.0));
    }

    #[test]
    fn lead_and_caps() {
        let p = lead_point((1000.0, 0.0), (0.0, 600.0), 1000.0, 260.0);
        assert!(p.1 > 0.0 && p.1 <= 500.0 && p.0 == 1000.0);
        assert_eq!(push_caps(20.0), (0.0, 0.0));
        assert_eq!(push_caps(f32::NAN), (0.0, 0.0));
        assert_eq!(push_caps(2000.0), (40000.0, 600000.0));
    }

    #[test]
    fn tipping_moves_the_head_backwards_for_any_quarter_turn() {
        // Unreal's up axis for a rotator (pitch p, yaw y, roll r)
        let up = |p: f32, y: f32, r: f32| {
            let (p, y, r) = (p.to_radians(), y.to_radians(), r.to_radians());
            (-(r.cos() * p.sin() * y.cos() + r.sin() * y.sin()), y.cos() * r.sin() - r.cos() * p.sin() * y.sin(), r.cos() * p.cos())
        };
        for yaw in [-90.0, 0.0, 90.0, 180.0] {
            let (p, r) = tip_back(60.0, yaw);
            let u = up(p, yaw, r);
            assert!((u.0 + 0.866).abs() < 0.01 && u.1.abs() < 0.01 && (u.2 - 0.5).abs() < 0.01, "{yaw}: {u:?}");
        }
    }

    #[test]
    fn waves_scale_with_players_and_cap() {
        assert_eq!(wave_size(6, 3, 1, 1, 0.5, 0), 6);
        assert_eq!(wave_size(6, 3, 3, 1, 0.5, 0), 12);
        assert_eq!(wave_size(6, 3, 3, 3, 0.5, 0), 24);
        assert_eq!(wave_size(6, 3, 3, 0, 0.5, 0), 12);
        assert_eq!(wave_size(20, 10, 50, 4, 0.5, 200), 200);
        assert_eq!(wave_speed(0.01, 1), 1.0);
        assert_eq!(wave_speed(0.01, 1000), 1.25);
    }

    #[test]
    fn a_crowd_never_turns_a_zombie_around() {
        for k in 0..36 {
            let a = k as f32 * std::f32::consts::PI / 18.0;
            let d = with_separation((1.0, 0.0), (20.0 * a.cos(), 20.0 * a.sin()));
            assert!(d.0 > 0.8, "{a}: {d:?}");
        }
        assert_eq!(angle_byte(0.0), 0);
        assert_eq!(angle_byte(-90.0), 192);
        assert_eq!(angle_byte(359.9), 0);
    }

    #[test]
    fn swing_and_crowding() {
        assert!(swing_in_reach(140.0, 140.0, 160.0));
        assert!(!swing_in_reach(150.0, 230.0, 160.0)); // running away
        assert!(swing_in_reach(200.0, 150.0, 160.0)); // running into it
        let p = sideways_only((-1.0, 0.5), (1.0, 0.0));
        assert!(p.0.abs() < 1e-6 && (p.1 - 0.5).abs() < 1e-6);
    }
}
