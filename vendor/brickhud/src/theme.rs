//! # theme - cores e medidas do estilo Brick Rigs
//!
//! Todos os valores abaixo foram **medidos nas capturas de tela do menu do proprio jogo**
//! (pixel a pixel, ver `docs/03-ESTILO-VISUAL.md`). Para criar outro visual basta mudar um
//! `Theme` (ou partir de [`Theme::brick_rigs`] e trocar so o que quiser) e entrega-lo ao `Host`.

use crate::color::Color;

/// Cores e medidas usadas por todos os widgets.
#[derive(Clone, Debug)]
pub struct Theme {
    // ---------- cores ----------
    /// Barra de titulo / cabecalho de secao (`#44454C`).
    pub header: Color,
    /// Fundo dos grupos de linhas (`#2A2B30`).
    pub group: Color,
    /// Contorno escuro dos grupos e botoes (`#0F1012`).
    pub outline: Color,
    /// Botoes, trilhas de slider, toggle ligado (`#3E4046`).
    pub control: Color,
    /// Caixas de valor e controles desativados (`#1D1E21`).
    pub control_dark: Color,
    /// Preenchimento de slider e "bolinha" do toggle (`#828282`).
    pub fill: Color,
    /// Contorno do preenchimento (`#5A5A5A`).
    pub fill_edge: Color,
    /// Toggle desligado e botao "apagar" (`#AA3D30`).
    pub red: Color,
    /// Botao "restaurar padrao" e destaque de foco (`#C97929`).
    pub orange: Color,
    /// Texto normal.
    pub text: Color,
    /// Texto de linhas desativadas.
    pub text_dim: Color,
    /// Texto de campo vazio (placeholder).
    pub text_hint: Color,
    /// Texto laranja (opcoes "so do anfitriao" no menu original).
    pub text_orange: Color,
    /// Verde de "bom" (FPS alto, salvo com sucesso).
    pub good: Color,
    /// Amarelo de "atencao".
    pub warn: Color,
    /// Cor do foco do teclado.
    pub focus: Color,
    /// Filete claro por dentro dos botoes.
    pub highlight: Color,
    /// Fundo do painel de botoes (translucido, como no menu do Esc).
    pub panel: Color,

    // ---------- medidas (pixels virtuais) ----------
    /// Largura padrao da janela de configuracao.
    pub panel_w: f32,
    /// Altura de uma linha do menu.
    pub row_h: f32,
    /// Altura dos controles dentro da linha.
    pub ctrl_h: f32,
    /// Altura da barra de titulo / cabecalho de secao.
    pub header_h: f32,
    /// Raio dos cantos dos controles.
    pub radius: f32,
    /// Raio dos cantos de grupos e cabecalhos.
    pub radius_big: f32,
    /// Espaco interno dos grupos.
    pub pad: f32,
    /// Espaco entre blocos.
    pub gap: f32,
    /// Fracao da largura ocupada pelo rotulo (texto a esquerda).
    pub label_frac: f32,
    /// Largura da coluna dos tres pontinhos.
    pub dots_w: f32,
    /// Altura da barra de presets (rodape).
    pub bar_h: f32,
    /// Largura da barra de rolagem.
    pub scroll_w: f32,

    // ---------- texto (altura da linha, em pixels virtuais) ----------
    pub font_label: f32,
    pub font_header: f32,
    pub font_small: f32,

    // ---------- opcoes ----------
    /// Mostra os tres pontinhos "⋮" no fim de cada linha, como no jogo.
    pub row_dots: bool,
    /// Simula negrito desenhando o texto duas vezes (a fonte padrao da engine nao tem negrito).
    pub faux_bold: bool,
}

/// Quanto a textura dos botoes do jogo escurece a cor do estilo (medido nas capturas:
/// `#484A51` x 0,74 = `#3E4046`, o botao; `#959595` x 0,74 = `#828282`, a barra do slider).
pub const SHADE: f32 = 0.74;

