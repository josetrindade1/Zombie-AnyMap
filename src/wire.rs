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
}

pub fn encode(s: &HudState) -> String {
    let mut out = format!(
        "{}{};{};{};{};{};{};{};{};{};{};",
        DATA, s.wave, s.alive, s.left, s.kills, s.total, s.phase, s.secs, s.flags, s.range_m, s.top
    );
    for (x, y, k) in s.blips.iter().take(MAX_BLIPS) {
        out.push_str(&format!("{x},{y},{k} "));
    }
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
    };
    for item in f.next()?.split_whitespace().take(MAX_BLIPS) {
        let mut p = item.split(',');
        s.blips.push((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?));
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = HudState { wave: 3, alive: 2, left: 7, kills: 19, total: 12, phase: ACTIVE, secs: 0, flags: 7, range_m: 50, top: 72, blips: vec![(-12, 4, 0), (300, -300, BOSS | 2)] };
        assert_eq!(decode(&encode(&s)), Some(s));
        let empty = HudState { range_m: 50, ..Default::default() };
        assert_eq!(decode(&encode(&empty)), Some(empty));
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
