//! # input - o que o jogador apertou neste quadro
//!
//! A biblioteca separa **ler o teclado/mouse** (feito pelo Windows, modulo `sys`) de
//! **usar o resultado** (os widgets). Os widgets so enxergam um [`InputFrame`]: uma foto das
//! teclas do quadro atual, ja com "deteccao de borda" e repeticao. Por isso e possivel testar
//! a interface inteira sem o jogo, simulando um `InputFrame` na mao.

use crate::geom::Vec2;

/// Transforma "tecla esta apertada" em "tecla foi apertada agora", com repeticao opcional
/// enquanto a tecla fica segurada (como a repeticao de um editor de texto).
///
/// Precisa ser consultado **todo quadro**: se so olhassemos quando o painel abre, uma tecla que
/// ja estava apertada contaria como "recem apertada".
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyEdge {
    was_down: bool,
    held_for: f32,
}

impl KeyEdge {
    /// Atraso antes da repeticao comecar (s).
    pub const DELAY: f32 = 0.38;
    /// Intervalo entre repeticoes (s).
    pub const INTERVAL: f32 = 0.06;

    /// `down` = a tecla esta apertada agora. Devolve `true` no quadro do aperto e, com
    /// `repeat`, de novo a cada `INTERVAL` depois de `DELAY` segurada.
    pub fn update(&mut self, down: bool, dt: f32, repeat: bool) -> bool {
        let was = self.was_down;
        self.was_down = down;
        if !down {
            self.held_for = 0.0;
            return false;
        }
        if !was {
            self.held_for = 0.0;
            return true;
        }
        if !repeat {
            return false;
        }
        self.held_for += dt;
        if self.held_for >= Self::DELAY {
            self.held_for -= Self::INTERVAL;
            return true;
        }
        false
    }
}

/// Foto das entradas de UM quadro. O `Default` e "nada apertado".
#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    /// A tecla que abre/fecha o painel (F6 por padrao) foi apertada neste quadro.
    pub toggle: bool,
    /// A tecla que esconde/mostra todo o HUD (F7 por padrao) foi apertada.
    pub hide: bool,
    /// F8: liga/desliga as texturas do jogo.
    pub textures: bool,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// Enter / Espaco: ativa a linha.
    pub enter: bool,
    pub escape: bool,
    pub tab: bool,
    pub page_up: bool,
    pub page_down: bool,
    pub home: bool,
    pub end: bool,
    /// Backspace (com repeticao) - apaga uma letra num campo de texto.
    pub backspace: bool,
    /// Shift segurado: passo x10 nos sliders.
    pub shift: bool,
    /// Ctrl segurado: passo x0,1 (ajuste fino).
    pub ctrl: bool,
    /// Letras digitadas neste quadro (para campos de texto).
    pub typed: Vec<char>,
    /// Posicao do mouse em **pixels reais da tela** (`None` = cursor invisivel/indisponivel).
    pub mouse: Option<Vec2>,
    /// O cursor do sistema nao esta visivel: a biblioteca desenha um cursor proprio na posicao `mouse`.
    pub software_cursor: bool,
    pub mouse_down: bool,
    pub mouse_pressed: bool,
    pub mouse_released: bool,
    /// Rodinha: positivo = para cima. Unidade = "cliques" da rodinha.
    pub wheel: f32,
}

impl InputFrame {
    /// Alguma tecla de navegacao foi usada? (serve para esconder o destaque do mouse)
    pub fn any_nav(&self) -> bool {
        self.up || self.down || self.left || self.right || self.enter || self.page_up || self.page_down || self.home || self.end || self.tab
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_fires_once_without_repeat() {
        let mut k = KeyEdge::default();
        assert!(k.update(true, 0.016, false));
        for _ in 0..100 {
            assert!(!k.update(true, 0.016, false));
        }
        assert!(!k.update(false, 0.016, false));
        assert!(k.update(true, 0.016, false));
    }

    #[test]
    fn repeat_starts_after_delay_and_repeats() {
        let mut k = KeyEdge::default();
        assert!(k.update(true, 0.016, true));
        let mut hits = 0;
        let mut t = 0.0;
        while t < 1.0 {
            if k.update(true, 0.016, true) {
                hits += 1;
                assert!(t >= KeyEdge::DELAY - 0.02, "repetiu cedo demais em t={t}");
            }
            t += 0.016;
        }
        // ~ (1.0 - 0.38) / 0.06 ~= 10 repeticoes
        assert!((8..=12).contains(&hits), "repeticoes: {hits}");
    }

    #[test]
    fn key_already_down_when_polling_starts_counts_as_new_once() {
        let mut k = KeyEdge::default();
        // primeira consulta com a tecla ja apertada: conta como aperto (borda) uma vez so
        assert!(k.update(true, 0.016, false));
        assert!(!k.update(true, 0.016, false));
    }
}
