//! # ui - os widgets (modo imediato)
//!
//! A interface e **de modo imediato**: a cada quadro o seu codigo "descreve" a tela chamando
//! `ui.toggle(...)`, `ui.slider(...)`, e o `Ui` desenha o widget, trata teclado/mouse e devolve
//! `true` se o valor mudou. Nao ha objetos de widget para criar ou guardar:
//!
//! ```ignore
//! ui.section("Aparência", |ui| {
//!     if ui.toggle("Mostrar FPS", &mut self.show_fps) { /* mudou */ }
//!     ui.slider("Opacidade", &mut self.opacity, &SliderCfg::new(0.3, 1.0).step(0.05).percent());
//!     ui.segmented("Canto", &mut self.corner, &["Esq.", "Dir."]);
//! });
//! ```
//!
//! ## Como o teclado funciona
//! Cada widget "focavel" recebe um numero de ordem. `Cima/Baixo` movem o foco entre eles;
//! `Esquerda/Direita` ajustam o widget focado; `Enter` ativa. O foco fica sempre visivel
//! (a janela rola sozinha) e e desenhado com um contorno laranja que aparece suavemente.
//!
//! ## Como o mouse funciona (opcional)
//! Se o jogo mostrar o cursor, passar por cima foca, clicar ativa, arrastar move sliders e a
//! barra de rolagem, e a rodinha rola. Se o cursor estiver escondido, tudo continua no teclado.
//!
//! ## Layout
//! Sempre uma coluna: cada widget ocupa uma linha de `theme.row_h`. `section()` desenha o
//! cabecalho + o grupo (caixa escura) e `scroll_area()` cria a area rolavel. Coordenadas sao
//! pixels virtuais (veja `geom`).

use crate::anim::{self, hash_id, Anims};
use crate::color::Color;
use crate::draw::{Align, Painter, Skin};
use crate::geom::{Rect, Vec2};
use crate::icons::Icon;
use crate::input::InputFrame;
use crate::presets::PresetAction;
use crate::theme::Theme;

/// Canto da tela onde um cartao (`card`) fica ancorado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// `0..=3` -> canto (usado nas opcoes do `.ini`). Valores fora da faixa viram `TopLeft`.
    pub fn from_index(i: u32) -> Corner {
        match i {
            1 => Corner::TopRight,
            2 => Corner::BottomLeft,
            3 => Corner::BottomRight,
            _ => Corner::TopLeft,
        }
    }
}

/// Estilo de um botao.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Cinza escuro (Salvar, Carregar...).
    Normal,
    /// Vermelho (Apagar).
    Danger,
    /// Laranja (Restaurar padrao).
    Accent,
}

/// Como um slider/numero e mostrado e ajustado.
#[derive(Clone, Debug)]
pub struct SliderCfg {
    pub min: f32,
    pub max: f32,
    /// Passo do teclado e "grude" do mouse. `0` = continuo.
    pub step: f32,
    /// Casas decimais mostradas.
    pub decimals: usize,
    /// Texto depois do numero (`"%"`, `"s"`, `" m"`).
    pub suffix: &'static str,
    /// O valor mostrado e `valor * display_scale` (ex.: 100 para mostrar 0.5 como "50%").
    pub display_scale: f32,
    /// Se o valor for este, mostra o texto no lugar do numero (ex.: `(0.0, "Desligado")`).
    pub special: Option<(f32, &'static str)>,
}

impl SliderCfg {
    pub fn new(min: f32, max: f32) -> SliderCfg {
        SliderCfg { min, max, step: 0.0, decimals: 0, suffix: "", display_scale: 1.0, special: None }
    }
    pub fn step(mut self, s: f32) -> SliderCfg {
        self.step = s;
        self
    }
    pub fn decimals(mut self, d: usize) -> SliderCfg {
        self.decimals = d;
        self
    }
    pub fn suffix(mut self, s: &'static str) -> SliderCfg {
        self.suffix = s;
        self
    }
    /// Mostra `valor * 100` com `%` (o valor guardado continua de 0.0 a 1.0).
    pub fn percent(mut self) -> SliderCfg {
        self.display_scale = 100.0;
        self.suffix = "%";
        self
    }
    pub fn special(mut self, value: f32, text: &'static str) -> SliderCfg {
        self.special = Some((value, text));
        self
    }

    /// Texto mostrado para `v`.
    pub fn format(&self, v: f32) -> String {
        if let Some((sv, t)) = self.special {
            if (v - sv).abs() < 1e-4 {
                return t.to_string();
            }
        }
        format!("{:.*}{}", self.decimals, v * self.display_scale, self.suffix)
    }

    /// Prende `v` na faixa e no passo.
    pub fn snap(&self, v: f32) -> f32 {
        // (sem `clamp`: ele da panic se min > max, e um panic derruba o jogo inteiro)
        let (lo, hi) = if self.min <= self.max { (self.min, self.max) } else { (self.max, self.min) };
        let mut v = if v.is_finite() { v.max(lo).min(hi) } else { lo };
        if self.step > 0.0 {
            v = lo + ((v - lo) / self.step).round() * self.step;
            v = v.max(lo).min(hi);
            // evita 0.30000001: arredonda ao passo com poucas casas
            v = (v * 10000.0).round() / 10000.0;
        }
        v
    }
}

/// Estado que **sobrevive entre quadros** (foco, rolagem, animacoes...). Crie um uma vez e
/// passe o mesmo a cada `Ui::new`.
pub struct UiState {
    pub anims: Anims,
    /// Indice do widget focado (na ordem em que foram criados no quadro).
    pub focus: usize,
    pub scroll: f32,
    pub scroll_target: f32,
    pub content_h: f32,
    /// Texto do campo "nome do preset".
    pub preset_name: String,
    /// O campo de texto esta recebendo digitacao?
    pub editing: bool,
    /// O sistema consegue entregar letras digitadas? (senao o campo so alterna presets)
    pub can_type: bool,
    /// Animacoes ligadas? (`false` = tudo muda de uma vez)
    pub animate: bool,
    pub time: f32,
    focus_count: usize,
    section_starts: Vec<usize>,
    next_section_starts: Vec<usize>,
    bar_start: usize,
    next_bar_start: usize,
    last_content_focus: usize,
    drag: Option<u64>,
    sb_grab: Option<f32>,
    last_mouse: Option<Vec2>,
}

impl UiState {
    pub fn new() -> UiState {
        UiState {
            anims: Anims::new(),
            focus: 0,
            scroll: 0.0,
            scroll_target: 0.0,
            content_h: 0.0,
            preset_name: String::new(),
            editing: false,
            can_type: false,
            animate: true,
            time: 0.0,
            focus_count: 0,
            section_starts: Vec::new(),
            next_section_starts: Vec::new(),
            bar_start: usize::MAX,
            next_bar_start: usize::MAX,
            last_content_focus: 0,
            drag: None,
            sb_grab: None,
            last_mouse: None,
        }
    }

    /// Quantos widgets focaveis o ultimo quadro criou.
    pub fn focusable_count(&self) -> usize {
        self.focus_count
    }

    /// Volta rolagem/foco ao topo (usado ao abrir o painel).
    pub fn reset_view(&mut self) {
        self.scroll = 0.0;
        self.scroll_target = 0.0;
        self.focus = 0;
        self.editing = false;
        self.drag = None;
        self.sb_grab = None;
    }
}

impl Default for UiState {
    fn default() -> Self {
        UiState::new()
    }
}

/// Uma linha ja posicionada (uso interno dos widgets).
#[allow(dead_code)]
struct Row {
    full: Rect,
    ctrl: Rect,
    id: u64,
    idx: Option<usize>,
    focused: bool,
    hover: bool,
    enabled: bool,
}

/// O desenhista de interface de UM quadro.
pub struct Ui<'a> {
    pub p: Painter<'a>,
    pub theme: &'a Theme,
    st: &'a mut UiState,
    input: &'a InputFrame,
    pub dt: f32,
    /// Opacidade dos **fundos** (grupos, cabecalhos). Texto e controles ficam sempre opacos.
    pub opacity: f32,
    interactive: bool,
    mouse: Option<Vec2>,
    mouse_moved: bool,
    focus_moved: bool,
    // layout
    x: f32,
    y: f32,
    w: f32,
    view: Rect,
    scrolling: bool,
    enabled: bool,
    label_color: Option<Color>,
    counter: usize,
    widget_n: u64,
    on_text: &'static str,
    off_text: &'static str,
    card_icon: Option<Icon>,
    /// Mensagem curta de erro de desenho (so a primeira).
    pub warnings: Vec<String>,
}

const FOCUS_SPEED: f32 = 18.0;
const ANIM_SPEED: f32 = 16.0;

