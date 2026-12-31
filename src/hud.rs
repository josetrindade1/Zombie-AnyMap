//! What every player sees: status card, minimap and wave announcements. Draws from a `HudState`,
//! which is built locally on the host and received from the host by everyone else.
use crate::lang::tr;
use crate::wire::{self, HudState};
use brickhud::draw::{Align, Painter};
use brickhud::prelude::*;

/// Animation memory between frames.
#[derive(Default)]
pub(crate) struct Anim {
    wave: u32,
    phase: u8,
    banner_t: f32,
    title: String,
    sub: String,
    time: f32,
}

const BANNER: f32 = 4.0;

/// This player's own choices (the host only decides what is allowed, through `HudState::flags`).
pub(crate) struct View {
    pub status: bool,
    pub radar: bool,
    pub banner: bool,
    pub compact: bool,
    pub status_corner: Corner,
    pub radar_corner: Corner,
    pub radar_size: f32,
    /// 0 = use the host's
    pub radar_range_m: u32,
    pub top: f32,
}

fn kind_color(kind: u8) -> u32 {
    match kind & !wire::BOSS {
        1 => 0xE8362B,
        2 => 0x3D6BFF,
        3 => 0xF08A24,
        4 => 0xB04BE8,
        _ => 0x6CCB7E,
    }
}

fn nearest_m(s: &HudState) -> Option<u32> {
    s.blips.iter().map(|b| ((b.0 as f32).powi(2) + (b.1 as f32).powi(2)).sqrt() as u32).min()
}

fn big_text(ui: &mut Ui, r: Rect, text: &str, size: f32, color: Color) {
    let shadow = Color::rgba(0, 0, 0, 200);
    ui.p.text(r.translate(3.0, 3.0), text, size, shadow, Align::Center, true);
    ui.p.text(r, text, size, color, Align::Center, true);
}

pub(crate) fn draw(anim: &mut Anim, ui: &mut Ui, dt: f32, canvas: (f32, f32), heading_deg: Option<f32>, s: &HudState, v: &View) {
    anim.time += dt;
    announce(anim, ui, dt, canvas, s, v.banner);
    let status_on = v.status && s.flags & wire::SHOW_STATUS != 0;
    if status_on {
        status(ui, canvas, s, v);
    }
    if v.radar && s.flags & wire::SHOW_RADAR != 0 {
        if let Some(h) = heading_deg {
            // both in the same corner would overlap: the minimap goes to the one above/below
            let corner = if status_on && v.radar_corner as u8 == v.status_corner as u8 { Corner::from_index(v.radar_corner as u32 ^ 2) } else { v.radar_corner };
            radar(anim, ui, canvas, h, s, v, corner);
        }
    }
}

/// A notice at the top of the screen (outdated version).
pub(crate) fn notice(ui: &mut Ui, canvas: (f32, f32), title: &str, sub: &str) {
    let (vw, vh) = canvas;
    let back = Rect::new(vw * 0.5 - 330.0, vh * 0.045, 660.0, 66.0);
    ui.p.round(back, 8.0, Color::rgba(0x1C, 0x1E, 0x22, 215));
    big_text(ui, Rect::new(back.x, back.y + 5.0, back.w, 32.0), title, 24.0, ui.theme.warn);
    big_text(ui, Rect::new(back.x, back.y + 37.0, back.w, 24.0), sub, 17.0, ui.theme.text);
}

fn announce(a: &mut Anim, ui: &mut Ui, dt: f32, canvas: (f32, f32), s: &HudState, show: bool) {
    if s.wave != a.wave {
        a.wave = s.wave;
        if s.wave > 0 {
            a.title = format!("{} {}", tr("ONDA", "WAVE"), s.wave);
            a.sub = if s.total > 0 { format!("{} {}", s.total, tr("zumbis", "zombies")) } else { String::new() };
            a.banner_t = BANNER;
        }
    } else if s.phase == wire::PAUSE && a.phase == wire::ACTIVE {
        a.title = if brickhud::lang::is_portuguese() { format!("ONDA {} CONCLUÍDA", s.wave) } else { format!("WAVE {} CLEARED", s.wave) };
        a.sub = tr("respire enquanto pode", "catch your breath").to_string();
        a.banner_t = BANNER;
    }
    a.phase = s.phase;
    a.banner_t = (a.banner_t - dt).max(0.0);
    if !show || s.flags & wire::SHOW_BANNER == 0 {
        return;
    }
    let (vw, vh) = canvas;
    let row = Rect::new(vw * 0.5 - 400.0, vh * 0.16, 800.0, 70.0);
    if a.banner_t > 0.0 {
        // quick fade in, slow fade out
        let alpha = ((BANNER - a.banner_t) / 0.25).min(a.banner_t / 0.8).clamp(0.0, 1.0);
        let old = ui.p.alpha;
        ui.p.alpha = old * alpha;
        ui.p.round(Rect::new(vw * 0.5 - 260.0, row.y - 6.0, 520.0, 118.0), 8.0, Color::rgba(0x1C, 0x1E, 0x22, 170));
        big_text(ui, row, &a.title, 56.0, ui.theme.text);
        let line = Rect::new(row.x, row.y + 68.0, row.w, 34.0);
        big_text(ui, line, &a.sub, 24.0, ui.theme.text_orange);
        ui.p.alpha = old;
    } else if s.phase != wire::ACTIVE && s.secs > 0 && s.secs <= 5 && s.flags & wire::STOPPED == 0 {
        big_text(ui, row, &format!("{}", s.secs), 72.0, ui.theme.warn);
    }
}