/// Os seis estilos de interface do jogo, lidos dos objetos `BP_UIStyle_*`:
/// `(nome, Default, Selected, Highlight, Positive, Negative)`.
pub const GAME_STYLES: [(&str, u32, u32, u32, u32, u32); 6] = [
    ("Padrão", 0x484A51, 0x959595, 0xE68B30, 0x91BC44, 0xC24739),
    ("Azul", 0x5570E1, 0xAFB7EC, 0xE68B30, 0x91BC44, 0xC24739),
    ("Ciano", 0x55A68D, 0x98D3BF, 0xE68B30, 0x91BC44, 0xC24739),
    ("Cinza", 0x959595, 0x646464, 0xE68B30, 0x91BC44, 0xC24739),
    ("Laranja", 0xE68B30, 0xF0B694, 0xFFB100, 0x91BC44, 0xC24739),
    ("Violeta", 0x640D73, 0x82658B, 0xC668DD, 0x91BC44, 0xC24739),
];

impl Theme {
    /// O tema com as cores de um dos estilos do jogo (0 = Padrao; veja [`GAME_STYLES`]).
    pub fn with_style(mut self, style: usize) -> Theme {
        let (_, default, selected, highlight, positive, negative) = GAME_STYLES[style.min(GAME_STYLES.len() - 1)];
        if style == 0 {
            return self; // o padrao ja e o tema base (medido nas capturas)
        }
        self.control = Color::hex(default).scale_linear(SHADE);
        self.highlight = Color::hex(default);
        self.fill = Color::hex(selected).scale_linear(SHADE);
        self.orange = Color::hex(highlight).scale_linear(SHADE);
        self.focus = Color::hex(highlight);
        self.text_orange = Color::hex(highlight);
        self.good = Color::hex(positive);
        self.red = Color::hex(negative).scale_linear(SHADE);
        self
    }
    /// O visual do menu do Brick Rigs.
    pub fn brick_rigs() -> Theme {
        Theme {
            header: Color::hex(0x44454C),
            group: Color::hex(0x2A2B30),
            outline: Color::hex(0x0F1012),
            control: Color::hex(0x3E4046),
            control_dark: Color::hex(0x1D1E21),
            fill: Color::hex(0x828282),
            fill_edge: Color::hex(0x5A5A5A),
            red: Color::hex(0xAA3D30),
            orange: Color::hex(0xC97929),
            text: Color::hex(0xF4F4F4),
            text_dim: Color::hex(0x6E6F73),
            text_hint: Color::hex(0x76777C),
            text_orange: Color::hex(0xE08A2E),
            good: Color::hex(0x91BC44),
            warn: Color::hex(0xE6B04A),
            focus: Color::hex(0xE08A2E),
            highlight: Color::hex(0x484A51),
            panel: Color::rgba(0x2C, 0x30, 0x36, 225),

            panel_w: 1040.0,
            row_h: 43.0,
            ctrl_h: 33.0,
            header_h: 43.0,
            radius: 6.0,
            radius_big: 7.0,
            pad: 4.0,
            gap: 8.0,
            label_frac: 0.39,
            dots_w: 26.0,
            bar_h: 50.0,
            scroll_w: 7.0,

            font_label: 21.0,
            font_header: 24.5,
            font_small: 16.5,

            row_dots: true,
            faux_bold: true,
        }
    }
}

impl Default for Theme {
    fn default() -> Theme {
        Theme::brick_rigs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_reference_samples() {
        let t = Theme::brick_rigs();
        assert_eq!(t.header, Color::rgb(0x44, 0x45, 0x4C));
        assert_eq!(t.group, Color::rgb(0x2A, 0x2B, 0x30));
        assert_eq!(t.red, Color::rgb(0xAA, 0x3D, 0x30));
        assert_eq!(t.orange, Color::rgb(0xC9, 0x79, 0x29));
    }

    #[test]
    fn metrics_are_consistent() {
        let t = Theme::brick_rigs();
        assert!(t.ctrl_h < t.row_h);
        assert!(t.radius * 2.0 <= t.ctrl_h);
        assert!(t.label_frac > 0.2 && t.label_frac < 0.6);
    }
}
