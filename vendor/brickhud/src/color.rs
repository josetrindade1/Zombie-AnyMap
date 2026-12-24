//! # color - cores
//!
//! O HUD inteiro trabalha com [`Color`]: vermelho, verde, azul e opacidade, cada um de 0 a 255,
//! **no mesmo formato que voce ve num editor de imagens** (sRGB, ex.: `#44454C`).
//!
//! ## Por que existe [`Color::to_linear`]?
//! O `DrawRect`/`DrawText` do `AHUD` recebem `FLinearColor`, isto e, cores em espaco **linear**.
//! Se passassemos `0x44 / 255` direto, a cor sairia bem mais clara do que a do jogo (o monitor
//! aplica a curva gama depois). Por isso convertemos de sRGB para linear antes de entregar a
//! cor a engine. Com isso o `#44454C` do codigo e o `#44454C` que aparece na tela sao o mesmo.
//! Se no seu jogo as cores aparecerem *escuras demais*, desligue a opcao `gamma` no `.ini`.

/// Cor sRGB com opacidade. Todos os campos vao de 0 a 255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// Cor opaca a partir de vermelho/verde/azul.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    /// Cor com opacidade.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    /// Cor opaca a partir de um numero hexadecimal `0xRRGGBB` (como no CSS).
    ///
    /// ```
    /// use brickhud::color::Color;
    /// assert_eq!(Color::hex(0x44454C), Color::rgb(0x44, 0x45, 0x4C));
    /// ```
    pub const fn hex(v: u32) -> Color {
        Color { r: ((v >> 16) & 0xFF) as u8, g: ((v >> 8) & 0xFF) as u8, b: (v & 0xFF) as u8, a: 255 }
    }

    /// Mesma cor com a opacidade trocada (`0.0` transparente ... `1.0` opaca).
    pub fn with_alpha(self, a: f32) -> Color {
        Color { a: (a.clamp(0.0, 1.0) * 255.0).round() as u8, ..self }
    }

    /// Multiplica a opacidade atual por `m` (usado nas animacoes de aparecer/sumir).
    pub fn mul_alpha(self, m: f32) -> Color {
        Color { a: ((self.a as f32) * m.clamp(0.0, 1.0)).round() as u8, ..self }
    }

    /// Multiplica a cor em espaco **linear** (como o jogo faz ao tingir uma textura).
    pub fn scale_linear(self, f: f32) -> Color {
        let ch = |v: u8| {
            let l = (srgb_to_linear(v as f32 / 255.0) * f).clamp(0.0, 1.0);
            let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0).round() as u8
        };
        Color { r: ch(self.r), g: ch(self.g), b: ch(self.b), a: self.a }
    }

    /// Opacidade de 0.0 a 1.0.
    pub fn alpha_f(self) -> f32 {
        self.a as f32 / 255.0
    }

    /// Mistura com `other`: `t = 0` devolve `self`, `t = 1` devolve `other`.
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: m(self.a, other.a) }
    }

    /// Clareia misturando com branco (`amount` de 0.0 a 1.0).
    pub fn lighten(self, amount: f32) -> Color {
        let a = self.a;
        let mut c = self.lerp(Color::rgb(255, 255, 255), amount);
        c.a = a;
        c
    }

    /// Escurece misturando com preto (`amount` de 0.0 a 1.0).
    pub fn darken(self, amount: f32) -> Color {
        let a = self.a;
        let mut c = self.lerp(Color::rgb(0, 0, 0), amount);
        c.a = a;
        c
    }

    /// Converte para os 4 `f32` do `FLinearColor` da Unreal: `[R, G, B, A]`.
    ///
    /// `gamma = true` aplica a conversao sRGB -> linear (recomendado, ver o topo do modulo).
    /// A opacidade nunca passa pela curva gama.
    pub fn to_linear(self, gamma: bool) -> [f32; 4] {
        let f = |v: u8| {
            let s = v as f32 / 255.0;
            if gamma {
                srgb_to_linear(s)
            } else {
                s
            }
        };
        [f(self.r), f(self.g), f(self.b), self.alpha_f()]
    }

    /// Le `"#RRGGBB"`, `"RRGGBB"`, `"#RRGGBBAA"` ou `"RRGGBBAA"` (maiusculas ou minusculas).
    ///
    /// ```
    /// use brickhud::color::Color;
    /// assert_eq!(Color::parse("#AA3D30"), Some(Color::rgb(0xAA, 0x3D, 0x30)));
    /// assert_eq!(Color::parse("aa3d3080"), Some(Color::rgba(0xAA, 0x3D, 0x30, 0x80)));
    /// assert_eq!(Color::parse("xyz"), None);
    /// ```
    pub fn parse(s: &str) -> Option<Color> {
        let t = s.trim().trim_start_matches('#');
        if !(t.len() == 6 || t.len() == 8) || !t.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
        let a = if t.len() == 8 { byte(6)? } else { 255 };
        Some(Color { r: byte(0)?, g: byte(2)?, b: byte(4)?, a })
    }

    /// O inverso de [`Color::parse`]: `"RRGGBBAA"` em maiusculas.
    pub fn to_hex(self) -> String {
        format!("{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
    }
}

/// Curva sRGB -> linear para um canal de 0.0 a 1.0.
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_parse_agree() {
        assert_eq!(Color::hex(0xC97929), Color::parse("#C97929").unwrap());
        assert_eq!(Color::parse("#12345").is_none(), true);
        assert_eq!(Color::rgb(1, 2, 3).to_hex(), "010203FF");
    }

    #[test]
    fn srgb_curve_endpoints_and_midpoint() {
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
        // 50% sRGB = ~21.4% linear (valor classico)
        assert!((srgb_to_linear(0.5) - 0.2140).abs() < 1e-3);
    }

    #[test]
    fn linear_keeps_alpha_untouched() {
        let l = Color::rgba(128, 128, 128, 128).to_linear(true);
        assert!((l[3] - 128.0 / 255.0).abs() < 1e-6);
        let no_gamma = Color::rgba(255, 0, 0, 255).to_linear(false);
        assert_eq!(no_gamma, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn lerp_and_alpha_ops() {
        let a = Color::rgb(0, 0, 0);
        let b = Color::rgb(200, 100, 50);
        assert_eq!(a.lerp(b, 0.5), Color::rgb(100, 50, 25));
        assert_eq!(b.with_alpha(0.5).a, 128);
        assert_eq!(b.with_alpha(0.5).mul_alpha(0.5).a, 64);
        assert_eq!(b.lighten(0.0), b);
    }
}