fn status(ui: &mut Ui, canvas: (f32, f32), s: &HudState, v: &View) {
    let t = ui.theme;
    let (white, red, orange, good, warn) = (t.text, t.red, t.orange, t.good, t.warn);
    let (line, color) = if s.flags & wire::STOPPED != 0 {
        (tr("pausado", "paused").to_string(), warn)
    } else {
        match s.phase {
            wire::DELAY => (format!("{} {} s", tr("começa em", "starts in"), s.secs), warn),
            wire::PAUSE => (format!("{} {} s", tr("próxima em", "next in"), s.secs), good),
            _ => (tr("em andamento", "in progress").to_string(), t.text_orange),
        }
    };
    let name = tr("Zumbis", "Zombies");
    let title = if s.wave > 0 { format!("{} - {} {}", name, tr("Onda", "Wave"), s.wave) } else { name.to_string() };
    let top = matches!(v.status_corner, Corner::TopLeft | Corner::TopRight);
    let margin = Vec2::new(24.0, if top { v.top } else { 24.0 });
    ui.card_icon(Icon::Shield);
    ui.card_at(&title, if v.compact { 250.0 } else { 300.0 }, v.status_corner, margin, Vec2::new(canvas.0, canvas.1), |ui| {
        if s.total > 0 && s.wave > 0 {
            let done = s.total.saturating_sub(s.left);
            ui.bar(&format!("{} / {}", done, s.total), done as f32 / s.total as f32, if s.phase == wire::PAUSE { good } else { red });
        }
        if !v.compact {
            ui.stat(tr("Restam", "Remaining"), &s.left.to_string(), white);
            ui.stat(tr("Em campo", "Alive now"), &s.alive.to_string(), white);
            ui.stat(tr("Abates da equipe", "Team kills"), &s.kills.to_string(), white);
            if let Some(m) = nearest_m(s) {
                let c = if m <= 8 { red.lighten(0.25) } else if m <= 20 { warn } else { white };
                ui.stat(tr("Mais perto", "Closest"), &format!("{m} m"), c);
            }
            if s.blips.iter().any(|b| b.2 & wire::BOSS != 0) {
                ui.stat(tr("Chefe", "Boss"), tr("em campo", "on the field"), orange);
            }
        }
        // the short card only shows the state when something is about to happen
        if !v.compact || s.phase != wire::ACTIVE || s.flags & wire::STOPPED != 0 {
            ui.stat(tr("Estado", "State"), &line, color);
        }
    });
}

fn radar(anim: &Anim, ui: &mut Ui, canvas: (f32, f32), heading_deg: f32, s: &HudState, v: &View, corner: Corner) {
    // up on the radar = where the camera looks
    let (sin, cos) = heading_deg.to_radians().sin_cos();
    let range_m = if v.radar_range_m > 0 { v.radar_range_m } else { s.range_m };
    let range = range_m.max(5) as f32;
    let z = v.radar_size;
    let danger = nearest_m(s).map_or(false, |m| m <= 8);
    let pulse = 0.5 + 0.5 * (anim.time * 7.0).sin();
    let title = format!("Radar - {} m", range_m);
    ui.card(&title, 240.0 * z, corner, 24.0, Vec2::new(canvas.0, canvas.1), |ui| {
        ui.custom(222.0 * z, |p, r| {
            let (cx, cy, half) = (r.x + r.w * 0.5, r.y + r.h * 0.5, 104.0 * z);
            let circle = |p: &mut Painter, rad: f32, c: Color| p.round(Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0), rad, c);
            let rim = if danger { Color::hex(0x3E4046).lerp(Color::hex(0xD0392B), pulse) } else { Color::hex(0x3E4046) };
            circle(p, half + 3.0, rim);
            circle(p, half, Color::hex(0x1C1E22));
            // half range ring and axes
            circle(p, half * 0.5 + 1.0, Color::hex(0x34363C));
            circle(p, half * 0.5 - 1.0, Color::hex(0x1C1E22));
            p.fill(Rect::new(cx - half, cy - 0.5, half * 2.0, 1.0), Color::hex(0x2C2E33));
            p.fill(Rect::new(cx - 0.5, cy - half, 1.0, half * 2.0), Color::hex(0x2C2E33));
            // the player, pointing up
            circle(p, 6.0, Color::hex(0xEDEDED));
            p.fill(Rect::new(cx - 1.5, cy - 14.0, 3.0, 9.0), Color::hex(0xEDEDED));
            for &(x, y, kind) in s.blips.iter() {
                let (x, y) = (x as f32, y as f32);
                let forward = x * cos + y * sin;
                let right = y * cos - x * sin;
                let d = (forward * forward + right * right).sqrt();
                let outside = d > range;
                let k = (half - 7.0) / range * if outside { range / d } else { 1.0 };
                let (bx, by) = (cx + right * k, cy - forward * k);
                let boss = kind & wire::BOSS != 0;
                let size = if boss { 13.0 } else if kind == 2 { 11.0 } else { 8.0 };
                let size = if outside { size * 0.65 } else { size };
                let color = Color::hex(kind_color(kind));
                let color = if outside { color.mul_alpha(0.55) } else { color };
                let dot = |p: &mut Painter, sz: f32, c: Color| p.round(Rect::new(bx - sz * 0.5, by - sz * 0.5, sz, sz), sz * 0.5, c);
                if boss {
                    dot(p, size + 5.0, Color::hex(0xFFFFFF));
                }
                dot(p, size, color);
            }
        });
    });
}
