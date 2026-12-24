//! # shape - retangulos arredondados feitos so com retangulos
//!
//! O `AHUD` do jogo so sabe desenhar **retangulos retos** (`DrawRect`). O menu do Brick Rigs,
//! porem, e todo de cantos arredondados e lisos. Este modulo resolve isso "rasterizando" o
//! canto: ele calcula, pixel a pixel, quanto do pixel esta dentro do circulo do canto e monta
//! uma lista de pequenos retangulos (`Span`) que, somados, desenham a forma.
//!
//! ```text
//!   raio 5, sem anti-serrilhado         raio 5, COM anti-serrilhado (aa)
//!       . . # # # # # #                     . o # # # # # #       # = pixel cheio
//!       . # # # # # # #                     o # # # # # # #       o = pixel parcial
//!       # # # # # # # #                     # # # # # # # #         (opacidade menor)
//! ```
//!
//! * Tudo em **pixels inteiros**: como o `DrawRect` aceita fracoes, uma borda em `y = 10.4`
//!   sairia borrada ou desigual. Alinhar ao pixel deixa as bordas nitidas ("lisas").
//! * O anti-serrilhado usa 4x4 amostras por pixel de canto e **so 3 niveis** de opacidade
//!   (25%, 50%, 75%): fica bem mais liso e ainda permite juntar retangulos vizinhos iguais,
//!   o que reduz as chamadas ao jogo.
//! * O resultado e uma lista; quem desenha (modulo `draw`) so recorta e envia.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Um retangulo em pixels inteiros com cobertura (0 = nada ... 255 = cheio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Cobertura do pixel: 255 = totalmente dentro da forma.
    pub cover: u8,
}

thread_local! {
    static MASKS: RefCell<HashMap<i32, Rc<Vec<u8>>>> = RefCell::new(HashMap::new());
}

/// Cobertura (0..=255) de cada pixel do canto superior esquerdo de um circulo de raio `r`.
/// Indice `row * r + col`. O resultado e guardado em cache (o raio quase nunca muda).
fn corner_mask(r: i32) -> Rc<Vec<u8>> {
    MASKS.with(|m| {
        if let Some(v) = m.borrow().get(&r) {
            return v.clone();
        }
        let n = r as usize;
        let mut mask = vec![0u8; n * n];
        const SS: i32 = 4; // amostras por eixo
        let rf = r as f32;
        for row in 0..n {
            for col in 0..n {
                let mut inside = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let px = col as f32 + (sx as f32 + 0.5) / SS as f32;
                        let py = row as f32 + (sy as f32 + 0.5) / SS as f32;
                        let (dx, dy) = (px - rf, py - rf);
                        if dx * dx + dy * dy <= rf * rf {
                            inside += 1;
                        }
                    }
                }
                mask[row * n + col] = ((inside * 255 + (SS * SS) / 2) / (SS * SS)) as u8;
            }
        }
        let rc = Rc::new(mask);
        m.borrow_mut().insert(r, rc.clone());
        rc
    })
}

/// Arredonda a cobertura para um dos niveis usados: 0 (some), 64, 128, 192 ou 255 (cheio).
fn quantize(c: u8) -> u8 {
    match c {
        0..=31 => 0,
        32..=95 => 64,
        96..=159 => 128,
        160..=223 => 192,
        _ => 255,
    }
}

