//! # draw - a lista de desenho e o "pincel" (`Painter`)
//!
//! O HUD nao chama a engine direto a cada retangulo. Primeiro **grava** tudo numa
//! [`DrawList`] (uma lista de comandos em pixels reais) e so no fim do quadro essa lista e
//! enviada ao jogo. Isso traz tres vantagens:
//!
//! 1. **Ordem e camadas**: o fundo de um grupo pode ser inserido *depois* de saber a altura do
//!    conteudo (`Painter::insert_at`), sem precisar medir tudo antes.
//! 2. **Testabilidade**: os testes (e o `preview`) leem a lista sem precisar do jogo.
//! 3. **Velocidade**: a engine so recebe o que realmente aparece (recortado pela area visivel).
//!
//! O [`Painter`] recebe medidas em **pixels virtuais** (1080 de altura = 1.0), converte para
//! pixels reais, alinha tudo ao pixel (bordas nitidas), recorta pela area de clip e emite
//! comandos. Cantos arredondados usam o modulo [`crate::shape`].

use crate::color::Color;
use crate::geom::Rect;
use crate::shape::{self, Span};

/// Um comando de desenho, **ja em pixels reais** da tela.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// Retangulo cheio. A cor ja leva a opacidade final.
    Rect { x: f32, y: f32, w: f32, h: f32, color: Color },
    /// Pedaco de uma textura do jogo: destino em pixels, recorte (`u, v, uw, vh`) de 0 a 1 e tinta.
    Tex { skin: Skin, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32, uw: f32, vh: f32, color: Color },
    /// Texto com o canto superior esquerdo em `(x, y)`. `size` = altura da linha em pixels.
    Text { x: f32, y: f32, text: String, color: Color, size: f32, bold: bool },
}

/// Texturas de interface do jogo (`/Game/BrickRigs/UI/Textures/Brushes/T_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Button,
    Title,
    Slider,
    Background,
    BorderFilled,
}

impl Skin {
    pub const ALL: [Skin; 5] = [Skin::Button, Skin::Title, Skin::Slider, Skin::Background, Skin::BorderFilled];

    /// Nome do objeto `Texture2D` no jogo.
    pub fn texture_name(self) -> &'static str {
        match self {
            Skin::Button => "T_Button",
            Skin::Title => "T_Title",
            Skin::Slider => "T_Slider",
            Skin::Background => "T_Background",
            Skin::BorderFilled => "T_Border_Filled",
        }
    }
}

/// Margem do recorte em 9 partes dos pinceis do jogo (`BrushStyles.Margin`).
const SLICE_UV: f32 = 0.3;
/// Canto do pincel em pixels virtuais: 0,3 x 64 unidades x escala 0,5625 (1080p).
const SLICE_CORNER: f32 = 10.8;

/// A lista de comandos de um quadro.
#[derive(Default, Debug)]
pub struct DrawList {
    pub cmds: Vec<Cmd>,
}

impl DrawList {
    pub fn new() -> DrawList {
        DrawList { cmds: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.cmds.clear();
    }

    pub fn len(&self) -> usize {
        self.cmds.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }

    /// Quantos comandos sao retangulos / textos (diagnostico de desempenho).
    pub fn counts(&self) -> (usize, usize) {
        let rects = self.cmds.iter().filter(|c| !matches!(c, Cmd::Text { .. })).count();
        (rects, self.cmds.len() - rects)
    }
}

/// Quem sabe medir texto (a engine, ou um falso nos testes).
///
/// `size_px` e a **altura da linha** em pixels reais. Devolve `(largura, altura)` em pixels reais.
pub trait TextMeasure {
    fn measure(&mut self, text: &str, size_px: f32, bold: bool) -> (f32, f32);
}

/// Medidor aproximado para testes e previews: cada letra ocupa ~0,5 da altura.
pub struct FakeMeasure;

impl TextMeasure for FakeMeasure {
    fn measure(&mut self, text: &str, size_px: f32, bold: bool) -> (f32, f32) {
        let per = if bold { 0.56 } else { 0.5 };
        (text.chars().count() as f32 * size_px * per, size_px)
    }
}

/// Alinhamento horizontal do texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Area recortada, em pixels reais inteiros: `(x0, y0, x1, y1)`, `x1`/`y1` exclusivos.
pub type PxClip = (i32, i32, i32, i32);

/// O pincel de UM quadro. Cria-se no inicio e descarta-se no fim.
pub struct Painter<'a> {
    pub list: &'a mut DrawList,
    measure: &'a mut dyn TextMeasure,
    /// virtual -> real
    pub k: f32,
    /// opacidade geral (animacao de fade): 0.0 a 1.0
    pub alpha: f32,
    /// anti-serrilhado nos cantos?
    pub aa: bool,
    /// cantos arredondados? (`false` = tudo reto, o mais leve possivel)
    pub rounded: bool,
    /// desenhar com as texturas do jogo?
    pub skins: bool,
    clips: Vec<PxClip>,
    spans: Vec<Span>,
}