impl<'a> Ui<'a> {
    /// * `interactive` - `false` para telas so de exibicao (o mini-HUD): ignora teclado e mouse.
    pub fn new(p: Painter<'a>, theme: &'a Theme, st: &'a mut UiState, input: &'a InputFrame, dt: f32, interactive: bool) -> Ui<'a> {
        let k = p.k;
        let mouse = if interactive { input.mouse.map(|m| Vec2::new(m.x / k, m.y / k)) } else { None };
        let mouse_moved = match (mouse, st.last_mouse) {
            (Some(a), Some(b)) => (a.x - b.x).abs() > 0.5 || (a.y - b.y).abs() > 0.5,
            (Some(_), None) => true,
            _ => false,
        };
        if interactive {
            st.last_mouse = mouse;
            st.time += dt;
        }
        let mut ui = Ui {
            p,
            theme,
            st,
            input,
            dt,
            opacity: 1.0,
            interactive,
            mouse,
            mouse_moved,
            focus_moved: false,
            x: 0.0,
            y: 0.0,
            w: theme.panel_w,
            view: Rect::new(0.0, 0.0, 1.0e6, 1.0e6),
            scrolling: false,
            enabled: true,
            label_color: None,
            counter: 0,
            widget_n: 0,
            on_text: crate::lang::tr("Ligado", "On"),
            off_text: crate::lang::tr("Desligado", "Off"),
            card_icon: None,
            warnings: Vec::new(),
        };
        if interactive {
            ui.navigate();
        }
        ui
    }

    /// Troca os textos do toggle (ex.: `"On"`, `"Off"`).
    pub fn set_toggle_texts(&mut self, on: &'static str, off: &'static str) {
        self.on_text = on;
        self.off_text = off;
    }

    // ============================================================ navegacao

    fn navigate(&mut self) {
        let n = self.st.focus_count;
        if n == 0 {
            return;
        }
        self.st.focus = self.st.focus.min(n - 1);
        if self.st.editing {
            return;
        }
        let i = self.input;
        let old = self.st.focus;
        if i.down {
            self.st.focus = (self.st.focus + 1) % n;
        }
        if i.up {
            self.st.focus = (self.st.focus + n - 1) % n;
        }
        if i.home {
            self.st.focus = 0;
            self.st.scroll_target = 0.0;
        }
        if i.end {
            self.st.focus = n - 1;
        }
        if i.page_down {
            let cur = self.st.focus;
            self.st.focus = self.st.section_starts.iter().copied().find(|s| *s > cur && *s < n).unwrap_or(0);
        }
        if i.page_up {
            let cur = self.st.focus;
            self.st.focus = self.st.section_starts.iter().copied().rev().find(|s| *s < cur).unwrap_or(0);
        }
        if i.tab && self.st.bar_start < n {
            if self.st.focus >= self.st.bar_start {
                self.st.focus = self.st.last_content_focus.min(n - 1);
            } else {
                self.st.last_content_focus = self.st.focus;
                self.st.focus = self.st.bar_start;
            }
        }
        self.focus_moved = self.st.focus != old;
    }

    /// Rolagem para deixar a area `r` visivel (so quando o foco foi movido pelo teclado).
    fn ensure_visible(&mut self, r: Rect) {
        if !self.scrolling {
            return;
        }
        let margin = 10.0;
        let (top, bottom) = (r.y - margin, r.bottom() + margin);
        if top < self.view.y {
            self.st.scroll_target = (self.st.scroll - (self.view.y - top)).max(0.0);
        } else if bottom > self.view.bottom() {
            self.st.scroll_target = self.st.scroll + (bottom - self.view.bottom());
        }
    }

    fn hovering(&self, r: Rect) -> bool {
        match self.mouse {
            Some(m) => r.contains(m) && self.view.contains(m),
            None => false,
        }
    }

    fn clicked(&self, r: Rect) -> bool {
        self.input.mouse_pressed && self.hovering(r)
    }

    fn anim(&mut self, id: u64, target: f32, speed: f32) -> f32 {
        if self.st.animate {
            self.st.anims.follow(id, target, self.dt, speed)
        } else {
            self.st.anims.set(id, target);
            target
        }
    }

    fn bg(&self, c: Color) -> Color {
        c.mul_alpha(self.opacity)
    }

    fn next_id(&mut self, label: &str) -> u64 {
        self.widget_n += 1;
        hash_id(label, self.widget_n)
    }

    // ============================================================ layout / estrutura

    /// Espaco vertical em branco.
    pub fn space(&mut self, h: f32) {
        self.y += h;
    }

    /// **Widget proprio.** Reserva uma faixa de `height` pixels virtuais na coluna e entrega a
    /// area (`Rect`) e o [`Painter`] para voce desenhar o que quiser (retangulos, textos, cantos
    /// arredondados). Nao recebe foco nem teclado; serve para graficos, barras especiais, icones...
    ///
    /// ```ignore
    /// ui.custom(60.0, |p, r| {
    ///     p.round(r.inset(2.0), 6.0, Color::hex(0x2A2B30));
    ///     p.text(r, "Meu desenho", 20.0, Color::hex(0xF2F2F2), Align::Center, false);
    /// });
    /// ```
    pub fn custom(&mut self, height: f32, f: impl FnOnce(&mut Painter<'a>, Rect)) {
        let r = Rect::new(self.x, self.y, self.w, height);
        self.y += height;
        if !self.p.is_culled(r) {
            f(&mut self.p, r);
        }
    }

    /// Largura util atual.
    pub fn width(&self) -> f32 {
        self.w
    }

    /// Executa `f` com os widgets desativados (acinzentados, sem reagir a teclas).
    pub fn enabled<R>(&mut self, enabled: bool, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let old = self.enabled;
        self.enabled = old && enabled;
        let r = f(self);
        self.enabled = old;
        r
    }

    /// Executa `f` com os rotulos em laranja (como as opcoes "so do anfitriao" do menu original).
    pub fn accent_labels<R>(&mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let old = self.label_color;
        self.label_color = Some(self.theme.text_orange);
        let r = f(self);
        self.label_color = old;
        r
    }

    /// Barra larga e centralizada (titulo da janela ou cabecalho de secao).
    pub fn title(&mut self, text: &str) {
        let r = Rect::new(self.x, self.y, self.w, self.theme.header_h);
        self.y += self.theme.header_h;
        if self.p.is_culled(r) {
            return;
        }
        let t = self.theme;
        self.p.face_as(Skin::Title, r.inset_xy(1.0, 1.0), t.radius_big, self.bg(t.highlight), self.bg(t.header));
        let tr = r.inset_xy(10.0, 0.0);
        self.bold_text(tr, text, t.font_header, t.text, Align::Center);
    }

    /// Cabecalho + grupo de linhas. E assim que o menu do jogo organiza as opcoes.
    pub fn section<R>(&mut self, title: &str, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        if self.interactive {
            self.st.next_section_starts.push(self.counter);
        }
        self.title(title);
        self.y += 5.0;
        let t = self.theme;
        let top = self.y;
        let mark = self.p.mark();
        self.y += t.pad;
        let r = f(self);
        self.y += t.pad;
        let rect = Rect::new(self.x, top, self.w, self.y - top);
        if !self.p.is_culled(rect) {
            let (group, edge) = (self.bg(t.group), self.bg(t.highlight.darken(0.2)));
            self.p.insert_at(mark, |p| p.face_as(Skin::BorderFilled, rect.inset_xy(1.0, 0.0), t.radius_big, edge, group));
        }
        self.y += t.gap;
        r
    }

    /// Linha de texto pequeno e apagado (explicacoes, dicas).
    pub fn note(&mut self, text: &str) {
        let h = self.theme.font_small + 12.0;
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h;
        if !self.p.is_culled(r) {
            let c = self.theme.text_hint;
            self.p.text(r.inset_xy(8.0, 0.0), text, self.theme.font_small, c, Align::Center, false);
        }
    }

    fn bold_text(&mut self, r: Rect, text: &str, size: f32, c: Color, align: Align) {
        self.p.text(r, text, size, c, align, true);
    }

    // ============================================================ area rolavel

    /// Cria uma area rolavel em `view` e executa `f` dentro dela. Cuida da rolagem suave,
    /// da rodinha, da barra lateral e de manter o item focado visivel.
    pub fn scroll_area(&mut self, view: Rect, f: impl FnOnce(&mut Ui<'a>)) {
        let t = self.theme;
        let max_scroll = (self.st.content_h - view.h).max(0.0);

        // rodinha (so se o mouse estiver sobre a area, ou se nao houver cursor)
        if self.interactive && self.input.wheel != 0.0 {
            let over = self.mouse.map(|m| view.contains(m)).unwrap_or(true);
            if over {
                self.st.scroll_target -= self.input.wheel * 64.0;
            }
        }
        // arrastar a barra lateral
        if self.interactive {
            self.drag_scrollbar(view, max_scroll);
        }
        self.st.scroll_target = self.st.scroll_target.clamp(0.0, max_scroll);
        self.st.scroll = if self.st.animate {
            anim::follow(self.st.scroll, self.st.scroll_target, self.dt, 16.0)
        } else {
            self.st.scroll_target
        };
        self.st.scroll = self.st.scroll.clamp(0.0, max_scroll);

        let (sx, sy, sw, scr) = (self.x, self.y, self.w, self.scrolling);
        let old_view = self.view;
        self.view = view;
        self.scrolling = true;
        self.p.push_clip(view);
        self.x = view.x;
        self.w = view.w - t.scroll_w - 6.0;
        self.y = view.y - self.st.scroll;
        let origin = self.y;
        f(self);
        self.st.content_h = (self.y - origin).max(0.0);
        self.p.pop_clip();
        self.view = old_view;
        self.scrolling = scr;
        self.x = sx;
        self.w = sw;
        self.y = sy;

        // limita de novo com a altura recem-medida
        let max_scroll = (self.st.content_h - view.h).max(0.0);
        self.st.scroll_target = self.st.scroll_target.clamp(0.0, max_scroll);
        if self.st.content_h > view.h + 0.5 {
            self.draw_scrollbar(view, max_scroll);
        }
    }

    fn scrollbar_rects(&self, view: Rect, max_scroll: f32) -> (Rect, Rect) {
        let t = self.theme;
        let track = Rect::new(view.right() - t.scroll_w, view.y, t.scroll_w, view.h);
        let content = self.st.content_h.max(view.h);
        let thumb_h = (view.h * view.h / content).max(28.0).min(view.h.max(1.0));
        let frac = if max_scroll > 0.0 { self.st.scroll / max_scroll } else { 0.0 };
        let thumb = Rect::new(track.x, track.y + (track.h - thumb_h) * frac, track.w, thumb_h);
        (track, thumb)
    }

    fn drag_scrollbar(&mut self, view: Rect, max_scroll: f32) {
        if max_scroll <= 0.0 {
            self.st.sb_grab = None;
            return;
        }
        let (track, thumb) = self.scrollbar_rects(view, max_scroll);
        let hit = Rect::new(track.x - 6.0, track.y, track.w + 6.0, track.h);
        if self.input.mouse_pressed {
            if let Some(m) = self.mouse {
                if hit.contains(m) {
                    // clicou na barra: se foi fora do "dedo", centra nele
                    self.st.sb_grab = Some(if thumb.contains(m) { m.y - thumb.y } else { thumb.h * 0.5 });
                }
            }
        }
        if !self.input.mouse_down {
            self.st.sb_grab = None;
        }
        if let (Some(grab), Some(m)) = (self.st.sb_grab, self.mouse) {
            let span = (track.h - thumb.h).max(1.0);
            let f = ((m.y - grab - track.y) / span).clamp(0.0, 1.0);
            self.st.scroll_target = f * max_scroll;
            self.st.scroll = self.st.scroll_target; // acompanha o dedo sem atraso
        }
    }

    fn draw_scrollbar(&mut self, view: Rect, max_scroll: f32) {
        let t = self.theme;
        let (track, thumb) = self.scrollbar_rects(view, max_scroll);
        let r = t.scroll_w * 0.5;
        let active = self.st.sb_grab.is_some() || self.hovering(track.inset_xy(-6.0, 0.0));
        self.p.round(track, r, t.control_dark);
        let c = if active { t.control.lighten(0.18) } else { t.control };
        self.p.border(thumb, r, 1.0, t.outline, c);
    }

    // ============================================================ linhas

    /// Posiciona uma linha: rotulo a esquerda, area do controle no meio, pontinhos a direita.
    fn begin_row(&mut self, label: &str, focusable: bool) -> Row {
        self.begin_row_w(label, focusable, f32::MAX)
    }

    /// Como `begin_row`, mas limitando a largura da area do controle (toggle, por exemplo).
    fn begin_row_w(&mut self, label: &str, focusable: bool, max_ctrl_w: f32) -> Row {
        let t = self.theme;
        let full = Rect::new(self.x, self.y, self.w, t.row_h);
        self.y += t.row_h;
        let id = self.next_id(label);
        let enabled = self.enabled;

        let lab_w = (self.w - 2.0 * t.pad) * t.label_frac;
        let dots_w = if t.row_dots { t.dots_w } else { 0.0 };
        let cx = full.x + t.pad + lab_w + 10.0;
        let ctrl = Rect::new(cx, full.y + (t.row_h - t.ctrl_h) * 0.5, (full.right() - t.pad - dots_w - cx).min(max_ctrl_w), t.ctrl_h);

        let idx = if focusable && self.interactive && enabled {
            let i = self.counter;
            self.counter += 1;
            Some(i)
        } else {
            None
        };

        let mut focused = idx.map(|i| i == self.st.focus).unwrap_or(false);
        let hover = idx.is_some() && self.hovering(Rect::new(full.x, full.y, full.w - dots_w, full.h));
        if hover && self.mouse_moved && !self.st.editing {
            if let Some(i) = idx {
                self.st.focus = i;
                focused = true;
            }
        }
        if focused && self.focus_moved {
            self.ensure_visible(full);
        }

        let row = Row { full, ctrl, id, idx, focused, hover, enabled };
        if self.p.is_culled(full) {
            return row;
        }

        // rotulo
        let color = if !enabled {
            t.text_dim
        } else {
            self.label_color.unwrap_or(t.text)
        };
        let lr = Rect::new(full.x + t.pad, full.y, lab_w, full.h);
        self.p.text(lr, label, t.font_label, color, Align::Center, false);

        // pontinhos "⋮"
        if t.row_dots {
            let dc = if enabled { Color::hex(0xB4B5B9) } else { t.text_dim };
            let dx = full.right() - t.pad - dots_w * 0.5 - 1.5;
            let dy = full.y + full.h * 0.5 - 8.0;
            for n in 0..3 {
                self.p.fill(Rect::new(dx, dy + n as f32 * 6.5, 3.0, 3.0), dc);
            }
        }

        // anel de foco (aparece/some suavemente)
        let fa = self.anim(id.wrapping_add(11), if focused && enabled && !self.mouse_only() { 1.0 } else { 0.0 }, FOCUS_SPEED);
        if fa > 0.02 {
            self.p.round(ctrl.inset(-3.0), t.radius + 3.0, t.focus.with_alpha(0.85 * fa));
        }
        row
    }

    /// O mouse esta sendo usado (cursor visivel e nenhuma tecla de navegacao neste quadro)?
    fn mouse_only(&self) -> bool {
        false
    }

    /// Tem alguma tecla de ajuste para este widget neste quadro? Devolve (-1, 0 ou +1) e o multiplicador.
    fn adjust_dir(&self, row: &Row) -> (i32, f32) {
        if !(self.interactive && row.focused && row.enabled) || self.st.editing {
            return (0, 1.0);
        }
        let mult = if self.input.shift {
            10.0
        } else if self.input.ctrl {
            0.1
        } else {
            1.0
        };
        let d = if self.input.left {
            -1
        } else if self.input.right {
            1
        } else {
            0
        };
        (d, mult)
    }

    fn activated(&self, row: &Row) -> bool {
        self.interactive && row.enabled && ((row.focused && self.input.enter && !self.st.editing) || self.clicked(row.ctrl))
    }

    // ============================================================ widgets

    /// Liga/desliga. Devolve `true` se mudou.
    pub fn toggle(&mut self, label: &str, value: &mut bool) -> bool {
        let t = self.theme;
        let row = self.begin_row_w(label, true, 132.0);
        let mut changed = false;
        let (d, _) = self.adjust_dir(&row);
        let want = if d < 0 {
            false
        } else if d > 0 {
            true
        } else if self.activated(&row) {
            !*value
        } else {
            *value
        };
        if want != *value {
            *value = want;
            changed = true;
        }
        if self.p.is_culled(row.full) {
            return changed;
        }
        // trilho: vermelho (desligado) -> cinza escuro (ligado); bolinha desliza
        let track = row.ctrl;
        let tw = track.w;
        let a = self.anim(row.id.wrapping_add(1), if *value { 1.0 } else { 0.0 }, ANIM_SPEED);
        let a = anim::smoothstep(a);
        let off = if row.enabled { t.red } else { t.red.lerp(t.control_dark, 0.7) };
        let on = if row.enabled { t.control } else { t.control_dark };
        let tc0 = off.lerp(on, a);
        self.p.face(track, t.radius, tc0.lighten(0.08), tc0);
        let kw = tw * 0.6;
        let kx = track.x + 1.0 + (tw - kw - 2.0) * a;
        let knob = Rect::new(kx, track.y + 1.0, kw, track.h - 2.0);
        let kfill = if row.enabled { Color::hex(0x939393) } else { Color::hex(0x434343) };
        let hv = if row.hover { 0.10 } else { 0.0 };
        self.p.face(knob, t.radius - 1.0, kfill.lighten(0.18), kfill.lighten(hv));
        let txt = if *value { self.on_text } else { self.off_text };
        let tc = if row.enabled { Color::hex(0xF7F7F7) } else { t.text_dim };
        self.p.text(knob.inset_xy(2.0, 0.0), txt, t.font_small, tc, Align::Center, false);
        changed
    }

    /// Slider com valor no centro. Devolve `true` se mudou.
    pub fn slider(&mut self, label: &str, value: &mut f32, cfg: &SliderCfg) -> bool {
        let t = self.theme;
        let row = self.begin_row(label, true);
        let mut changed = false;
        let before = *value;
        *value = cfg.snap(*value);

        let (d, mult) = self.adjust_dir(&row);
        if d != 0 {
            let step = if cfg.step > 0.0 { cfg.step } else { (cfg.max - cfg.min) / 100.0 };
            *value = cfg.snap(*value + d as f32 * step * mult);
        }
        // mouse: arrastar
        if self.interactive && row.enabled {
            if self.clicked(row.ctrl) {
                self.st.drag = Some(row.id);
            }
            if self.st.drag == Some(row.id) {
                if self.input.mouse_down {
                    if let Some(m) = self.mouse {
                        let r = t.radius;
                        let f = ((m.x - row.ctrl.x - r) / (row.ctrl.w - 2.0 * r).max(1.0)).clamp(0.0, 1.0);
                        *value = cfg.snap(cfg.min + f * (cfg.max - cfg.min));
                    }
                } else {
                    self.st.drag = None;
                }
            }
        }
        if (*value - before).abs() > 1e-6 {
            changed = true;
        }
        if self.p.is_culled(row.full) {
            return changed;
        }

        let range = (cfg.max - cfg.min).max(1e-6);
        let frac = ((*value - cfg.min) / range).clamp(0.0, 1.0);
        let af = self.anim(row.id.wrapping_add(2), frac, ANIM_SPEED);
        self.draw_bar(row.ctrl, af, row.enabled, row.hover);
        let txt = cfg.format(*value);
        let tc = if row.enabled { t.text } else { t.text_dim };
        self.p.text(row.ctrl, &txt, t.font_label, tc, Align::Center, false);
        changed
    }

    /// Slider de numero inteiro (`i32`). Passo = 1.
    pub fn slider_i32(&mut self, label: &str, value: &mut i32, min: i32, max: i32, suffix: &'static str) -> bool {
        let mut f = *value as f32;
        let cfg = SliderCfg::new(min as f32, max as f32).step(1.0).suffix(suffix);
        let c = self.slider(label, &mut f, &cfg);
        if c {
            *value = f.round() as i32;
        }
        c
    }

    /// Slider de numero inteiro sem sinal (`u32`). Passo = 1.
    pub fn slider_u32(&mut self, label: &str, value: &mut u32, min: u32, max: u32, suffix: &'static str) -> bool {
        let mut v = *value as i32;
        let c = self.slider_i32(label, &mut v, min as i32, max as i32, suffix);
        if c {
            *value = v.max(0) as u32;
        }
        c
    }

    /// Barra cheia + trilho (o desenho do slider; tambem usado por `bar`).
    fn draw_bar(&mut self, r: Rect, frac: f32, enabled: bool, hover: bool) {
        let t = self.theme;
        let track = if enabled { t.control } else { t.control_dark };
        self.p.face_as(Skin::Slider, r, t.radius, track.lighten(0.04), track);
        let min_w = t.radius * 2.0 + 2.0;
        let fw = (r.w * frac).max(min_w).min(r.w);
        let fill_r = Rect::new(r.x, r.y, fw, r.h);
        let fc = if enabled { t.fill } else { Color::hex(0x434343) };
        let hv = if hover { 0.08 } else { 0.0 };
        self.p.face_as(Skin::Slider, fill_r, t.radius, fc.lighten(if enabled { 0.16 } else { 0.05 }), fc.lighten(hv));
    }

    /// Caixa escura com um numero no centro, ajustavel com Esquerda/Direita (ou arrastando).
    pub fn number(&mut self, label: &str, value: &mut f32, cfg: &SliderCfg) -> bool {
        let t = self.theme;
        let row = self.begin_row(label, true);
        let before = *value;
        *value = cfg.snap(*value);
        let (d, mult) = self.adjust_dir(&row);
        if d != 0 {
            let step = if cfg.step > 0.0 { cfg.step } else { (cfg.max - cfg.min) / 100.0 };
            *value = cfg.snap(*value + d as f32 * step * mult);
        }
        let changed = (*value - before).abs() > 1e-6;
        if self.p.is_culled(row.full) {
            return changed;
        }
        let bgc = if row.enabled { t.control_dark } else { t.control_dark.darken(0.2) };
        self.p.face(row.ctrl, t.radius, bgc.lighten(0.07), bgc.lighten(if row.hover { 0.06 } else { 0.0 }));
        let tc = if row.enabled { t.text } else { t.text_dim };
        self.p.text(row.ctrl, &cfg.format(*value), t.font_label, tc, Align::Center, false);
        changed
    }

    /// Mostra um valor (somente leitura) numa caixa escura.
    pub fn info(&mut self, label: &str, text: &str) {
        let t = self.theme;
        let row = self.begin_row(label, false);
        if self.p.is_culled(row.full) {
            return;
        }
        self.p.face(row.ctrl, t.radius, t.control_dark.lighten(0.07), t.control_dark);
        let tc = if row.enabled { t.text } else { t.text_dim };
        self.p.text(row.ctrl, text, t.font_label, tc, Align::Center, false);
    }

    /// Botoes lado a lado, um selecionado (`Volumetric | 2D Dynamic | None`). Devolve `true` se mudou.
    pub fn segmented(&mut self, label: &str, value: &mut usize, options: &[&str]) -> bool {
        let t = self.theme;
        let row = self.begin_row(label, true);
        let n = options.len();
        if n == 0 {
            return false;
        }
        let mut changed = false;
        let (d, _) = self.adjust_dir(&row);
        let old = *value;
        if d < 0 && *value > 0 {
            *value -= 1;
        } else if d > 0 && *value + 1 < n {
            *value += 1;
        }
        let gap = 3.0;
        let bw = (row.ctrl.w - gap * (n as f32 - 1.0)) / n as f32;
        let mut hit: Option<usize> = None;
        for i in 0..n {
            let r = Rect::new(row.ctrl.x + i as f32 * (bw + gap), row.ctrl.y, bw, row.ctrl.h);
            if self.interactive && row.enabled && self.clicked(r) {
                hit = Some(i);
            }
        }
        if let Some(i) = hit {
            *value = i;
        }
        if *value >= n {
            *value = n - 1;
        }
        if *value != old {
            changed = true;
        }
        if self.p.is_culled(row.full) {
            return changed;
        }
        for (i, name) in options.iter().enumerate() {
            let r = Rect::new(row.ctrl.x + i as f32 * (bw + gap), row.ctrl.y, bw, row.ctrl.h);
            let sel = i == *value;
            let a = self.anim(row.id.wrapping_add(100 + i as u64), if sel { 1.0 } else { 0.0 }, ANIM_SPEED);
            let hover = self.hovering(r);
            let (off, on) = if row.enabled { (t.control_dark, t.fill) } else { (t.control_dark, Color::hex(0x434343)) };
            let fill = off.lerp(on, a).lighten(if hover && !sel { 0.07 } else { 0.0 });
            self.p.face(r, t.radius, fill.lighten(0.07 + 0.09 * a), fill);
            let tc = if row.enabled { t.text } else { t.text_dim };
            self.p.text(r.inset_xy(3.0, 0.0), name, t.font_label, tc, Align::Center, false);
        }
        changed
    }

    /// Seletor de uma opcao entre varias, numa caixa so: `<  Nome  >`. **Esquerda/Direita** (ou Enter)
    /// trocam dando a volta; com o mouse, clique nas pontas. Bom para listas longas (fontes, mapas...).
    pub fn picker<S: AsRef<str>>(&mut self, label: &str, value: &mut usize, options: &[S]) -> bool {
        let t = self.theme;
        let row = self.begin_row(label, true);
        let n = options.len();
        if n == 0 {
            return false;
        }
        let old = *value;
        if *value >= n {
            *value = n - 1;
        }
        let (d, _) = self.adjust_dir(&row);
        let mut dir = d;
        if dir == 0 && self.interactive && row.enabled && self.input.enter && row.focused && !self.st.editing {
            dir = 1;
        }
        if dir == 0 && self.interactive && row.enabled && self.input.mouse_pressed {
            if let Some(m) = self.mouse {
                if row.ctrl.contains(m) && self.view.contains(m) {
                    if m.x < row.ctrl.x + row.ctrl.w * 0.2 {
                        dir = -1;
                    } else if m.x > row.ctrl.right() - row.ctrl.w * 0.2 {
                        dir = 1;
                    }
                }
            }
        }
        if dir < 0 {
            *value = (*value + n - 1) % n;
        } else if dir > 0 {
            *value = (*value + 1) % n;
        }
        let changed = *value != old;
        if self.p.is_culled(row.full) {
            return changed;
        }
        let bgc = if row.enabled { t.control_dark } else { t.control_dark.darken(0.2) };
        self.p.face(row.ctrl, t.radius, bgc.lighten(0.07), bgc.lighten(if row.hover { 0.06 } else { 0.0 }));
        let tc = if row.enabled { t.text } else { t.text_dim };
        let dim = if row.enabled { t.text_hint } else { t.text_dim };
        let ar = row.ctrl.inset_xy(10.0, 0.0);
        self.p.text(ar, "<", t.font_label, dim, Align::Left, false);
        self.p.text(ar, ">", t.font_label, dim, Align::Right, false);
        self.p.text(row.ctrl.inset_xy(28.0, 0.0), options[*value].as_ref(), t.font_label, tc, Align::Center, false);
        changed
    }

    /// Botao dentro da linha (`rotulo | [  Abrir  ]`). Devolve `true` no clique/Enter.
    pub fn button(&mut self, label: &str, text: &str) -> bool {
        let row = self.begin_row(label, true);
        let hit = self.activated(&row);
        if !self.p.is_culled(row.full) {
            let (ctrl, en, hv, id) = (row.ctrl, row.enabled, row.hover, row.id);
            self.draw_button(ctrl, text, ButtonStyle::Normal, en, hv, hit, id);
        }
        hit
    }

    /// Botao que ocupa a linha inteira (sem rotulo). Devolve `true` no clique/Enter.
    pub fn button_wide(&mut self, text: &str, style: ButtonStyle) -> bool {
        let t = self.theme;
        let full = Rect::new(self.x, self.y, self.w, t.row_h);
        self.y += t.row_h;
        let id = self.next_id(text);
        let enabled = self.enabled;
        let idx = if self.interactive && enabled {
            let i = self.counter;
            self.counter += 1;
            Some(i)
        } else {
            None
        };
        let ctrl = full.inset_xy(t.pad + 2.0, (t.row_h - t.ctrl_h) * 0.5);
        let mut focused = idx.map(|i| i == self.st.focus).unwrap_or(false);
        let hover = idx.is_some() && self.hovering(ctrl);
        if hover && self.mouse_moved && !self.st.editing {
            if let Some(i) = idx {
                self.st.focus = i;
                focused = true;
            }
        }
        if focused && self.focus_moved {
            self.ensure_visible(full);
        }
        let hit = self.interactive && enabled && ((focused && self.input.enter && !self.st.editing) || self.clicked(ctrl));
        if !self.p.is_culled(full) {
            let fa = self.anim(id.wrapping_add(11), if focused && enabled { 1.0 } else { 0.0 }, FOCUS_SPEED);
            if fa > 0.02 {
                self.p.round(ctrl.inset(-3.0), t.radius + 3.0, t.focus.with_alpha(0.85 * fa));
            }
            self.draw_button(ctrl, text, style, enabled, hover, hit, id);
        }
        hit
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(&mut self, r: Rect, text: &str, style: ButtonStyle, enabled: bool, hover: bool, pressed: bool, id: u64) {
        let t = self.theme;
        let base = match style {
            ButtonStyle::Normal => t.control,
            ButtonStyle::Danger => t.red,
            ButtonStyle::Accent => t.orange,
        };
        if pressed {
            self.st.anims.set(id.wrapping_add(21), 1.0);
        }
        let press = self.anim(id.wrapping_add(21), 0.0, 14.0);
        let mut c = base;
        if hover {
            c = c.lighten(0.08);
        }
        c = c.lerp(Color::rgb(255, 255, 255), press * 0.25);
        if !enabled {
            c = base.lerp(t.control_dark, 0.7);
        }
        // ao apertar, o botao "afunda" na sombra
        let r = r.translate(press * 1.5, press * 1.5);
        let edge = if style == ButtonStyle::Normal { t.highlight } else { c.lighten(0.08) };
        self.p.face(r, t.radius, edge, c);
        let tc = if enabled { t.text } else { t.text_dim };
        self.p.text(r.inset_xy(4.0, 0.0), text, t.font_label, tc, Align::Center, false);
    }

    // ---------------------------------------------------------------- so exibicao

    /// Linha de texto "Rotulo ........ valor" (para cartoes/mini-HUD; nao recebe foco).
    pub fn stat(&mut self, label: &str, value: &str, value_color: Color) {
        let t = self.theme;
        let h = t.font_label + 10.0;
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h;
        if self.p.is_culled(r) {
            return;
        }
        let inner = r.inset_xy(10.0, 0.0);
        self.p.text(inner, label, t.font_label, t.text_dim.lighten(0.35), Align::Left, false);
        self.p.text(inner, value, t.font_label, value_color, Align::Right, false);
    }

    /// Barra de progresso com texto no centro (para cartoes; nao recebe foco).
    pub fn bar(&mut self, text: &str, frac: f32, fill: Color) {
        let t = self.theme;
        let r = Rect::new(self.x + 6.0, self.y + 2.0, self.w - 12.0, t.ctrl_h - 4.0);
        self.y += t.ctrl_h;
        if self.p.is_culled(r) {
            return;
        }
        self.p.round(r, t.radius, t.control_dark);
        let fw = (r.w * frac.clamp(0.0, 1.0)).max(t.radius * 2.0 + 2.0).min(r.w);
        self.p.border(Rect::new(r.x, r.y, fw, r.h), t.radius, 1.0, fill.darken(0.35), fill);
        self.p.text(r, text, t.font_label, t.text, Align::Center, false);
    }

    /// Cartao ancorado num canto da tela (o mini-HUD): barra de titulo + grupo, sem foco.
    /// `canvas` = tamanho da tela em pixels virtuais; `f` desenha as linhas do cartao.
    pub fn card(&mut self, title: &str, w: f32, corner: Corner, margin: f32, canvas: Vec2, f: impl FnOnce(&mut Ui<'a>)) {
        self.card_at(title, w, corner, Vec2::new(margin, margin), canvas, f);
    }

    /// Define o icone do proximo cartao (`card` / `card_at`).
    pub fn card_icon(&mut self, icon: Icon) {
        self.card_icon = Some(icon);
    }

    /// Caixinha com texto, do tamanho do texto, como o rotulo "Versão 1.11.8" do jogo.
    /// `pos` = canto superior esquerdo em pixels virtuais.
    pub fn tag(&mut self, pos: Vec2, text: &str) {
        let t = self.theme;
        let w = self.p.text_width(text, t.font_label, false) + 16.0;
        let r = Rect::new(pos.x, pos.y, w, 30.0);
        self.p.face(r, t.radius, self.bg(t.highlight), self.bg(t.group));
        self.p.text(r, text, t.font_label, t.text, Align::Center, false);
    }

    /// **Painel de botoes** como o menu do Esc: fundo translucido com borda, botoes empilhados.
    ///
    /// ```ignore
    /// ui.menu_panel(|ui| {
    ///     if ui.menu_button(Icon::Play, "Continuar", ButtonStyle::Normal) { ... }
    ///     ui.menu_button(Icon::Gear, "Opções", ButtonStyle::Normal);
    /// });
    /// ```
    pub fn menu_panel(&mut self, f: impl FnOnce(&mut Ui<'a>)) {
        let t = self.theme;
        let (x, w, top) = (self.x, self.w, self.y);
        let mark = self.p.mark();
        self.x = x + 5.0;
        self.w = w - 10.0;
        self.y += 5.0;
        f(self);
        self.y += 2.0;
        self.x = x;
        self.w = w;
        let rect = Rect::new(x + 1.0, top, w - 2.0, self.y - top);
        if !self.p.is_culled(rect) {
            let (bg, edge) = (self.bg(t.panel), self.bg(t.highlight));
            self.p.insert_at(mark, |p| p.face_as(Skin::Background, rect, t.radius_big + 1.0, edge, bg));
        }
        self.y += t.gap;
    }

    /// Botao de menu: icone a esquerda, texto em negrito alinhado a esquerda. Desativado (dentro de
    /// `ui.enabled(false, ..)`) ganha as **listras diagonais** do jogo. Devolve `true` no clique/Enter.
    pub fn menu_button(&mut self, icon: Icon, text: &str, style: ButtonStyle) -> bool {
        let t = self.theme;
        let full = Rect::new(self.x, self.y, self.w, 39.0);
        self.y += 39.0;
        let id = self.next_id(text);
        let enabled = self.enabled;
        let idx = if self.interactive && enabled {
            let i = self.counter;
            self.counter += 1;
            Some(i)
        } else {
            None
        };
        let r = Rect::new(full.x, full.y, full.w, 35.0);
        let mut focused = idx.map(|i| i == self.st.focus).unwrap_or(false);
        let hover = idx.is_some() && self.hovering(r);
        if hover && self.mouse_moved && !self.st.editing {
            if let Some(i) = idx {
                self.st.focus = i;
                focused = true;
            }
        }
        if focused && self.focus_moved {
            self.ensure_visible(full);
        }
        let hit = self.interactive && enabled && ((focused && self.input.enter && !self.st.editing) || self.clicked(r));
        if self.p.is_culled(full) {
            return hit;
        }
        let fa = self.anim(id.wrapping_add(11), if focused && enabled { 1.0 } else { 0.0 }, FOCUS_SPEED);
        if hit {
            self.st.anims.set(id.wrapping_add(21), 1.0);
        }
        let press = self.anim(id.wrapping_add(21), 0.0, 14.0);
        let base = match style {
            ButtonStyle::Normal => t.control,
            ButtonStyle::Danger => t.red,
            ButtonStyle::Accent => t.orange,
        };
        let r = r.translate(press * 1.5, press * 1.5);
        let c = base.lighten(0.07 * fa);
        let edge = c.lighten(0.08).lerp(t.focus, fa);
        self.p.face(r, t.radius, edge, c);
        if !enabled {
            self.p.stripes(r.inset(2.0), Color::hex(0x2B2C31), 32.0, 17.0);
        }
        let tc = if enabled { t.text } else { t.text.lerp(t.text_dim, 0.25) };
        // o conteudo desliza um pouquinho para a direita quando focado
        let shift = 3.0 * anim::smoothstep(fa);
        self.p.icon(r.x + 6.0 + shift, r.y + 5.5, 24.0, icon, tc);
        self.bold_text(Rect::new(r.x + 46.0 + shift, r.y, r.w - 52.0, r.h), text, t.font_label, tc, Align::Left);
        hit
    }

    /// Como [`Ui::card`], com margem horizontal e vertical separadas (para desviar de elementos do jogo).
    pub fn card_at(&mut self, title: &str, w: f32, corner: Corner, margin: Vec2, canvas: Vec2, f: impl FnOnce(&mut Ui<'a>)) {
        let (sx, sy, sw) = (self.x, self.y, self.w);
        self.x = 0.0;
        self.y = 0.0;
        self.w = w;
        let t = self.theme;
        let mark = self.p.mark();
        // o cartao e desenhado em (0, 0) e movido depois: o clip atual nao pode corta-lo antes
        let clips = self.p.suspend_clips();
        // cabecalho: icone + titulo a esquerda, "⋮" a direita (como a caixa "Idioma" do jogo)
        let head = 34.0;
        let mut tx = 10.0;
        if let Some(icon) = self.card_icon.take() {
            self.p.icon(9.0, 7.0, 21.0, icon, t.text);
            tx = 38.0;
        }
        self.bold_text(Rect::new(tx, 2.0, w - tx - 20.0, head - 2.0), title, t.font_label, t.text, Align::Left);
        if t.row_dots {
            for n in 0..3 {
                self.p.fill(Rect::new(w - 12.0, 9.0 + n as f32 * 6.5, 3.0, 3.0), t.text);
            }
        }
        self.y = head;
        f(self);
        let h = self.y + 6.0;
        let (bg, edge) = (self.bg(t.group), self.bg(t.highlight.darken(0.15)));
        self.p.insert_at(mark, |p| p.face_as(Skin::Background, Rect::new(1.0, 1.0, w - 3.0, h - 3.0), t.radius_big, edge, bg));
        let ox = match corner {
            Corner::TopLeft | Corner::BottomLeft => margin.x,
            Corner::TopRight | Corner::BottomRight => canvas.x - w - margin.x,
        };
        let oy = match corner {
            Corner::TopLeft | Corner::TopRight => margin.y,
            Corner::BottomLeft | Corner::BottomRight => canvas.y - h - margin.y,
        };
        let k = self.p.k;
        self.p.translate_since(mark, (ox * k).round() as i32, (oy * k).round() as i32);
        self.p.restore_clips(clips);
        self.x = sx;
        self.y = sy;
        self.w = sw;
    }

    /// **Velocimetro** redondo (arco de 270 graus feito de marcas). `area` e um quadrado;
    /// `frac` 0..1 acende as marcas (as ultimas ficam vermelhas); `big` e o numero do centro.
    pub fn gauge(&mut self, area: Rect, frac: f32, big: &str, unit: &str, footer: &str) {
        const MARKS: usize = 37;
        let t = self.theme;
        self.p.face(area, 14.0, self.bg(t.highlight.darken(0.2)), self.bg(t.group));
        let c = area.center();
        let r = area.w.min(area.h) * 0.40;
        let frac = if frac.is_finite() { frac.clamp(0.0, 1.0) } else { 0.0 };
        for i in 0..MARKS {
            let f = i as f32 / (MARKS - 1) as f32;
            let a = (135.0 + 270.0 * f).to_radians();
            let color = if f <= frac && frac > 0.0 {
                if f > 0.8 {
                    t.red.lighten(0.15)
                } else {
                    t.orange
                }
            } else {
                t.control
            };
            // marca principal a cada 6: maior
            let s = if i % 6 == 0 { 8.0 } else { 5.0 };
            self.p.round(Rect::new(c.x + a.cos() * r - s * 0.5, c.y + a.sin() * r - s * 0.5, s, s), 2.0, color);
        }
        self.p.text(Rect::new(area.x, c.y - 26.0, area.w, 40.0), big, 40.0, t.text, Align::Center, true);
        self.p.text(Rect::new(area.x, c.y + 14.0, area.w, 20.0), unit, t.font_small, t.text_hint.lighten(0.2), Align::Center, false);
        self.p.text(Rect::new(area.x, area.bottom() - 26.0, area.w, 20.0), footer, t.font_small, t.text_hint.lighten(0.2), Align::Center, false);
    }

    /// **Bussola** em faixa: mostra 180 graus em volta de `heading` (0..360), com N, L, S, O.
    pub fn compass(&mut self, area: Rect, heading: f32) {
        let t = self.theme;
        self.p.face(area, t.radius_big, self.bg(t.highlight.darken(0.2)), self.bg(t.group));
        let heading = if heading.is_finite() { heading.rem_euclid(360.0) } else { 0.0 };
        let half = 90.0;
        let inner = area.inset_xy(14.0, 0.0);
        const NAMES: [&str; 8] = ["N", "NE", "L", "SE", "S", "SO", "O", "NO"];
        for step in 0..24 {
            let deg = step as f32 * 15.0;
            // diferenca mais curta entre a marca e o rumo, de -180 a 180
            let d = (deg - heading + 540.0).rem_euclid(360.0) - 180.0;
            if d.abs() > half {
                continue;
            }
            let x = inner.x + inner.w * (d + half) / (2.0 * half);
            if step % 3 == 0 {
                let name = NAMES[step / 3];
                let color = if step == 0 { t.orange } else { t.text };
                self.p.text(Rect::new(x - 18.0, area.y + 6.0, 36.0, 20.0), name, t.font_label, color, Align::Center, true);
                self.p.fill(Rect::new(x - 1.0, area.bottom() - 10.0, 2.0, 7.0), color);
            } else {
                self.p.fill(Rect::new(x - 0.5, area.bottom() - 8.0, 1.0, 5.0), t.text_dim);
            }
        }
        let c = area.center();
        self.p.fill(Rect::new(c.x - 1.5, area.y - 3.0, 3.0, 8.0), t.orange);
        self.p.text(Rect::new(area.x, area.bottom() + 2.0, area.w, 18.0), &format!("{:.0}°", heading.round().rem_euclid(360.0)), t.font_small, t.text, Align::Center, false);
    }

    /// **Mira** no centro `c`. `style`: 0 cruz, 1 ponto, 2 circulo com ponto.
    pub fn crosshair(&mut self, c: Vec2, style: usize, size: f32, color: Color) {
        let edge = Color::rgba(0, 0, 0, 200);
        let mark = |p: &mut Painter, r: Rect| {
            p.fill(r.inset(-1.0), edge);
            p.fill(r, color);
        };
        let s = size.max(2.0);
        match style {
            1 => mark(&mut self.p, Rect::new(c.x - 2.0, c.y - 2.0, 4.0, 4.0)),
            2 => {
                for i in 0..20 {
                    let a = (i as f32 * 18.0).to_radians();
                    mark(&mut self.p, Rect::new(c.x + a.cos() * s - 1.0, c.y + a.sin() * s - 1.0, 2.0, 2.0));
                }
                mark(&mut self.p, Rect::new(c.x - 1.0, c.y - 1.0, 2.0, 2.0));
            }
            _ => {
                let gap = 4.0;
                mark(&mut self.p, Rect::new(c.x - gap - s, c.y - 1.0, s, 2.0));
                mark(&mut self.p, Rect::new(c.x + gap, c.y - 1.0, s, 2.0));
                mark(&mut self.p, Rect::new(c.x - 1.0, c.y - gap - s, 2.0, s));
                mark(&mut self.p, Rect::new(c.x - 1.0, c.y + gap, 2.0, s));
            }
        }
    }

    /// Desenha uma seta de cursor na posicao do mouse **se** a entrada pediu cursor proprio
    /// (`InputFrame::software_cursor`). Chamado pelo `Host` por ultimo, para ficar por cima de tudo.
    pub fn draw_cursor(&mut self) {
        if !self.interactive || !self.input.software_cursor {
            return;
        }
        let Some(m) = self.mouse else { return };
        // a seta: um triangulo + um "rabo", em linhas de 1 pixel virtual
        let rows: Vec<(f32, f32)> = (0..=17)
            .map(|y| {
                if y <= 11 {
                    (0.0, (y as f32 * 0.8).round() + 1.0)
                } else {
                    let x0 = ((y - 11) as f32 * 0.5).round();
                    (x0, x0 + 4.0)
                }
            })
            .collect();
        let black = Color::rgb(0, 0, 0);
        let white = Color::rgb(255, 255, 255);
        for (dx, dy, c) in [(-1.0, 0.0, black), (1.0, 0.0, black), (0.0, -1.0, black), (0.0, 1.0, black), (0.0, 0.0, white)] {
            for (y, (x0, x1)) in rows.iter().enumerate() {
                self.p.fill(Rect::new(m.x + x0 + dx, m.y + y as f32 + dy, x1 - x0, 1.0), c);
            }
        }
    }

    /// Mensagem passageira (ex.: "Preset salvo") centralizada em `area`, com `alpha` (0..1).
    pub fn toast(&mut self, area: Rect, text: &str, color: Color, alpha: f32) {
        if alpha <= 0.01 || text.is_empty() {
            return;
        }
        let t = self.theme;
        let tw = self.p.text_width(text, t.font_label, false) + 28.0;
        let r = Rect::new(area.x + (area.w - tw) * 0.5, area.y, tw.min(area.w), t.ctrl_h);
        let old = self.p.alpha;
        self.p.alpha = old * alpha.clamp(0.0, 1.0);
        self.p.border(r, t.radius, 1.0, t.outline, t.header);
        self.p.text(r, text, t.font_label, color, Align::Center, false);
        self.p.alpha = old;
    }

    // ============================================================ barra de presets

    /// A barra de baixo do menu do jogo: `[nome do preset] [Salvar] [Carregar] [Apagar] [Restaurar]`.
    ///
    /// Desenhada em `r` (fora da area rolavel). `existing` = nomes de presets ja salvos (as
    /// setas Esquerda/Direita no campo de nome percorrem essa lista). Devolve a acao pedida.
    pub fn preset_bar(&mut self, r: Rect, existing: &[String]) -> Option<PresetAction> {
        let t = self.theme;
        let mut action = None;

        // ordem do foco: o campo de nome e os 4 botoes vem DEPOIS de todo o conteudo
        if self.interactive {
            self.st.next_bar_start = self.counter;
        }
        let gap = 4.0;
        let btn_w = [(r.w * 0.135).max(84.0), (r.w * 0.145).max(90.0), (r.w * 0.135).max(84.0), (r.w * 0.21).max(150.0)];
        let fixed: f32 = btn_w.iter().sum::<f32>() + gap * 4.0;
        let name_w = (r.w - fixed).max(120.0);
        let y = r.y + (r.h - t.ctrl_h) * 0.5;
        let name_r = Rect::new(r.x, y, name_w, t.ctrl_h);

        // ---- campo de nome ----
        let id = self.next_id("preset_name");
        let idx = if self.interactive {
            let i = self.counter;
            self.counter += 1;
            Some(i)
        } else {
            None
        };
        let mut focused = idx.map(|i| i == self.st.focus).unwrap_or(false);
        let hover = idx.is_some() && self.hovering(name_r);
        if hover && self.mouse_moved && !self.st.editing {
            if let Some(i) = idx {
                self.st.focus = i;
                focused = true;
            }
        }
        if !focused && self.st.editing {
            self.st.editing = false; // o foco saiu do campo
        }
        if self.interactive && focused {
            if self.clicked(name_r) && self.st.can_type {
                self.st.editing = true;
            }
            if self.st.editing {
                for ch in &self.input.typed {
                    if self.st.preset_name.chars().count() < crate::presets::MAX_NAME && (ch.is_ascii_alphanumeric() || " -_".contains(*ch)) {
                        self.st.preset_name.push(*ch);
                    }
                }
                if self.input.backspace {
                    self.st.preset_name.pop();
                }
                if self.input.enter || self.input.escape || self.input.tab {
                    self.st.editing = false;
                }
            } else {
                if self.input.enter && self.st.can_type {
                    self.st.editing = true;
                }
                // setas percorrem os presets existentes: ... -> (padrao) -> A -> B -> ...
                let dir = if self.input.left { -1 } else if self.input.right { 1 } else { 0 };
                if dir != 0 {
                    let cur = existing.iter().position(|n| *n == self.st.preset_name);
                    let next: Option<usize> = match (cur, dir) {
                        (None, 1) => if existing.is_empty() { None } else { Some(0) },
                        (None, _) => if existing.is_empty() { None } else { Some(existing.len() - 1) },
                        (Some(i), 1) => if i + 1 < existing.len() { Some(i + 1) } else { None },
                        (Some(i), _) => if i > 0 { Some(i - 1) } else { None },
                    };
                    self.st.preset_name = next.map(|i| existing[i].clone()).unwrap_or_default();
                }
            }
        }
        let editing = self.st.editing;
        let fa = self.anim(id.wrapping_add(11), if focused { 1.0 } else { 0.0 }, FOCUS_SPEED);
        if fa > 0.02 {
            self.p.round(name_r.inset(-3.0), t.radius + 3.0, t.focus.with_alpha(0.85 * fa));
        }
        let c = if editing { t.control.lighten(0.08) } else { t.control };
        self.p.face(name_r, t.radius, t.highlight, c);
        let tr = name_r.inset_xy(10.0, 0.0);
        if self.st.preset_name.is_empty() && !editing {
            self.p.text(tr, crate::lang::tr("Nome do preset (vazio = padrão)", "Preset name (empty = default)"), t.font_small, t.text_hint, Align::Left, false);
        } else {
            let caret = if editing && ((self.st.time * 2.0) as i64) % 2 == 0 { "|" } else { "" };
            let shown = format!("{}{}", self.st.preset_name, caret);
            self.p.text(tr, &shown, t.font_label, t.text, Align::Left, false);
        }

        // ---- botoes ----
        let labels = [crate::lang::tr("Salvar", "Save"), crate::lang::tr("Carregar", "Load"), crate::lang::tr("Apagar", "Delete"), crate::lang::tr("Restaurar padrões", "Restore defaults")];
        let styles = [ButtonStyle::Normal, ButtonStyle::Normal, ButtonStyle::Danger, ButtonStyle::Accent];
        let mut x = name_r.right() + gap;
        for i in 0..4 {
            let br = Rect::new(x, y, btn_w[i], t.ctrl_h);
            x += btn_w[i] + gap;
            let bid = self.next_id(labels[i]);
            let bidx = if self.interactive {
                let n = self.counter;
                self.counter += 1;
                Some(n)
            } else {
                None
            };
            let mut bf = bidx.map(|n| n == self.st.focus).unwrap_or(false);
            let bh = bidx.is_some() && self.hovering(br);
            if bh && self.mouse_moved && !self.st.editing {
                if let Some(n) = bidx {
                    self.st.focus = n;
                    bf = true;
                }
            }
            let hit = self.interactive && ((bf && self.input.enter && !self.st.editing) || self.clicked(br));
            let fa = self.anim(bid.wrapping_add(11), if bf { 1.0 } else { 0.0 }, FOCUS_SPEED);
            if fa > 0.02 {
                self.p.round(br.inset(-3.0), t.radius + 3.0, t.focus.with_alpha(0.85 * fa));
            }
            self.draw_button(br, labels[i], styles[i], true, bh, hit, bid);
            if hit {
                let name = self.st.preset_name.clone();
                action = Some(match i {
                    0 => PresetAction::Save(name),
                    1 => PresetAction::Load(name),
                    2 => PresetAction::Delete(name),
                    _ => PresetAction::ResetDefaults,
                });
            }
        }
        action
    }
}

impl<'a> Drop for Ui<'a> {
    /// Ao terminar o quadro, guarda quantos widgets focaveis existiram (para a navegacao do proximo).
    fn drop(&mut self) {
        if !self.interactive {
            return;
        }
        self.st.focus_count = self.counter;
        self.st.section_starts = std::mem::take(&mut self.st.next_section_starts);
        self.st.bar_start = self.st.next_bar_start;
        self.st.next_bar_start = usize::MAX;
        if self.st.focus >= self.counter && self.counter > 0 {
            self.st.focus = self.counter - 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{Cmd, DrawList, FakeMeasure};

    struct Harness {
        theme: Theme,
        st: UiState,
        list: DrawList,
        m: FakeMeasure,
    }

    impl Harness {
        fn new() -> Harness {
            let mut st = UiState::new();
            st.animate = false;
            Harness { theme: Theme::brick_rigs(), st, list: DrawList::new(), m: FakeMeasure }
        }

        /// Roda um quadro: `build` descreve a interface.
        fn frame(&mut self, input: &InputFrame, build: impl FnOnce(&mut Ui)) {
            self.list.clear();
            let p = Painter::new(&mut self.list, &mut self.m, 1.0);
            let mut ui = Ui::new(p, &self.theme, &mut self.st, input, 0.016, true);
            ui.scroll_area(Rect::new(0.0, 0.0, 780.0, 400.0), build);
        }
    }

    fn key(f: impl FnOnce(&mut InputFrame)) -> InputFrame {
        let mut i = InputFrame::default();
        f(&mut i);
        i
    }

    #[test]
    fn toggle_flips_with_enter_and_arrows() {
        let mut h = Harness::new();
        let mut v = false;
        // quadro 1: so para o Ui conhecer quantos widgets existem
        h.frame(&InputFrame::default(), |ui| {
            ui.toggle("T", &mut v);
        });
        assert!(!v);
        h.frame(&key(|i| i.enter = true), |ui| {
            assert!(ui.toggle("T", &mut v));
        });
        assert!(v);
        h.frame(&key(|i| i.left = true), |ui| {
            ui.toggle("T", &mut v);
        });
        assert!(!v);
        h.frame(&key(|i| i.right = true), |ui| {
            ui.toggle("T", &mut v);
        });
        assert!(v);
    }

    #[test]
    fn focus_moves_between_widgets_and_wraps() {
        let mut h = Harness::new();
        let (mut a, mut b) = (false, false);
        let build = |ui: &mut Ui, a: &mut bool, b: &mut bool| {
            ui.toggle("A", a);
            ui.toggle("B", b);
        };
        h.frame(&InputFrame::default(), |ui| build(ui, &mut a, &mut b));
        h.frame(&key(|i| i.down = true), |ui| build(ui, &mut a, &mut b));
        h.frame(&key(|i| i.enter = true), |ui| build(ui, &mut a, &mut b));
        assert!(!a && b, "Enter deve ter atuado no segundo widget");
        h.frame(&key(|i| i.down = true), |ui| build(ui, &mut a, &mut b)); // da a volta
        h.frame(&key(|i| i.enter = true), |ui| build(ui, &mut a, &mut b));
        assert!(a && b);
        h.frame(&key(|i| i.up = true), |ui| build(ui, &mut a, &mut b)); // volta ao fim
        assert_eq!(h.st.focus, 1);
    }

    #[test]
    fn slider_steps_clamps_and_modifiers() {
        let mut h = Harness::new();
        let mut v = 50.0f32;
        let cfg = SliderCfg::new(0.0, 100.0).step(5.0).suffix("%");
        let run = |h: &mut Harness, v: &mut f32, inp: InputFrame| h.frame(&inp, |ui| {
            ui.slider("S", v, &cfg);
        });
        run(&mut h, &mut v, InputFrame::default());
        run(&mut h, &mut v, key(|i| i.right = true));
        assert_eq!(v, 55.0);
        run(&mut h, &mut v, key(|i| {
            i.right = true;
            i.shift = true;
        }));
        assert_eq!(v, 100.0); // 55 + 50 = 105 -> limitado a 100
        run(&mut h, &mut v, key(|i| {
            i.left = true;
            i.ctrl = true;
        }));
        assert_eq!(v, 100.0); // 0,5 de passo some no "grude" de 5
        for _ in 0..30 {
            run(&mut h, &mut v, key(|i| i.left = true));
        }
        assert_eq!(v, 0.0);
    }

    #[test]
    fn invalid_slider_ranges_never_panic() {
        let c = SliderCfg::new(10.0, 0.0).step(3.0); // min > max
        assert!(c.snap(5.0) >= 0.0 && c.snap(5.0) <= 10.0);
        assert_eq!(SliderCfg::new(0.0, 1.0).snap(f32::NAN), 0.0);
        assert_eq!(SliderCfg::new(0.0, 0.0).snap(3.0), 0.0);
        // area rolavel minuscula (menor que a barra minima): sem panic
        let mut h = Harness::new();
        let mut vals = vec![false; 10];
        let inp = InputFrame::default();
        h.list.clear();
        let p = Painter::new(&mut h.list, &mut h.m, 1.0);
        let mut ui = Ui::new(p, &h.theme, &mut h.st, &inp, 0.016, true);
        ui.scroll_area(Rect::new(0.0, 0.0, 300.0, 10.0), |ui| {
            for v in vals.iter_mut() {
                ui.toggle("x", v);
            }
        });
    }

    #[test]
    fn custom_widget_reserves_height_and_draws() {
        let mut h = Harness::new();
        let mut drawn = false;
        h.frame(&InputFrame::default(), |ui| {
            ui.custom(50.0, |p, r| {
                drawn = true;
                assert_eq!(r.h, 50.0);
                p.fill(r, Color::rgb(9, 9, 9));
            });
            let mut v = false;
            ui.toggle("depois", &mut v);
        });
        assert!(drawn);
        assert_eq!(h.st.content_h, 50.0 + h.theme.row_h);
    }

    #[test]
    fn software_cursor_is_drawn_only_when_requested() {
        let mut st = UiState::new();
        let theme = Theme::brick_rigs();
        let draw = |st: &mut UiState, soft: bool| {
            let (mut l, mut m) = (DrawList::new(), FakeMeasure);
            let mut input = InputFrame::default();
            input.mouse = Some(Vec2::new(100.0, 100.0));
            input.software_cursor = soft;
            {
                let p = Painter::new(&mut l, &mut m, 1.0);
                let mut ui = Ui::new(p, &theme, st, &input, 0.016, true);
                ui.draw_cursor();
            }
            l
        };
        assert!(draw(&mut st, false).is_empty());
        let l = draw(&mut st, true);
        assert!(l.len() > 40);
        // tem pixels brancos perto da posicao do mouse
        assert!(l.cmds.iter().any(|c| matches!(c, Cmd::Rect { x, y, color, .. } if color.r == 255 && (*x - 100.0).abs() < 12.0 && (*y - 100.0).abs() < 20.0)));
    }

    #[test]
    fn picker_cycles_with_wrap_and_clamps() {
        let mut h = Harness::new();
        let opts = ["A", "B", "C"];
        let mut v = 0usize;
        h.frame(&InputFrame::default(), |ui| {
            ui.picker("P", &mut v, &opts);
        });
        h.frame(&key(|i| i.left = true), |ui| {
            assert!(ui.picker("P", &mut v, &opts));
        });
        assert_eq!(v, 2); // deu a volta para tras
        h.frame(&key(|i| i.right = true), |ui| {
            ui.picker("P", &mut v, &opts);
        });
        assert_eq!(v, 0);
        h.frame(&key(|i| i.enter = true), |ui| {
            ui.picker("P", &mut v, &opts);
        });
        assert_eq!(v, 1);
        let mut big = 99usize;
        h.frame(&InputFrame::default(), |ui| {
            ui.picker("P", &mut big, &opts);
        });
        assert_eq!(big, 2);
        // lista vazia: nada acontece
        let mut e = 0usize;
        h.frame(&InputFrame::default(), |ui| {
            assert!(!ui.picker::<&str>("P", &mut e, &[]));
        });
    }

    #[test]
    fn gauge_compass_and_crosshair_draw_safely() {
        let mut h = Harness::new();
        h.frame(&InputFrame::default(), |ui| {
            ui.gauge(Rect::new(0.0, 0.0, 200.0, 200.0), f32::NAN, "0", "km/h", "máx 0");
            ui.gauge(Rect::new(0.0, 0.0, 200.0, 200.0), 7.0, "999", "km/h", "");
            ui.compass(Rect::new(0.0, 200.0, 360.0, 40.0), -725.0);
            ui.compass(Rect::new(0.0, 200.0, 360.0, 40.0), f32::INFINITY);
            for style in 0..4 {
                ui.crosshair(Vec2::new(100.0, 100.0), style, 8.0, Color::rgb(0, 255, 0));
            }
        });
        assert!(h.list.len() > 100);
    }

    #[test]
    fn menu_buttons_activate_and_disabled_ones_are_striped() {
        use crate::icons::Icon;
        let mut h = Harness::new();
        let mut hits = (false, false);
        let build = |ui: &mut Ui, hits: &mut (bool, bool)| {
            ui.menu_panel(|ui| {
                hits.0 |= ui.menu_button(Icon::Play, "Continuar", ButtonStyle::Normal);
                ui.enabled(false, |ui| {
                    hits.1 |= ui.menu_button(Icon::Folder, "Mods", ButtonStyle::Normal);
                });
            });
        };
        h.frame(&InputFrame::default(), |ui| build(ui, &mut hits));
        assert_eq!(h.st.focusable_count(), 1);
        h.frame(&key(|i| i.enter = true), |ui| build(ui, &mut hits));
        assert_eq!(hits, (true, false));
        let stripe = h.list.cmds.iter().filter(|c| matches!(c, Cmd::Rect { color, .. } if (color.r, color.g, color.b) == (0x2B, 0x2C, 0x31))).count();
        assert!(stripe > 20, "listras: {stripe}");
    }

    #[test]
    fn card_inside_a_scroll_area_keeps_its_title() {
        let mut h = Harness::new();
        h.frame(&InputFrame::default(), |ui| {
            ui.card("Titulo do cartao", 300.0, Corner::TopLeft, 50.0, Vec2::new(1920.0, 1080.0), |ui| {
                ui.stat("a", "b", Color::rgb(1, 1, 1));
            });
        });
        assert!(h.list.cmds.iter().any(|c| matches!(c, Cmd::Text { text, .. } if text == "Titulo do cartao")));
    }

    #[test]
    fn slider_format() {
        let c = SliderCfg::new(0.0, 1.0).percent();
        assert_eq!(c.format(0.5), "50%");
        let c = SliderCfg::new(0.0, 10.0).decimals(1).suffix("s");
        assert_eq!(c.format(0.5), "0.5s");
        let c = SliderCfg::new(0.0, 10.0).special(0.0, "Desligado");
        assert_eq!(c.format(0.0), "Desligado");
        assert_eq!(c.format(3.0), "3");
    }

    #[test]
    fn segmented_selects_and_clamps() {
        let mut h = Harness::new();
        let mut v = 0usize;
        let opts = ["A", "B", "C"];
        h.frame(&InputFrame::default(), |ui| {
            ui.segmented("S", &mut v, &opts);
        });
        for _ in 0..5 {
            h.frame(&key(|i| i.right = true), |ui| {
                ui.segmented("S", &mut v, &opts);
            });
        }
        assert_eq!(v, 2);
        h.frame(&key(|i| i.left = true), |ui| {
            assert!(ui.segmented("S", &mut v, &opts));
        });
        assert_eq!(v, 1);
    }

    #[test]
    fn disabled_widgets_ignore_input() {
        let mut h = Harness::new();
        let mut v = false;
        h.frame(&InputFrame::default(), |ui| {
            ui.enabled(false, |ui| {
                ui.toggle("T", &mut v);
            });
        });
        h.frame(&key(|i| i.enter = true), |ui| {
            ui.enabled(false, |ui| {
                ui.toggle("T", &mut v);
            });
        });
        assert!(!v);
        assert_eq!(h.st.focusable_count(), 0);
    }

    #[test]
    fn mouse_click_toggles_and_drags_slider() {
        let mut h = Harness::new();
        let mut on = false;
        let mut s = 0.0f32;
        let cfg = SliderCfg::new(0.0, 100.0).step(1.0);
        let build = |ui: &mut Ui, on: &mut bool, s: &mut f32, cfg: &SliderCfg| {
            ui.toggle("T", on);
            ui.slider("S", s, cfg);
        };
        h.frame(&InputFrame::default(), |ui| build(ui, &mut on, &mut s, &cfg));
        // clique no toggle (primeira linha: y ~ 20, x ~ no inicio da area do controle)
        let click = |x: f32, y: f32| key(|i| {
            i.mouse = Some(Vec2::new(x, y));
            i.mouse_pressed = true;
            i.mouse_down = true;
        });
        h.frame(&click(320.0, 20.0), |ui| build(ui, &mut on, &mut s, &cfg));
        assert!(on);
        // arrasta o slider (segunda linha: y ~ 60) para ~metade da area do controle
        let ctrl_x = 4.0 + (780.0 - 7.0 - 6.0 - 8.0) * 0.38 + 10.0;
        h.frame(&click(ctrl_x + 100.0, 60.0), |ui| build(ui, &mut on, &mut s, &cfg));
        assert!(s > 5.0 && s < 60.0, "valor apos clique: {s}");
        let first = s;
        h.frame(
            &key(|i| {
                i.mouse = Some(Vec2::new(ctrl_x + 300.0, 200.0)); // pode sair da linha: continua arrastando
                i.mouse_down = true;
            }),
            |ui| build(ui, &mut on, &mut s, &cfg),
        );
        assert!(s > first);
        h.frame(&InputFrame::default(), |ui| build(ui, &mut on, &mut s, &cfg)); // solta
        let held = s;
        h.frame(&key(|i| i.mouse = Some(Vec2::new(ctrl_x + 10.0, 60.0))), |ui| build(ui, &mut on, &mut s, &cfg));
        assert_eq!(s, held, "sem botao apertado o slider nao deve mudar");
    }

    #[test]
    fn scrolling_follows_focus_and_wheel() {
        let mut h = Harness::new();
        let mut vals = vec![false; 30];
        let build = |ui: &mut Ui, vals: &mut Vec<bool>| {
            for (i, v) in vals.iter_mut().enumerate() {
                ui.toggle(&format!("Linha {i}"), v);
            }
        };
        h.frame(&InputFrame::default(), |ui| build(ui, &mut vals));
        assert!(h.st.content_h > 400.0);
        assert_eq!(h.st.scroll, 0.0);
        h.frame(&key(|i| i.end = true), |ui| build(ui, &mut vals));
        h.frame(&InputFrame::default(), |ui| build(ui, &mut vals));
        assert!(h.st.scroll > 100.0, "deveria ter rolado ate o fim: {}", h.st.scroll);
        h.frame(&key(|i| i.home = true), |ui| build(ui, &mut vals));
        h.frame(&InputFrame::default(), |ui| build(ui, &mut vals));
        assert_eq!(h.st.scroll, 0.0);
        h.frame(&key(|i| i.wheel = -1.0), |ui| build(ui, &mut vals));
        assert!(h.st.scroll_target > 0.0);
    }

    #[test]
    fn culled_rows_do_not_emit_commands_but_still_count_for_focus() {
        let mut h = Harness::new();
        let mut vals = vec![false; 40];
        h.frame(&InputFrame::default(), |ui| {
            for (i, v) in vals.iter_mut().enumerate() {
                ui.toggle(&format!("L{i}"), v);
            }
        });
        assert_eq!(h.st.focusable_count(), 40);
        // so as ~10 linhas visiveis (400/40) geram desenho: bem menos que 40 * (varios comandos)
        let rows_drawn = h.list.cmds.iter().filter(|c| matches!(c, Cmd::Text { text, .. } if text.starts_with('L'))).count();
        assert!((9..=12).contains(&rows_drawn), "linhas desenhadas: {rows_drawn}");
    }

    #[test]
    fn section_draws_group_background_below_rows() {
        let mut h = Harness::new();
        let mut v = false;
        h.frame(&InputFrame::default(), |ui| {
            ui.section("Titulo", |ui| {
                ui.toggle("T", &mut v);
            });
        });
        // o primeiro retangulo e o da barra de titulo; o fundo do grupo vem antes do texto "T"
        let first_text = h.list.cmds.iter().position(|c| matches!(c, Cmd::Text { text, .. } if text == "T")).unwrap();
        let group_bg = h.list.cmds.iter().position(|c| matches!(c, Cmd::Rect { color, .. } if color.r == 0x2A && color.g == 0x2B)).unwrap();
        assert!(group_bg < first_text);
    }

    #[test]
    fn preset_bar_actions_and_typing() {
        let mut h = Harness::new();
        h.st.can_type = true;
        let bar = Rect::new(0.0, 0.0, 780.0, 50.0);
        let run = |h: &mut Harness, inp: InputFrame, existing: &[String]| -> Option<PresetAction> {
            h.list.clear();
            let p = Painter::new(&mut h.list, &mut h.m, 1.0);
            let mut ui = Ui::new(p, &h.theme, &mut h.st, &inp, 0.016, true);
            ui.preset_bar(bar, existing)
        };
        let none: Vec<String> = vec![];
        assert_eq!(run(&mut h, InputFrame::default(), &none), None);
        // Enter no campo de nome comeca a digitar
        run(&mut h, key(|i| i.enter = true), &none);
        assert!(h.st.editing);
        run(&mut h, key(|i| i.typed = vec!['A', 'b', '!', '1']), &none);
        assert_eq!(h.st.preset_name, "Ab1"); // '!' e descartado
        run(&mut h, key(|i| i.backspace = true), &none);
        assert_eq!(h.st.preset_name, "Ab");
        run(&mut h, key(|i| i.enter = true), &none);
        assert!(!h.st.editing);
        // Baixo -> Salvar; Enter
        run(&mut h, key(|i| i.down = true), &none);
        let a = run(&mut h, key(|i| i.enter = true), &none);
        assert_eq!(a, Some(PresetAction::Save("Ab".into())));
        // ate o ultimo botao: restaurar
        for _ in 0..3 {
            run(&mut h, key(|i| i.down = true), &none);
        }
        let a = run(&mut h, key(|i| i.enter = true), &none);
        assert_eq!(a, Some(PresetAction::ResetDefaults));
    }

    #[test]
    fn preset_name_field_cycles_existing_presets() {
        let mut h = Harness::new();
        let bar = Rect::new(0.0, 0.0, 780.0, 50.0);
        let existing = vec!["alfa".to_string(), "beta".to_string()];
        let run = |h: &mut Harness, inp: InputFrame| {
            h.list.clear();
            let p = Painter::new(&mut h.list, &mut h.m, 1.0);
            let mut ui = Ui::new(p, &h.theme, &mut h.st, &inp, 0.016, true);
            ui.preset_bar(bar, &existing);
        };
        run(&mut h, InputFrame::default());
        run(&mut h, key(|i| i.right = true));
        assert_eq!(h.st.preset_name, "alfa");
        run(&mut h, key(|i| i.right = true));
        assert_eq!(h.st.preset_name, "beta");
        run(&mut h, key(|i| i.right = true));
        assert_eq!(h.st.preset_name, ""); // fim da lista = padrao
        run(&mut h, key(|i| i.left = true));
        assert_eq!(h.st.preset_name, "beta");
    }

    #[test]
    fn card_is_anchored_to_corner() {
        let mut st = UiState::new();
        let theme = Theme::brick_rigs();
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let input = InputFrame::default();
        {
            let p = Painter::new(&mut l, &mut m, 1.0);
            let mut ui = Ui::new(p, &theme, &mut st, &input, 0.016, false);
            ui.card("Titulo", 200.0, Corner::BottomRight, 20.0, Vec2::new(1920.0, 1080.0), |ui| {
                ui.stat("FPS", "60", Color::rgb(1, 2, 3));
            });
        }
        let (mut max_r, mut max_b) = (0.0f32, 0.0f32);
        for c in &l.cmds {
            if let Cmd::Rect { x, y, w, h, .. } = c {
                max_r = max_r.max(x + w);
                max_b = max_b.max(y + h);
            }
        }
        assert!((max_r - 1900.0).abs() <= 1.0, "borda direita: {max_r}");
        assert!((max_b - 1060.0).abs() <= 1.0, "borda inferior: {max_b}");
    }

    #[test]
    fn non_interactive_ui_ignores_input_and_focus() {
        let mut st = UiState::new();
        let theme = Theme::brick_rigs();
        let (mut l, mut m) = (DrawList::new(), FakeMeasure);
        let input = key(|i| {
            i.enter = true;
            i.down = true;
        });
        let mut v = false;
        {
            let p = Painter::new(&mut l, &mut m, 1.0);
            let mut ui = Ui::new(p, &theme, &mut st, &input, 0.016, false);
            assert!(!ui.toggle("T", &mut v));
        }
        assert!(!v);
        assert_eq!(st.focusable_count(), 0);
    }
}