/// Monta os retangulos de um retangulo arredondado.
///
/// * `x, y, w, h` - posicao e tamanho em **pixels inteiros**.
/// * `r` - raio do canto em pixels (limitado a metade do menor lado).
/// * `aa` - `true` = bordas suaves (mais retangulos); `false` = degraus de pixel, mais leve.
/// * `out` - os `Span`s sao **acrescentados** aqui (nao limpa o vetor).
///
/// ```
/// use brickhud::shape::round_rect;
/// let mut v = Vec::new();
/// round_rect(0, 0, 40, 20, 5, true, &mut v);
/// // o meio do retangulo e um unico bloco cheio
/// assert!(v.iter().any(|s| s.cover == 255 && s.w == 40));
/// ```
pub fn round_rect(x: i32, y: i32, w: i32, h: i32, r: i32, aa: bool, out: &mut Vec<Span>) {
    if w <= 0 || h <= 0 {
        return;
    }
    let r = r.min(w / 2).min(h / 2).max(0);
    if r == 0 {
        out.push(Span { x, y, w, h, cover: 255 });
        return;
    }
    let mask = corner_mask(r);
    let n = r as usize;

    // Para cada linha do canto superior: onde comeca o miolo cheio e quais pixels sao parciais.
    // Depois juntamos linhas consecutivas iguais para gastar menos chamadas.
    struct Row {
        solid: i32,
        partial: Vec<(i32, u8)>, // (coluna, cobertura)
    }
    let mut rows: Vec<Row> = Vec::with_capacity(n);
    for i in 0..n {
        let line = &mask[i * n..(i + 1) * n];
        let mut solid = r;
        let mut partial = Vec::new();
        for (j, &c) in line.iter().enumerate() {
            let q = if aa { quantize(c) } else if c >= 128 { 255 } else { 0 };
            if q == 255 {
                solid = j as i32;
                break;
            } else if q > 0 {
                partial.push((j as i32, q));
            }
        }
        rows.push(Row { solid, partial });
    }

    // ---- miolo cheio (uma fatia horizontal por grupo de linhas iguais) ----
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && rows[j].solid == rows[i].solid {
            j += 1;
        }
        let rh = (j - i) as i32;
        let inset = rows[i].solid;
        let sw = w - 2 * inset;
        if sw > 0 {
            out.push(Span { x: x + inset, y: y + i as i32, w: sw, h: rh, cover: 255 });
            out.push(Span { x: x + inset, y: y + h - i as i32 - rh, w: sw, h: rh, cover: 255 });
        }
        i = j;
    }
    // faixa central (entre os cantos de cima e de baixo): largura total
    let mid_h = h - 2 * r;
    if mid_h > 0 {
        out.push(Span { x, y: y + r, w, h: mid_h, cover: 255 });
    }

    // ---- pixels parciais (franja anti-serrilhada) ----
    if aa {
        // juntamos pixels da mesma coluna e mesma cobertura em linhas vizinhas
        let mut c = 0;
        while c < n {
            let mut i = 0;
            while i < n {
                let cov = rows[i].partial.iter().find(|(col, _)| *col == c as i32).map(|(_, q)| *q);
                if let Some(q) = cov {
                    let mut j = i + 1;
                    while j < n && rows[j].partial.iter().any(|(col, qq)| *col == c as i32 && *qq == q) {
                        j += 1;
                    }
                    let rh = (j - i) as i32;
                    let cx = c as i32;
                    // quatro cantos
                    out.push(Span { x: x + cx, y: y + i as i32, w: 1, h: rh, cover: q });
                    out.push(Span { x: x + w - 1 - cx, y: y + i as i32, w: 1, h: rh, cover: q });
                    out.push(Span { x: x + cx, y: y + h - i as i32 - rh, w: 1, h: rh, cover: q });
                    out.push(Span { x: x + w - 1 - cx, y: y + h - i as i32 - rh, w: 1, h: rh, cover: q });
                    i = j;
                } else {
                    i += 1;
                }
            }
            c += 1;
        }
    }
}

