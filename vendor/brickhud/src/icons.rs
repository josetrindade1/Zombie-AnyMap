//! # icons - icones lisos, desenhados so com retangulos
//!
//! Os icones do menu do Brick Rigs (play, engrenagem, carinha, escudo, pasta, porta, X...) sao
//! recriados como **formas matematicas** num quadrado de 0 a 1. Para desenhar num tamanho qualquer,
//! cada pixel e amostrado 4x4 (anti-serrilhado) e pixels vizinhos iguais viram um so retangulo.
//! Nao ha imagens nem texturas: funciona em qualquer resolucao. O resultado fica em cache.
//!
//! Para criar um icone novo: adicione uma variante em [`Icon`] e a sua forma em `inside`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::rc::Rc;

/// Os icones disponiveis (`ui.menu_button(Icon::Gear, "Opções", ...)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Gear,
    Face,
    Shield,
    Sun,
    Folder,
    Exit,
    Close,
    Clock,
    Speed,
    Info,
    Pin,
}

impl Icon {
    pub const ALL: [Icon; 12] = [Icon::Play, Icon::Gear, Icon::Face, Icon::Shield, Icon::Sun, Icon::Folder, Icon::Exit, Icon::Close, Icon::Clock, Icon::Speed, Icon::Info, Icon::Pin];
}

/// Um retangulo de um icone, em pixels relativos ao canto do icone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    /// Cobertura 0..=255.
    pub cover: u8,
}

