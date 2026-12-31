//! What the host tells the other players for their HUD, as plain ASCII text. No engine calls here.

pub const DATA: &str = "ZAMHUD1;";
pub const HELLO: &str = "ZAMHELLO1";
/// blips sent at most (the nearest ones)
pub const MAX_BLIPS: usize = 40;
/// added to a blip's kind when it is the boss
pub const BOSS: u8 = 128;

pub const DELAY: u8 = 0;
pub const PAUSE: u8 = 1;
pub const ACTIVE: u8 = 2;

pub const SHOW_STATUS: u8 = 1;
pub const SHOW_RADAR: u8 = 2;
pub const SHOW_BANNER: u8 = 4;
pub const STOPPED: u8 = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudState {
    pub wave: u32,
    pub alive: u32,
    /// alive + still to appear
    pub left: u32,
    pub kills: u32,
    /// zombies in the current wave (0 = endless mode)
    pub total: u32,
    pub phase: u8,
    /// seconds until the next wave starts (delay and pause)
    pub secs: u32,
    pub flags: u8,
    pub range_m: u32,
    pub top: u32,
    /// metres east/south of the player (world x, y) and kind
    pub blips: Vec<(i16, i16, u8)>,
    /// the host's mod version; empty from hosts older than 1.3.0. Goes last: old guests ignore it.
    pub version: String,
}

pub fn encode(s: &HudState) -> String {
    let mut out = format!(
        "{}{};{};{};{};{};{};{};{};{};{};",
        DATA, s.wave, s.alive, s.left, s.kills, s.total, s.phase, s.secs, s.flags, s.range_m, s.top
    );
    for (x, y, k) in s.blips.iter().take(MAX_BLIPS) {
        out.push_str(&format!("{x},{y},{k} "));
    }
    out.push(';');
    out.push_str(&s.version);
    out
}

pub fn decode(text: &str) -> Option<HudState> {
    let mut f = text.strip_prefix(DATA)?.split(';');
    let mut num = || f.next()?.parse::<u32>().ok();
    let mut s = HudState {
        wave: num()?,
        alive: num()?,
        left: num()?,
        kills: num()?,
        total: num()?,
        phase: num()?.min(2) as u8,
        secs: num()?,
        flags: num()? as u8,
        range_m: num()?.clamp(5, 1000),
        top: num()?.min(900),
        blips: Vec::new(),
        version: String::new(),
    };
    for item in f.next()?.split_whitespace().take(MAX_BLIPS) {
        let mut p = item.split(',');
        s.blips.push((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?));
    }
    s.version = f.next().unwrap_or("").chars().take(16).collect();
    Some(s)
}

/// A guest that can receive zombie visuals says this too (older hosts simply ignore it).
pub const HELLO_SYNC: &str = "ZAMHELLO2";

pub const Z_NORMAL: u8 = 0;
pub const Z_RAGDOLL: u8 = 1;
pub const Z_RISING: u8 = 2;
pub const Z_EMERGING: u8 = 3;

/// What a guest needs to draw one zombie like the host does. Packed in the `Switch` integer of an engine
/// message whose object argument IS the zombie, so both sides agree on which one it is.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ZombieLook {
    pub variant: u8,
    pub state: u8,
    /// ragdoll launch: horizontal direction (degrees), horizontal speed, upward speed
    pub yaw: f32,
    pub speed: f32,
    pub up: f32,
}

const MAGIC: i32 = 0b01011;

pub fn pack(z: &ZombieLook) -> i32 {
    let angle = (z.yaw.rem_euclid(360.0) * 256.0 / 360.0).round() as i32 & 0xFF;
    let speed = (z.speed / 30.0).round().clamp(0.0, 127.0) as i32;
    let up = (z.up / 12.0).round().clamp(0.0, 63.0) as i32;
    (MAGIC << 27) | (up << 20) | (speed << 13) | (angle << 5) | ((z.state as i32 & 3) << 3) | (z.variant as i32 & 7)
}

pub fn unpack(v: i32) -> Option<ZombieLook> {
    (v >> 27 == MAGIC).then(|| ZombieLook {
        variant: (v & 7) as u8,
        state: ((v >> 3) & 3) as u8,
        yaw: ((v >> 5) & 0xFF) as f32 * 360.0 / 256.0,
        speed: ((v >> 13) & 0x7F) as f32 * 30.0,
        up: ((v >> 20) & 0x3F) as f32 * 12.0,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn zombie_look_round_trip() {
        let z = ZombieLook { variant: 4, state: Z_RAGDOLL, yaw: 90.0, speed: 1500.0, up: 480.0 };
        assert_eq!(unpack(pack(&z)), Some(z));
        assert_eq!(unpack(0), None);
        assert_eq!(unpack(-1), None);
        assert_eq!(unpack(12345), None);
    }

    use super::*;

    #[test]
    fn round_trip() {
        let s = HudState { wave: 3, alive: 2, left: 7, kills: 19, total: 12, phase: ACTIVE, secs: 0, flags: 7, range_m: 50, top: 72, blips: vec![(-12, 4, 0), (300, -300, BOSS | 2)], version: "1.3.0".into() };
        assert_eq!(decode(&encode(&s)), Some(s));
        let empty = HudState { range_m: 50, ..Default::default() };
        assert_eq!(decode(&encode(&empty)), Some(empty));
    }

    #[test]
    fn old_hosts_send_no_version() {
        let s = decode("ZAMHUD1;1;1;1;1;1;2;0;7;50;72;1,2,0 ").unwrap();
        assert_eq!((s.version.as_str(), s.blips.len()), ("", 1));
    }

    #[test]
    fn rejects_garbage_and_limits_size() {
        assert_eq!(decode("oi"), None);
        assert_eq!(decode("ZAMHUD1;1;2"), None);
        assert_eq!(decode("ZAMHUD1;1;1;1;1;1;2;0;7;50;72;a,b,c "), None);
        let s = HudState { blips: vec![(1, 1, 1); 90], range_m: 50, ..Default::default() };
        assert_eq!(decode(&encode(&s)).unwrap().blips.len(), MAX_BLIPS);
    }
}