/// Soma dos pixels cobertos (cada `Span` pesa `largura * altura * cobertura/255`).
/// Serve para testes e para conferir que a forma tem o tamanho esperado.
pub fn covered_area(spans: &[Span]) -> f32 {
    spans.iter().map(|s| (s.w * s.h) as f32 * s.cover as f32 / 255.0).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raster(w: i32, h: i32, spans: &[Span]) -> Vec<f32> {
        let mut img = vec![0.0f32; (w * h) as usize];
        for s in spans {
            for yy in s.y..s.y + s.h {
                for xx in s.x..s.x + s.w {
                    assert!(xx >= 0 && yy >= 0 && xx < w && yy < h, "span fora da caixa: {:?}", s);
                    let p = &mut img[(yy * w + xx) as usize];
                    assert!(*p == 0.0, "pixel desenhado duas vezes em ({xx},{yy})");
                    *p = s.cover as f32 / 255.0;
                }
            }
        }
        img
    }

    #[test]
    fn radius_zero_is_one_rect() {
        let mut v = Vec::new();
        round_rect(3, 4, 10, 6, 0, true, &mut v);
        assert_eq!(v, vec![Span { x: 3, y: 4, w: 10, h: 6, cover: 255 }]);
    }

    #[test]
    fn empty_sizes_emit_nothing() {
        let mut v = Vec::new();
        round_rect(0, 0, 0, 10, 4, true, &mut v);
        round_rect(0, 0, 10, -1, 4, false, &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn no_overlaps_and_inside_box_for_many_sizes() {
        for &aa in &[false, true] {
            for r in 1..=12 {
                for &(w, h) in &[(2 * r, 2 * r), (60, 30), (31, 17), (80, 2 * r + 1)] {
                    let mut v = Vec::new();
                    round_rect(0, 0, w, h, r, aa, &mut v);
                    let _ = raster(w, h, &v); // os asserts dentro fazem o teste
                }
            }
        }
    }

    #[test]
    fn corners_are_cut_and_area_is_close_to_theory() {
        let (w, h, r) = (100, 40, 8);
        let mut v = Vec::new();
        round_rect(0, 0, w, h, r, true, &mut v);
        let img = raster(w, h, &v);
        // pixel do canto extremo fica vazio; o centro fica cheio
        assert_eq!(img[0], 0.0);
        assert_eq!(img[(w - 1) as usize], 0.0);
        assert_eq!(img[((h / 2) * w + w / 2) as usize], 1.0);
        // area teorica: retangulo menos os 4 cantos (r^2 * (1 - pi/4) cada)
        let theory = (w * h) as f32 - 4.0 * (r * r) as f32 * (1.0 - std::f32::consts::FRAC_PI_4);
        let got = covered_area(&v);
        assert!((got - theory).abs() < 4.0, "area {got} vs teoria {theory}");
    }

    #[test]
    fn mirror_symmetry() {
        let (w, h, r) = (50, 30, 6);
        let mut v = Vec::new();
        round_rect(0, 0, w, h, r, true, &mut v);
        let img = raster(w, h, &v);
        for yy in 0..h {
            for xx in 0..w {
                let a = img[(yy * w + xx) as usize];
                assert_eq!(a, img[(yy * w + (w - 1 - xx)) as usize]);
                assert_eq!(a, img[((h - 1 - yy) * w + xx) as usize]);
            }
        }
    }

    #[test]
    fn aa_costs_are_reasonable() {
        // Orcamento de chamadas: um botao tipico (raio 5) deve ficar abaixo de ~45 retangulos
        let mut v = Vec::new();
        round_rect(0, 0, 200, 31, 5, true, &mut v);
        assert!(v.len() <= 45, "retangulos: {}", v.len());
        let mut v2 = Vec::new();
        round_rect(0, 0, 200, 31, 5, false, &mut v2);
        assert!(v2.len() <= 12, "retangulos sem aa: {}", v2.len());
    }

    #[test]
    fn radius_is_clamped_to_half_of_smallest_side() {
        let mut v = Vec::new();
        round_rect(0, 0, 40, 10, 99, true, &mut v); // vira uma "pilula" de raio 5
        let _ = raster(40, 10, &v);
        assert!(covered_area(&v) < 400.0);
    }
}