/// O ponto `(x, y)` (0..1) esta dentro da forma?
fn inside(icon: Icon, x: f32, y: f32) -> bool {
    let (dx, dy) = (x - 0.5, y - 0.5);
    let d = (dx * dx + dy * dy).sqrt();
    let a = dy.atan2(dx);
    let in_box = |x0: f32, y0: f32, x1: f32, y1: f32| x >= x0 && x <= x1 && y >= y0 && y <= y1;
    match icon {
        Icon::Play => d <= 0.48 && !(x >= 0.39 && x <= 0.72 && (y - 0.5).abs() <= (0.72 - x) * 0.66),
        Icon::Gear => {
            let teeth = if (a * 8.0).cos() > 0.15 { 0.49 } else { 0.38 };
            d <= teeth && d >= 0.27 || (d <= 0.14 && d >= 0.0)
        }
        Icon::Face => {
            in_box(0.06, 0.06, 0.94, 0.94) && !in_box(0.27, 0.28, 0.40, 0.42) && !in_box(0.60, 0.28, 0.73, 0.42) && !in_box(0.27, 0.62, 0.73, 0.72)
        }
        Icon::Shield => {
            // contorno de escudo com a metade esquerda cheia
            let half = |yy: f32| if yy < 0.5 { 0.38 } else { 0.38 * (1.0 - ((yy - 0.5) / 0.46).powi(2)).max(0.0) };
            let body = |s: f32| y >= 0.08 + s && y <= 0.96 - s * 1.5 && dx.abs() <= half(y) - s;
            body(0.0) && (dx < 0.0 || !body(0.09))
        }
        Icon::Sun => {
            let step = PI / 4.0;
            let near = ((a + step * 0.5).rem_euclid(step) - step * 0.5).abs();
            d <= 0.22 || (d >= 0.30 && d <= 0.49 && near * d <= 0.045)
        }
        Icon::Folder => in_box(0.08, 0.16, 0.46, 0.34) || in_box(0.08, 0.30, 0.92, 0.84),
        Icon::Exit => {
            let door = in_box(0.14, 0.08, 0.34, 0.92) || in_box(0.14, 0.08, 0.64, 0.24) || in_box(0.14, 0.76, 0.64, 0.92);
            let shaft = in_box(0.56, 0.42, 0.94, 0.58);
            let head = x >= 0.38 && x <= 0.62 && (y - 0.5).abs() <= (x - 0.38) * 1.0;
            door || shaft || head
        }
        Icon::Close => in_box(0.1, 0.1, 0.9, 0.9) && ((x - y).abs() <= 0.11 || (x + y - 1.0).abs() <= 0.11),
        Icon::Clock => (d <= 0.48 && d >= 0.36) || in_box(0.45, 0.24, 0.55, 0.55) || in_box(0.45, 0.45, 0.72, 0.55),
        Icon::Speed => {
            let y2 = y - 0.62;
            let r = (dx * dx + y2 * y2).sqrt();
            let arc = r <= 0.48 && r >= 0.34 && y2 <= 0.12;
            // ponteiro: do centro para cima e direita
            let t = (dx * 0.7 - y2 * 0.7).clamp(0.0, 0.36);
            let (px, py) = (dx - t * 0.714, y2 + t * 0.714);
            arc || (px * px + py * py).sqrt() <= 0.065
        }
        Icon::Info => d <= 0.48 && !in_box(0.43, 0.42, 0.57, 0.76) && !in_box(0.43, 0.22, 0.57, 0.35),
        Icon::Pin => {
            let y2 = y - 0.38;
            let r = (dx * dx + y2 * y2).sqrt();
            (r <= 0.32 && r >= 0.11) || (y >= 0.52 && y <= 0.96 && dx.abs() <= (0.96 - y) * 0.62)
        }
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(Icon, i32), Rc<Vec<Run>>>> = RefCell::new(HashMap::new());
}

/// Retangulos do icone no tamanho `size` pixels (quadrado). `aa = false` = sem anti-serrilhado.
pub fn raster(icon: Icon, size: i32, aa: bool) -> Rc<Vec<Run>> {
    let size = size.clamp(4, 256);
    let key = (icon, if aa { size } else { -size });
    CACHE.with(|c| {
        if let Some(v) = c.borrow().get(&key) {
            return v.clone();
        }
        let mut runs: Vec<Run> = Vec::new();
        const SS: i32 = 4;
        for py in 0..size {
            let mut current: Option<Run> = None;
            for px in 0..size {
                let mut n = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                        let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                        n += inside(icon, x, y) as i32;
                    }
                }
                let f = n as f32 / (SS * SS) as f32;
                // poucos niveis de opacidade: liso, mas com bastante juncao de pixels
                let cover: u8 = if !aa {
                    if f >= 0.5 { 255 } else { 0 }
                } else if f < 0.15 {
                    0
                } else if f < 0.45 {
                    80
                } else if f < 0.8 {
                    165
                } else {
                    255
                };
                match current.as_mut() {
                    Some(r) if r.cover == cover => r.w += 1,
                    _ => {
                        if let Some(r) = current.take() {
                            runs.push(r);
                        }
                        if cover > 0 {
                            current = Some(Run { x: px, y: py, w: 1, cover });
                        }
                    }
                }
            }
            if let Some(r) = current {
                runs.push(r);
            }
        }
        let rc = Rc::new(runs);
        c.borrow_mut().insert(key, rc.clone());
        rc
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_inside_its_box_without_overlap() {
        for icon in Icon::ALL {
            for &size in &[16, 24, 48] {
                let runs = raster(icon, size, true);
                assert!(runs.len() > 5, "{icon:?} vazio");
                let mut used = vec![false; (size * size) as usize];
                for r in runs.iter() {
                    assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= size && r.y < size, "{icon:?} {r:?}");
                    for x in r.x..r.x + r.w {
                        let i = (r.y * size + x) as usize;
                        assert!(!used[i], "{icon:?} pixel repetido");
                        used[i] = true;
                    }
                }
                let area = used.iter().filter(|u| **u).count() as f32 / (size * size) as f32;
                assert!((0.12..0.92).contains(&area), "{icon:?} area {area}");
            }
        }
    }

    #[test]
    fn icons_are_cheap_enough() {
        for icon in Icon::ALL {
            let n = raster(icon, 24, true).len();
            assert!(n <= 170, "{icon:?} usa {n} retangulos");
        }
    }
}
