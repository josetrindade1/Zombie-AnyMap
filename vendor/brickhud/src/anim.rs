//! # anim - animacoes suaves
//!
//! O que faz um HUD parecer "liso" nao e so o desenho: sao as **transicoes**. Em vez de um
//! botao mudar de cor de uma vez, ele escorrega ate a cor nova; a bolinha do toggle desliza;
//! a barra do slider acompanha o valor; o painel aparece com fade.
//!
//! Tudo aqui usa **suavizacao exponencial**: a cada quadro o valor anda uma fracao do que falta
//! ate o alvo. A fracao depende do tempo do quadro (`dt`), entao a animacao dura o mesmo a
//! 30 ou a 240 FPS.

use std::collections::HashMap;

/// Aproxima `current` de `target`. `speed` maior = mais rapido (10 ~ 0,2 s; 20 ~ 0,1 s).
///
/// ```
/// use brickhud::anim::follow;
/// let v = follow(0.0, 1.0, 0.016, 12.0);
/// assert!(v > 0.0 && v < 1.0);
/// ```
pub fn follow(current: f32, target: f32, dt: f32, speed: f32) -> f32 {
    let t = 1.0 - (-speed.max(0.0) * dt.max(0.0)).exp();
    let v = current + (target - current) * t;
    if (target - v).abs() < 0.0005 {
        target
    } else {
        v
    }
}

/// Curva "desacelera no fim" (0 -> 1). Boa para janelas que aparecem.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Curva suave nos dois extremos (0 -> 1).
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Guarda o valor animado de cada elemento (cada widget tem um `id: u64`).
#[derive(Default)]
pub struct Anims {
    map: HashMap<u64, f32>,
}

impl Anims {
    pub fn new() -> Anims {
        Anims { map: HashMap::new() }
    }

    /// Anda o valor do elemento `id` rumo a `target` e devolve o valor atual.
    /// Na primeira vez o valor ja nasce em `target` (nada de animar "do zero" ao abrir).
    pub fn follow(&mut self, id: u64, target: f32, dt: f32, speed: f32) -> f32 {
        let cur = *self.map.entry(id).or_insert(target);
        let v = follow(cur, target, dt, speed);
        self.map.insert(id, v);
        v
    }

    /// Valor atual (ou `default` se o elemento ainda nao existe).
    pub fn get(&self, id: u64, default: f32) -> f32 {
        self.map.get(&id).copied().unwrap_or(default)
    }

    /// Forca um valor (pula a animacao).
    pub fn set(&mut self, id: u64, v: f32) {
        self.map.insert(id, v);
    }

    /// Quantos elementos estao sendo animados.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Descarta tudo (usado quando o painel fecha, para nao crescer sem limite).
    pub fn clear(&mut self) {
        self.map.clear();
    }
}

/// Identificador estavel de um widget: mistura o texto e um numero (FNV-1a).
pub fn hash_id(text: &str, n: u64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= n.wrapping_mul(0x9E3779B97F4A7C15);
    h.wrapping_mul(0x100000001b3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_converges_and_is_monotonic() {
        let mut v = 0.0;
        let mut last = 0.0;
        for _ in 0..600 {
            v = follow(v, 1.0, 1.0 / 60.0, 12.0);
            assert!(v >= last);
            last = v;
        }
        assert_eq!(v, 1.0);
    }

    #[test]
    fn follow_is_frame_rate_independent() {
        // 1 segundo a 30 FPS e a 240 FPS chegam praticamente no mesmo ponto
        let run = |fps: f32| {
            let mut v = 0.0;
            for _ in 0..(fps as i32) {
                v = follow(v, 1.0, 1.0 / fps, 6.0);
            }
            v
        };
        assert!((run(30.0) - run(240.0)).abs() < 0.001);
    }

    #[test]
    fn anims_start_at_target() {
        let mut a = Anims::new();
        assert_eq!(a.follow(7, 1.0, 0.016, 10.0), 1.0);
        let v = a.follow(7, 0.0, 0.016, 10.0);
        assert!(v < 1.0 && v > 0.0);
    }

    #[test]
    fn ids_differ() {
        assert_ne!(hash_id("a", 1), hash_id("a", 2));
        assert_ne!(hash_id("a", 1), hash_id("b", 1));
        assert_eq!(hash_id("a", 1), hash_id("a", 1));
    }

    #[test]
    fn easing_endpoints() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(smoothstep(0.5), 0.5);
    }
}