impl<'a> Painter<'a> {
    pub fn new(list: &'a mut DrawList, measure: &'a mut dyn TextMeasure, k: f32) -> Painter<'a> {
        Painter { list, measure, k: k.max(0.05), alpha: 1.0, aa: true, rounded: true, skins: false, clips: Vec::new(), spans: Vec::new() }
    }

    // ---------------------------------------------------------------- conversao

    /// Pixels virtuais -> pixels reais inteiros.
    pub fn px(&self, v: f32) -> i32 {
        (v * self.k).round() as i32
    }

    /// Retangulo virtual -> `(x, y, w, h)` em pixels inteiros. Usa as bordas (arredondadas)
    /// e nao a largura, para dois retangulos vizinhos nunca deixarem fresta nem se sobreporem.
    pub fn snap(&self, r: Rect) -> (i32, i32, i32, i32) {
        let x0 = (r.x * self.k).round() as i32;
        let y0 = (r.y * self.k).round() as i32;
        let x1 = ((r.x + r.w) * self.k).round() as i32;
        let y1 = ((r.y + r.h) * self.k).round() as i32;
        (x0, y0, x1 - x0, y1 - y0)
    }

    // ---------------------------------------------------------------- clip

    /// Passa a desenhar so dentro de `r` (cruzado com o clip anterior). Use com [`Painter::pop_clip`].
    pub fn push_clip(&mut self, r: Rect) {
        let (x, y, w, h) = self.snap(r);
        let mut c = (x, y, x + w, y + h);
        if let Some(p) = self.clips.last() {
            c = (c.0.max(p.0), c.1.max(p.1), c.2.min(p.2), c.3.min(p.3));
        }
        self.clips.push(c);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// Suspende o clip (para blocos que sao desenhados em (0, 0) e **movidos** depois, como os
    /// cartoes). Devolva com [`Painter::restore_clips`].
    pub fn suspend_clips(&mut self) -> Vec<PxClip> {
        std::mem::take(&mut self.clips)
    }

    pub fn restore_clips(&mut self, clips: Vec<PxClip>) {
        self.clips = clips;
    }

    /// Area de clip atual em pixels reais.
    pub fn clip_px(&self) -> Option<PxClip> {
        self.clips.last().copied()
    }

    /// Esta area (virtual) esta totalmente fora do clip? (para pular widgets invisiveis)
    pub fn is_culled(&self, r: Rect) -> bool {
        match self.clips.last() {
            None => false,
            Some(c) => {
                let (x, y, w, h) = self.snap(r);
                x >= c.2 || y >= c.3 || x + w <= c.0 || y + h <= c.1
            }
        }
    }

    // ---------------------------------------------------------------- primitivas

    fn emit(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        let (mut x0, mut y0, mut x1, mut y1) = (x, y, x + w, y + h);
        if let Some(c) = self.clips.last() {
            x0 = x0.max(c.0);
            y0 = y0.max(c.1);
            x1 = x1.min(c.2);
            y1 = y1.min(c.3);
        }
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let color = color.mul_alpha(self.alpha);
        if color.a == 0 {
            return;
        }
        self.list.cmds.push(Cmd::Rect { x: x0 as f32, y: y0 as f32, w: (x1 - x0) as f32, h: (y1 - y0) as f32, color });
    }

    /// Retangulo reto e cheio.
    pub fn fill(&mut self, r: Rect, color: Color) {
        let (x, y, w, h) = self.snap(r);
        if w > 0 && h > 0 {
            self.emit(x, y, w, h, color);
        }
    }

    /// Retangulo com cantos arredondados (`radius` em pixels virtuais).
    pub fn round(&mut self, r: Rect, radius: f32, color: Color) {
        let (x, y, w, h) = self.snap(r);
        self.round_px(x, y, w, h, self.px(radius), color);
    }

    fn round_px(&mut self, x: i32, y: i32, w: i32, h: i32, rpx: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let rpx = if self.rounded { rpx } else { 0 };
        let mut spans = std::mem::take(&mut self.spans);
        spans.clear();
        shape::round_rect(x, y, w, h, rpx, self.aa, &mut spans);
        for s in &spans {
            let c = if s.cover == 255 { color } else { color.mul_alpha(s.cover as f32 / 255.0) };
            self.emit(s.x, s.y, s.w, s.h, c);
        }
        self.spans = spans;
    }

    /// Retangulo arredondado com borda de `bw` pixels virtuais (a borda fica por dentro).
    ///
    /// E desenhado como "forma grande na cor da borda + forma menor na cor do preenchimento".
    pub fn border(&mut self, r: Rect, radius: f32, bw: f32, border: Color, fill: Color) {
        let (x, y, w, h) = self.snap(r);
        let b = self.px(bw).max(1);
        let rpx = self.px(radius);
        self.round_px(x, y, w, h, rpx, border);
        // o miolo nao precisa de anti-serrilhado: a borda fina e escura esconde os degraus
        // (e isso corta quase metade dos retangulos enviados ao jogo)
        let aa = self.aa;
        self.aa = false;
        self.round_px(x + b, y + b, w - 2 * b, h - 2 * b, (rpx - b).max(0), fill);
        self.aa = aa;
    }

    /// Sombra suave: o mesmo retangulo deslocado `(dx, dy)`, numa cor escura.
    pub fn shadow(&mut self, r: Rect, radius: f32, dx: f32, dy: f32, color: Color) {
        self.round(r.translate(dx, dy), radius, color);
    }

    /// Face de botao no estilo do jogo: contorno preto com **sombra** para baixo/direita, o
    /// preenchimento e um filete claro no topo.
    ///
    /// Para gastar poucos retangulos, o anti-serrilhado so e usado onde o olho percebe: no
    /// preenchimento **claro** (contra o contorno preto) e no contorno das caixas **grandes** (que
    /// ficam sobre o cenario). Formas escuras sobre fundo escuro usam degraus simples.
    pub fn face(&mut self, r: Rect, radius: f32, highlight: Color, fill: Color) {
        self.face_as(Skin::Button, r, radius, highlight, fill);
    }

    /// Como [`Painter::face`], dizendo qual textura do jogo usar quando `skins` esta ligado.
    pub fn face_as(&mut self, skin: Skin, r: Rect, radius: f32, highlight: Color, fill: Color) {
        if self.skins {
            // a textura ja traz contorno, sombra e brilho; a tinta desfaz o escurecimento dela
            let tint = fill.scale_linear(1.0 / crate::theme::SHADE);
            self.nine_slice(skin, Rect::new(r.x - 1.0, r.y - 1.0, r.w + 3.0, r.h + 3.0), tint);
            return;
        }
        let aa = self.aa;
        let light = fill.r.max(fill.g).max(fill.b) > 90;
        let big = radius >= 7.0;
        if fill.a < 250 {
            // translucido: nada de preto por baixo (escureceria o fundo); so a sombra nas bordas
            self.aa = aa && big;
            self.round(r, radius, fill);
            let black = Color::rgba(0, 0, 0, fill.a);
            self.fill(Rect::new(r.x + radius, r.bottom(), r.w - 2.0 * radius, 2.0), black);
            self.fill(Rect::new(r.right(), r.y + radius, 2.0, r.h - 2.0 * radius), black);
        } else {
            // contorno de 1 px + 1 px a mais embaixo/direita (a sombra) num unico desenho
            self.aa = aa && big;
            self.round(Rect::new(r.x - 1.0, r.y - 1.0, r.w + 3.0, r.h + 3.0), radius + 1.0, Color::rgb(0, 0, 0));
            self.aa = aa && light;
            self.round(r, radius, fill);
        }
        self.aa = aa;
        if highlight != fill {
            self.fill(Rect::new(r.x + radius, r.y, r.w - 2.0 * radius, 1.0), highlight);
        }
    }

    /// Desenha a textura `skin` esticada em `r` sem deformar os cantos (9 partes).
    pub fn nine_slice(&mut self, skin: Skin, r: Rect, color: Color) {
        let (x, y, w, h) = self.snap(r);
        let color = color.mul_alpha(self.alpha);
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        let c = self.px(SLICE_CORNER).min(w / 2).min(h / 2).max(0);
        let xs = [x, x + c, x + w - c, x + w];
        let ys = [y, y + c, y + h - c, y + h];
        let uv = [0.0, SLICE_UV, 1.0 - SLICE_UV, 1.0];
        for j in 0..3 {
            for i in 0..3 {
                let (x0, x1, y0, y1) = (xs[i], xs[i + 1], ys[j], ys[j + 1]);
                let (mut a, mut b, mut d, mut e) = (x0, y0, x1, y1);
                if let Some(cl) = self.clips.last() {
                    a = a.max(cl.0);
                    b = b.max(cl.1);
                    d = d.min(cl.2);
                    e = e.min(cl.3);
                }
                if d <= a || e <= b {
                    continue;
                }
                // o recorte pelo clip tambem recorta a textura, na mesma proporcao
                let (du, dv) = (uv[i + 1] - uv[i], uv[j + 1] - uv[j]);
                let u = uv[i] + du * (a - x0) as f32 / (x1 - x0) as f32;
                let v = uv[j] + dv * (b - y0) as f32 / (y1 - y0) as f32;
                let uw = du * (d - a) as f32 / (x1 - x0) as f32;
                let vh = dv * (e - b) as f32 / (y1 - y0) as f32;
                self.list.cmds.push(Cmd::Tex { skin, x: a as f32, y: b as f32, w: (d - a) as f32, h: (e - b) as f32, u, v, uw, vh, color });
            }
        }
    }

    /// Listras diagonais (como os botoes desativados do menu) dentro de `r`.
    pub fn stripes(&mut self, r: Rect, color: Color, period: f32, width: f32) {
        let (x, y, w, h) = self.snap(r);
        let (p, sw) = (self.px(period).max(4), self.px(width).max(2));
        let step = self.px(3.0).max(2);
        let mut row = 0;
        while row < h {
            let rh = step.min(h - row);
            // cada linha comeca um pouco mais a esquerda: inclina as listras 45 graus
            let mut sx = x - (row % p) - p;
            while sx < x + w {
                let a = sx.max(x);
                let b = (sx + sw).min(x + w);
                if b > a {
                    self.emit(a, y + row, b - a, rh, color);
                }
                sx += p;
            }
            row += step;
        }
    }

    /// Desenha um [`crate::icons::Icon`] num quadrado de lado `size` com canto em `(x, y)`.
    pub fn icon(&mut self, x: f32, y: f32, size: f32, icon: crate::icons::Icon, color: Color) {
        let (px, py, n) = (self.px(x), self.px(y), self.px(size));
        for r in crate::icons::raster(icon, n, self.aa).iter() {
            let c = if r.cover == 255 { color } else { color.mul_alpha(r.cover as f32 / 255.0) };
            self.emit(px + r.x, py + r.y, r.w, 1, c);
        }
    }

    // ---------------------------------------------------------------- texto

    /// Largura (em pixels **virtuais**) do texto com a altura de linha `size` (virtual).
    pub fn text_width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let (w, _) = self.measure.measure(text, size * self.k, bold);
        w / self.k
    }

    /// Escreve `text` numa linha dentro de `r`, centralizado na vertical e alinhado na
    /// horizontal. Se nao couber na largura, corta e poe "...". Devolve `false` se o texto
    /// nao foi desenhado (vazio, ou fora da area de clip).
    pub fn text(&mut self, r: Rect, text: &str, size: f32, color: Color, align: Align, bold: bool) -> bool {
        if text.is_empty() || r.w <= 0.0 {
            return false;
        }
        let size_px = size * self.k;
        let max_w = r.w * self.k;
        let (mut tw, th) = self.measure.measure(text, size_px, bold);
        let mut shown: std::borrow::Cow<str> = std::borrow::Cow::Borrowed(text);
        if tw > max_w {
            let mut chars: Vec<char> = text.chars().collect();
            let mut guard = 0;
            while tw > max_w && chars.len() > 1 && guard < 80 {
                chars.pop();
                guard += 1;
                let mut t: String = chars.iter().collect();
                t.push_str("...");
                tw = self.measure.measure(&t, size_px, bold).0;
                shown = std::borrow::Cow::Owned(t);
            }
        }
        let left = r.x * self.k;
        let x = match align {
            Align::Left => left,
            Align::Center => left + (max_w - tw) * 0.5,
            Align::Right => left + max_w - tw,
        };
        let y = r.y * self.k + (r.h * self.k - th) * 0.5;
        // alinhado ao pixel: texto nao "treme" quando o painel anima
        let (x, y) = (x.round(), y.round());
        if let Some(c) = self.clips.last() {
            // so desenha se couber inteiro na area visivel (evita texto vazando do painel)
            if x < c.0 as f32 || y < c.1 as f32 || x + tw > c.2 as f32 + 0.5 || y + th > c.3 as f32 + 0.5 {
                return false;
            }
        }
        let color = color.mul_alpha(self.alpha);
        if color.a == 0 {
            return false;
        }
        self.list.cmds.push(Cmd::Text { x, y, text: shown.into_owned(), color, size: size_px, bold });
        true
    }

    // ---------------------------------------------------------------- camadas

    /// Marca o ponto atual da lista. Depois, [`Painter::insert_at`] desenha "por baixo" de tudo
    /// o que foi gravado desde a marca.
    pub fn mark(&self) -> usize {
        self.list.cmds.len()
    }

    /// Desloca em `(dx, dy)` **pixels reais** tudo o que foi gravado desde `mark`.
    /// Serve para posicionar um bloco (ex.: um cartao no canto da tela) depois de conhecer o
    /// seu tamanho: desenha-se em (0, 0) e move-se no fim, sempre em passos de pixel inteiro.
    pub fn translate_since(&mut self, mark: usize, dx: i32, dy: i32) {
        let mark = mark.min(self.list.cmds.len());
        for c in self.list.cmds[mark..].iter_mut() {
            match c {
                Cmd::Rect { x, y, .. } | Cmd::Text { x, y, .. } | Cmd::Tex { x, y, .. } => {
                    *x += dx as f32;
                    *y += dy as f32;
                }
            }
        }
    }

    /// Executa `f` e coloca o que ele desenhar **antes** dos comandos gravados desde `mark`.
    /// Assim da para desenhar o fundo de um grupo depois de saber sua altura.
    pub fn insert_at(&mut self, mark: usize, f: impl FnOnce(&mut Painter)) {
        let mark = mark.min(self.list.cmds.len());
        let tail = self.list.cmds.split_off(mark);
        f(self);
        self.list.cmds.extend(tail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_painter<'a>(l: &'a mut DrawList, m: &'a mut FakeMeasure, k: f32) -> Painter<'a> {
        Painter::new(l, m, k)
    }

    #[test]
    fn snap_has_no_gaps_between_neighbours() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let p = new_painter(&mut l, &mut m, 1.37);
        let a = p.snap(Rect::new(0.0, 0.0, 10.3, 5.0));
        let b = p.snap(Rect::new(10.3, 0.0, 7.1, 5.0));
        assert_eq!(a.0 + a.2, b.0); // fim de A = inicio de B
    }

    #[test]
    fn clip_cuts_rects() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.push_clip(Rect::new(10.0, 10.0, 20.0, 20.0));
            p.fill(Rect::new(0.0, 0.0, 100.0, 100.0), Color::rgb(1, 2, 3));
            p.fill(Rect::new(50.0, 50.0, 5.0, 5.0), Color::rgb(1, 2, 3)); // fora: some
            p.pop_clip();
        }
        assert_eq!(l.cmds.len(), 1);
        assert_eq!(l.cmds[0], Cmd::Rect { x: 10.0, y: 10.0, w: 20.0, h: 20.0, color: Color::rgb(1, 2, 3) });
    }

    #[test]
    fn alpha_multiplies() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.alpha = 0.5;
            p.fill(Rect::new(0.0, 0.0, 4.0, 4.0), Color::rgb(9, 9, 9));
        }
        match &l.cmds[0] {
            Cmd::Rect { color, .. } => assert_eq!(color.a, 128),
            _ => panic!(),
        }
    }

    #[test]
    fn text_is_ellipsized_and_aligned() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            // cada letra = 10 px (tamanho 20); caixa de 100 px cabe 10 letras
            assert!(p.text(Rect::new(0.0, 0.0, 100.0, 20.0), "abcdefghijklmnopqrstuvwxyz", 20.0, Color::rgb(255, 255, 255), Align::Left, false));
            assert!(p.text(Rect::new(0.0, 0.0, 100.0, 20.0), "ab", 20.0, Color::rgb(255, 255, 255), Align::Center, false));
            assert!(p.text(Rect::new(0.0, 0.0, 100.0, 20.0), "ab", 20.0, Color::rgb(255, 255, 255), Align::Right, false));
        }
        let xs: Vec<(f32, String)> = l
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Text { x, text, .. } => Some((*x, text.clone())),
                _ => None,
            })
            .collect();
        assert!(xs[0].1.ends_with("..."));
        assert!(xs[0].1.chars().count() <= 10);
        assert_eq!(xs[1].0, 40.0); // (100-20)/2
        assert_eq!(xs[2].0, 80.0);
    }

    #[test]
    fn text_outside_clip_is_dropped() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let mut p = new_painter(&mut l, &mut m, 1.0);
        p.push_clip(Rect::new(0.0, 0.0, 100.0, 30.0));
        assert!(p.text(Rect::new(0.0, 0.0, 100.0, 20.0), "ok", 20.0, Color::rgb(1, 1, 1), Align::Left, false));
        assert!(!p.text(Rect::new(0.0, 20.0, 100.0, 20.0), "cortado", 20.0, Color::rgb(1, 1, 1), Align::Left, false));
    }

    #[test]
    fn insert_at_puts_commands_below() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let mut p = new_painter(&mut l, &mut m, 1.0);
        let mk = p.mark();
        p.fill(Rect::new(0.0, 0.0, 2.0, 2.0), Color::rgb(1, 0, 0)); // conteudo
        p.insert_at(mk, |p| p.fill(Rect::new(0.0, 0.0, 9.0, 9.0), Color::rgb(0, 0, 1))); // fundo
        match (&p.list.cmds[0], &p.list.cmds[1]) {
            (Cmd::Rect { color: a, .. }, Cmd::Rect { color: b, .. }) => {
                assert_eq!(a.b, 1); // primeiro: o fundo (azul), inserido por baixo
                assert_eq!(b.r, 1); // depois: o conteudo (vermelho)
            }
            _ => panic!(),
        }
    }

    #[test]
    fn dark_faces_are_cheap_and_translucent_ones_have_no_black_backing() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.face(Rect::new(0.0, 0.0, 300.0, 33.0), 6.0, Color::hex(0x4C4E54), Color::hex(0x3E4046));
        }
        assert!(l.len() <= 22, "face escura usa {} retangulos", l.len());
        l.clear();
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.face(Rect::new(0.0, 0.0, 300.0, 100.0), 8.0, Color::hex(0x4C4E54), Color::rgba(10, 20, 30, 200));
        }
        // no miolo so existe o preenchimento translucido (nenhum preto por baixo)
        let black_in_middle = l.cmds.iter().any(|c| matches!(c, Cmd::Rect { x, y, w, h, color } if color.r == 0 && color.g == 0 && color.b == 0 && *x <= 150.0 && *x + *w > 150.0 && *y <= 50.0 && *y + *h > 50.0));
        assert!(!black_in_middle);
    }

    #[test]
    fn game_textures_use_nine_slices_and_respect_clip() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.skins = true;
            p.face(Rect::new(10.0, 10.0, 200.0, 40.0), 6.0, Color::hex(0x484A51), Color::hex(0x3E4046));
        }
        assert_eq!(l.len(), 9);
        // a tinta devolve (aprox.) a cor do estilo do jogo, #484A51
        match &l.cmds[4] {
            Cmd::Tex { color, u, uw, .. } => {
                assert!((color.r as i32 - 0x48).abs() <= 2 && (color.b as i32 - 0x51).abs() <= 2, "{color:?}");
                assert!((u - 0.3).abs() < 1e-5 && (uw - 0.4).abs() < 1e-5);
            }
            other => panic!("{other:?}"),
        }
        l.clear();
        {
            let mut p = new_painter(&mut l, &mut m, 1.0);
            p.skins = true;
            p.push_clip(Rect::new(0.0, 0.0, 100.0, 30.0));
            p.face(Rect::new(10.0, 10.0, 200.0, 40.0), 6.0, Color::hex(0x484A51), Color::hex(0x3E4046));
        }
        for c in &l.cmds {
            if let Cmd::Tex { x, y, w, h, u, v, uw, vh, .. } = c {
                assert!(*x + *w <= 100.0 && *y + *h <= 30.0);
                assert!(*u >= 0.0 && *v >= 0.0 && *u + *uw <= 1.0001 && *v + *vh <= 1.0001);
            }
        }
    }

    #[test]
    fn stripes_and_icons_stay_inside_their_box() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        {
            let mut p = new_painter(&mut l, &mut m, 1.25);
            p.stripes(Rect::new(10.0, 10.0, 100.0, 30.0), Color::rgb(1, 1, 1), 24.0, 12.0);
        }
        assert!(!l.is_empty());
        for c in &l.cmds {
            if let Cmd::Rect { x, y, w, h, .. } = c {
                assert!(*x >= 12.0 && *x + *w <= 138.0 && *y >= 12.0 && *y + *h <= 50.0, "{x} {y} {w} {h}");
            }
        }
        l.clear();
        let mut p = new_painter(&mut l, &mut m, 1.0);
        p.icon(5.0, 5.0, 24.0, crate::icons::Icon::Gear, Color::rgb(255, 255, 255));
        assert!(l.len() > 10);
    }

    #[test]
    fn rounded_off_makes_single_rect() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let mut p = new_painter(&mut l, &mut m, 1.0);
        p.rounded = false;
        p.round(Rect::new(0.0, 0.0, 50.0, 30.0), 6.0, Color::rgb(5, 5, 5));
        assert_eq!(p.list.len(), 1);
    }

    #[test]
    fn border_draws_outer_then_inner() {
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let mut p = new_painter(&mut l, &mut m, 1.0);
        p.rounded = false;
        p.border(Rect::new(0.0, 0.0, 50.0, 30.0), 0.0, 1.0, Color::rgb(1, 1, 1), Color::rgb(2, 2, 2));
        assert_eq!(p.list.len(), 2);
        match (&p.list.cmds[0], &p.list.cmds[1]) {
            (Cmd::Rect { w: w0, .. }, Cmd::Rect { w: w1, x, .. }) => {
                assert_eq!(*w0, 50.0);
                assert_eq!(*w1, 48.0);
                assert_eq!(*x, 1.0);
            }
            _ => panic!(),
        }
    }
}
