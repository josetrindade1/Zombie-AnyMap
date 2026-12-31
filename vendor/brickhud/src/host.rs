//! # host - a "janela" do HUD: abrir/fechar, layout, presets
//!
//! O [`Host`] junta tudo o que **nao depende do jogo**: ele recebe um [`InputFrame`] e um
//! [`FrameInfo`], chama o seu [`HudApp`], monta a janela (area rolavel + barra de presets +
//! dica de teclas + mensagens) e devolve a [`DrawList`] pronta. A parte que fala com a Unreal
//! (modulo `runtime`) so le o teclado, chama `Host::frame` e envia a lista ao jogo.
//!
//! Como e puro, o Host roda em qualquer computador: os testes automaticos e o `preview`
//! (que gera uma imagem do menu) usam exatamente o mesmo codigo que roda dentro do jogo.

use crate::anim::{self, ease_out_cubic};
use crate::app::{FrameInfo, HudApp, HudContext};
use crate::color::Color;
use crate::config::HudConfig;
use crate::draw::{DrawList, Painter, TextMeasure};
use crate::geom::Rect;
use crate::ini::{vk_name, Ini};
use crate::input::InputFrame;
use crate::presets::{PresetAction, PresetStore};
use crate::scene::GameScene;
use crate::theme::Theme;
use crate::ui::{Ui, UiState};
use std::path::PathBuf;

/// Quais teclas a camada de baixo (Windows) deve esconder do jogo neste momento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwallowMode {
    /// Nenhuma: o jogo recebe tudo.
    None,
    /// So as teclas de navegacao (setas, Enter, Esc, PgUp...).
    Nav,
    /// Todas (enquanto se digita um nome de preset).
    All,
}

/// Onde o Host guarda os arquivos.
pub struct HostOptions {
    /// O `.ini` principal (o preset padrao).
    pub default_file: PathBuf,
    /// Pasta dos presets com nome.
    pub presets_dir: PathBuf,
    pub theme: Theme,
}

/// A janela do HUD.
pub struct Host {
    pub cfg: HudConfig,
    pub theme: Theme,
    pub open: bool,
    scene: GameScene,
    /// Escondido pela tecla F7.
    pub hidden: bool,
    overlay_fade: f32,
    /// 0.0 (fechado) .. 1.0 (aberto), animado.
    pub amount: f32,
    pub store: PresetStore,
    /// O sistema entrega letras digitadas? (a camada de baixo preenche)
    pub can_type: bool,
    /// As texturas do jogo foram encontradas? (a camada de baixo preenche)
    pub textures_ready: bool,
    /// (retangulos, textos) do ultimo quadro - diagnostico de desempenho.
    pub last_counts: (usize, usize),
    menu_st: UiState,
    overlay_st: UiState,
    presets: Vec<String>,
    toast: Option<(String, bool)>,
    toast_left: f32,
}

const TOAST_SECS: f32 = 3.2;

impl Host {
    pub fn new(opts: HostOptions) -> Host {
        let store = PresetStore::new(opts.default_file, opts.presets_dir);
        Host {
            cfg: HudConfig::default(),
            theme: opts.theme,
            open: false,
            scene: GameScene::Unknown,
            hidden: false,
            overlay_fade: 0.0,
            amount: 0.0,
            store,
            can_type: false,
            textures_ready: false,
            last_counts: (0, 0),
            menu_st: UiState::new(),
            overlay_st: UiState::new(),
            presets: Vec::new(),
            toast: None,
            toast_left: 0.0,
        }
    }

    // ---------------------------------------------------------------- arquivo .ini principal

    /// Le o `.ini` principal (se existir) e aplica em `cfg` e no `app`. Se nao existir, cria um
    /// novo, ja documentado, com os valores de fabrica.
    pub fn load(&mut self, app: &mut dyn HudApp) {
        if self.store.default_file.is_file() {
            let ini = Ini::load(&self.store.default_file);
            self.cfg.read(&ini);
            app.read_settings(&ini);
            // regrava para que opcoes novas (de versoes mais recentes) aparecam documentadas no arquivo
            let _ = self.save_to(&self.store.default_file.clone(), app);
        } else {
            let _ = self.save_to(&self.store.default_file.clone(), app);
        }
    }

    fn build_ini(&self, base: Ini, app: &dyn HudApp) -> Ini {
        let mut ini = base;
        if ini.keys().is_empty() {
            ini.push_comment("=====================================================================");
            ini.push_comment(" Configuracao do HUD (criada automaticamente).");
            ini.push_comment(" Linhas que comecam com ; ou # sao comentarios.");
            ini.push_comment(" Edite com o jogo fechado, ou mude tudo pelo painel dentro do jogo e");
            ini.push_comment(" use o botao \"Salvar preset\" (nome vazio = este arquivo).");
            ini.push_comment("=====================================================================");
        }
        self.cfg.write(&mut ini);
        app.write_settings(&mut ini);
        ini
    }

    fn save_to(&self, path: &std::path::Path, app: &dyn HudApp) -> std::io::Result<()> {
        let ini = self.build_ini(Ini::load(path), app);
        ini.save(path)
    }

    // ---------------------------------------------------------------- estado

    pub fn is_visible(&self) -> bool {
        self.cfg.enabled && (self.open || self.amount > 0.01)
    }

    /// O jogo deve ignorar movimento/camera agora?
    pub fn wants_input_lock(&self) -> bool {
        self.cfg.enabled && self.open && self.cfg.lock_input
    }

    /// O jogo deve mostrar o cursor do mouse agora?
    pub fn wants_cursor(&self) -> bool {
        self.cfg.enabled && self.open && self.cfg.mouse && self.cfg.show_cursor
    }

    /// Quais teclas esconder do jogo agora.
    pub fn swallow_mode(&self) -> SwallowMode {
        if !(self.cfg.enabled && self.open && self.cfg.swallow_keys) {
            SwallowMode::None
        } else if self.menu_st.editing {
            SwallowMode::All
        } else {
            SwallowMode::Nav
        }
    }

    /// Mostra uma mensagem passageira.
    pub fn say(&mut self, text: &str, error: bool) {
        self.toast = Some((text.to_string(), error));
        self.toast_left = TOAST_SECS;
    }

    fn set_open(&mut self, app: &mut dyn HudApp, open: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            self.menu_st.reset_view();
            self.presets = self.store.list();
            app.on_open();
        } else {
            self.menu_st.editing = false;
            app.on_close();
            let path = self.store.default_file.clone();
            if let Err(e) = self.save_to(&path, app) {
                self.say(&format!("{}: {}", crate::lang::tr("Erro ao salvar", "Could not save"), e), true);
            }
        }
    }

    // ---------------------------------------------------------------- o quadro

    /// Monta o quadro inteiro em `list`. `info` precisa ter `fps`, `dt`, `uptime`, `canvas`,
    /// `local_time` e `hud_class` preenchidos; o Host completa `k`, `menu_open` e `menu_amount`.
    pub fn frame(&mut self, app: &mut dyn HudApp, input: &InputFrame, info: &mut FrameInfo, list: &mut DrawList, measure: &mut dyn TextMeasure) {
        self.cfg.sanitize();
        let dt = info.dt.clamp(0.0001, 0.25);
        list.clear();

        // ---- abrir / fechar ----
        // o checker: este HUD existe na cena atual? (`active` = cartoes; `menu_ok` = painel F6)
        let active = app.active(info.scene);
        let menu_ok = app.menu_active(info.scene);
        // mudar entre "menu inicial" e "mapa" fecha o painel; jogando <-> Esc nao
        let in_map = |s: GameScene| matches!(s, GameScene::InGame | GameScene::Paused);
        let left_place = self.scene != info.scene && !(in_map(self.scene) && in_map(info.scene) && menu_ok);
        self.scene = info.scene;
        if input.hide && self.cfg.enabled && !self.menu_st.editing {
            self.hidden = !self.hidden;
        }
        if self.cfg.enabled {
            if self.open && (left_place || (input.escape && !self.menu_st.editing)) {
                self.set_open(app, false);
            } else if input.toggle && !self.menu_st.editing && (self.open || menu_ok) {
                let v = !self.open;
                self.set_open(app, v);
            }
        } else if self.open {
            self.set_open(app, false);
        }
        // cartoes: somem/aparecem suavemente
        let shown = if active && !self.hidden { 1.0 } else { 0.0 };
        self.overlay_fade = if self.cfg.animations { anim::follow(self.overlay_fade, shown, dt, 14.0) } else { shown };
        let target = if self.open { 1.0 } else { 0.0 };
        self.amount = if self.cfg.animations { anim::follow(self.amount, target, dt, 14.0) } else { target };
        self.menu_st.animate = self.cfg.animations;
        self.overlay_st.animate = self.cfg.animations;
        self.menu_st.can_type = self.can_type;
        if self.toast_left > 0.0 {
            self.toast_left -= dt;
            if self.toast_left <= 0.0 {
                self.toast = None;
            }
        }

        // a interface do jogo escala pelo LADO MENOR da tela (curva de DPI do Brick Rigs)
        let k = (info.canvas.0.min(info.canvas.1) as f32 / 1080.0).clamp(0.5, 4.0) * self.cfg.scale;
        if input.textures && self.cfg.enabled && !self.menu_st.editing {
            self.cfg.game_textures = !self.cfg.game_textures;
            let msg = if self.cfg.game_textures { crate::lang::tr("Texturas do jogo: LIGADAS (F8)", "Game textures: ON (F8)") } else { crate::lang::tr("Texturas do jogo: desligadas (F8)", "Game textures: off (F8)") };
            self.say(msg, false);
        }
        let skins = self.cfg.game_textures && self.textures_ready;
        let theme = self.theme.clone().with_style(self.cfg.ui_style as usize);
        info.k = k;
        info.menu_open = self.open;
        info.menu_amount = self.amount;
        if !self.cfg.enabled {
            self.last_counts = (0, 0);
            return;
        }
        let (vw, vh) = info.virtual_size();
        let opacity = self.cfg.opacity as f32 / 100.0;
        let (aa, rounded) = (self.cfg.quality >= 2, self.cfg.quality >= 1);
        let mut want_close = false;
        let mut new_toast: Option<(String, bool)> = None;
        let mut action: Option<PresetAction> = None;
        let none = InputFrame::default();

        // ---- overlay (os cartoes) ----
        if self.overlay_fade > 0.01 {
            let mut p = Painter::new(list, measure, k);
            p.aa = aa;
            p.rounded = rounded;
            p.skins = skins;
            p.alpha = self.overlay_fade;
            let mut ui = Ui::new(p, &theme, &mut self.overlay_st, &none, dt, false);
            ui.opacity = opacity;
            let mut cx = HudContext::new(&mut self.cfg, info);
            app.overlay(&mut ui, &mut cx);
            want_close |= cx.close;
            if cx.toast.is_some() {
                new_toast = cx.toast.take();
            }
        }

        // ---- painel de configuracao ----
        if self.amount > 0.01 {
            let ease = ease_out_cubic(self.amount);
            let t = theme.clone();
            let hint_h = 26.0;
            let top = 24.0 + (1.0 - ease) * 18.0;
            let w = t.panel_w.min(vw - 40.0).max(320.0);
            let h = (vh - 24.0 - 14.0 - hint_h).clamp(240.0, 940.0);
            let x = ((vw - w) * 0.5).max(0.0);
            let bar = app.preset_bar();
            let view = Rect::new(x, top, w, if bar { h - t.bar_h - 6.0 } else { h });
            let bar_r = Rect::new(x, top + h - t.bar_h, w, t.bar_h);

            let mut p = Painter::new(list, measure, k);
            p.aa = aa;
            p.rounded = rounded;
            p.skins = skins;
            p.alpha = ease;
            let mut ui = Ui::new(p, &t, &mut self.menu_st, input, dt, true);
            ui.opacity = opacity;
            {
                let mut cx = HudContext::new(&mut self.cfg, info);
                ui.scroll_area(view, |ui| app.menu(ui, &mut cx));
                want_close |= cx.close;
                if cx.toast.is_some() {
                    new_toast = cx.toast.take();
                }
            }
            if bar {
                action = ui.preset_bar(bar_r, &self.presets);
            }
            // mensagem passageira acima da barra
            if let Some((text, err)) = &self.toast {
                let a = (self.toast_left / 0.4).clamp(0.0, 1.0).min(((TOAST_SECS - self.toast_left) / 0.12).clamp(0.0, 1.0));
                let c = if *err { Color::hex(0xFF8F7E) } else { t.good };
                ui.toast(Rect::new(x, bar_r.y - t.ctrl_h - 8.0, w, t.ctrl_h), text, c, a);
            }
            // dica de teclas
            let hint = if crate::lang::is_portuguese() { format!("Setas: mover/ajustar   |   Enter: ativar   |   PgUp/PgDn: seções   |   Tab: presets   |   {} ou Esc: fechar", vk_name(self.cfg.hotkey)) } else { format!("Arrows: move/adjust   |   Enter: select   |   PgUp/PgDn: sections   |   Tab: presets   |   {} or Esc: close", vk_name(self.cfg.hotkey)) };
            let hr = Rect::new(x, top + h + 4.0, w, hint_h - 4.0);
            ui.p.text(hr, &hint, t.font_small, t.text_hint, crate::draw::Align::Center, false);
            // cursor proprio (so quando o do sistema esta escondido); por cima de tudo
            ui.draw_cursor();
        }

        if let Some((s, e)) = new_toast {
            self.say(&s, e);
        }
        if want_close {
            self.set_open(app, false);
        }
        if let Some(a) = action {
            self.run_action(app, a);
        }
        self.last_counts = list.counts();
    }

    // ---------------------------------------------------------------- presets

    fn run_action(&mut self, app: &mut dyn HudApp, action: PresetAction) {
        match action {
            PresetAction::Save(name) => {
                let Some(path) = self.store.path_of(&name) else {
                    self.say(crate::lang::tr("Nome inválido (use letras, números, espaço, - e _)", "Invalid name (use letters, numbers, space, - and _)"), true);
                    return;
                };
                let ini = self.build_ini(Ini::load(&path), app);
                match self.store.save(&name, &ini) {
                    Ok(_) => {
                        self.presets = self.store.list();
                        let msg = if name.trim().is_empty() { crate::lang::tr("Configurações salvas", "Settings saved").to_string() } else { format!("{} \"{}\"", crate::lang::tr("Preset salvo:", "Preset saved:"), name.trim()) };
                        self.say(&msg, false);
                    }
                    Err(e) => self.say(&format!("{}: {}", crate::lang::tr("Erro ao salvar", "Could not save"), e), true),
                }
            }
            PresetAction::Load(name) => match self.store.load(&name) {
                Some(ini) => {
                    let (en, hk) = (self.cfg.enabled, self.cfg.hotkey);
                    self.cfg.read(&ini);
                    // um preset nunca desliga o HUD nem troca a tecla (evita ficar trancado do lado de fora)
                    self.cfg.enabled = en;
                    self.cfg.hotkey = hk;
                    app.read_settings(&ini);
                    let msg = if name.trim().is_empty() { crate::lang::tr("Preset padrão carregado", "Default preset loaded").to_string() } else { format!("{} \"{}\"", crate::lang::tr("Preset carregado:", "Preset loaded:"), name.trim()) };
                    self.say(&msg, false);
                }
                None => self.say(crate::lang::tr("Preset não encontrado", "Preset not found"), true),
            },
            PresetAction::Delete(name) => {
                if name.trim().is_empty() {
                    self.say(crate::lang::tr("Digite o nome do preset que quer apagar", "Type the name of the preset to delete"), true);
                    return;
                }
                match self.store.delete(&name) {
                    Ok(()) => {
                        self.presets = self.store.list();
                        self.menu_st.preset_name.clear();
                        self.say(&format!("{} \"{}\"", crate::lang::tr("Preset apagado:", "Preset deleted:"), name.trim()), false);
                    }
                    Err(_) => self.say(crate::lang::tr("Preset não encontrado", "Preset not found"), true),
                }
            }
            PresetAction::ResetDefaults => {
                let (en, hk, eh) = (self.cfg.enabled, self.cfg.hotkey, self.cfg.ensure_hud);
                self.cfg = HudConfig::default();
                self.cfg.enabled = en;
                self.cfg.hotkey = hk;
                self.cfg.ensure_hud = eh;
                app.reset_settings();
                self.say(crate::lang::tr("Padrões restaurados (clique em Salvar para gravar)", "Defaults restored (press Save to keep them)"), false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::FakeMeasure;
    use crate::ui::SliderCfg;

    #[derive(Default)]
    struct Dummy {
        on: bool,
        level: f32,
        opened: u32,
        closed: u32,
    }

    impl HudApp for Dummy {
        fn overlay(&mut self, ui: &mut Ui, _cx: &mut HudContext) {
            ui.stat("FPS", "60", Color::rgb(255, 255, 255));
        }
        fn menu(&mut self, ui: &mut Ui, cx: &mut HudContext) {
            ui.title("Dummy");
            ui.section("Opcoes", |ui| {
                ui.toggle("Ligado", &mut self.on);
                ui.slider("Nivel", &mut self.level, &SliderCfg::new(0.0, 10.0).step(1.0));
            });
            crate::settings_ui::appearance(ui, cx.cfg);
        }
        fn write_settings(&self, ini: &mut Ini) {
            ini.set_bool("on", self.on);
            ini.set_f32("level", self.level);
        }
        fn read_settings(&mut self, ini: &Ini) {
            self.on = ini.get_bool("on", self.on);
            self.level = ini.get_f32("level", self.level);
        }
        fn reset_settings(&mut self) {
            self.on = false;
            self.level = 0.0;
        }
        fn on_open(&mut self) {
            self.opened += 1;
        }
        fn on_close(&mut self) {
            self.closed += 1;
        }
    }

    fn setup(tag: &str) -> (Host, Dummy, PathBuf) {
        let root = std::env::temp_dir().join(format!("brickhud_host_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut h = Host::new(HostOptions { default_file: root.join("t.ini"), presets_dir: root.join("presets"), theme: Theme::brick_rigs() });
        h.cfg.animations = false;
        let mut app = Dummy::default();
        h.load(&mut app);
        (h, app, root)
    }

    fn run(h: &mut Host, app: &mut Dummy, inp: InputFrame) -> DrawList {
        let mut l = DrawList::new();
        let mut info = FrameInfo::default();
        h.frame(app, &inp, &mut info, &mut l, &mut FakeMeasure);
        l
    }

    fn key(f: impl FnOnce(&mut InputFrame)) -> InputFrame {
        let mut i = InputFrame::default();
        f(&mut i);
        i
    }

    #[test]
    fn first_run_creates_documented_ini() {
        let (h, _app, root) = setup("first");
        let text = std::fs::read_to_string(&h.store.default_file).unwrap();
        assert!(text.contains("; tecla que abre/fecha o painel"));
        assert!(text.contains("on=0"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn toggle_opens_and_escape_closes() {
        let (mut h, mut app, root) = setup("open");
        let l = run(&mut h, &mut app, InputFrame::default());
        assert!(!h.open);
        // fechado: so o overlay (o menu nao desenha)
        assert!(l.cmds.iter().all(|c| !matches!(c, crate::draw::Cmd::Text { text, .. } if text == "Dummy")));
        let l = run(&mut h, &mut app, key(|i| i.toggle = true));
        assert!(h.open && app.opened == 1);
        assert!(l.cmds.iter().any(|c| matches!(c, crate::draw::Cmd::Text { text, .. } if text == "Dummy")));
        assert!(h.wants_input_lock());
        assert_eq!(h.swallow_mode(), SwallowMode::Nav);
        run(&mut h, &mut app, key(|i| i.escape = true));
        assert!(!h.open && app.closed == 1);
        assert_eq!(h.swallow_mode(), SwallowMode::None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cursor_is_requested_only_while_open_and_enabled() {
        let (mut h, mut app, root) = setup("cursor");
        assert!(!h.wants_cursor());
        run(&mut h, &mut app, key(|i| i.toggle = true));
        assert!(h.wants_cursor());
        h.cfg.show_cursor = false;
        assert!(!h.wants_cursor());
        h.cfg.show_cursor = true;
        h.cfg.mouse = false;
        assert!(!h.wants_cursor());
        h.cfg.mouse = true;
        run(&mut h, &mut app, key(|i| i.escape = true));
        assert!(!h.wants_cursor());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn software_cursor_appears_on_top_of_everything() {
        let (mut h, mut app, root) = setup("softcur");
        run(&mut h, &mut app, key(|i| i.toggle = true));
        let inp = key(|i| {
            i.mouse = Some(crate::geom::Vec2::new(500.0, 300.0));
            i.software_cursor = true;
        });
        let l = run(&mut h, &mut app, inp);
        // o ultimo comando desenhado e parte do cursor (branco), perto do mouse
        match l.cmds.last().unwrap() {
            crate::draw::Cmd::Rect { x, y, color, .. } => {
                assert_eq!((color.r, color.g, color.b), (255, 255, 255));
                assert!((*x - 500.0).abs() < 20.0 && (*y - 300.0).abs() < 30.0);
            }
            _ => panic!("o ultimo comando deveria ser o cursor"),
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[derive(Default)]
    struct Only(crate::scene::Scope, &'static str);
    impl HudApp for Only {
        fn scope(&self) -> crate::scene::Scope {
            self.0
        }
        fn overlay(&mut self, ui: &mut Ui, _cx: &mut HudContext) {
            ui.stat(self.1, "x", Color::rgb(255, 255, 255));
        }
        fn menu(&mut self, ui: &mut Ui, _cx: &mut HudContext) {
            ui.title(self.1);
        }
    }

    fn texts(l: &DrawList) -> Vec<String> {
        l.cmds.iter().filter_map(|c| match c { crate::draw::Cmd::Text { text, .. } => Some(text.clone()), _ => None }).collect()
    }

    #[test]
    fn scenes_show_each_hud_only_where_it_belongs() {
        use crate::scene::{GameScene, Scenes, Scope};
        let root = std::env::temp_dir().join(format!("brickhud_host_scenes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut h = Host::new(HostOptions { default_file: root.join("t.ini"), presets_dir: root.join("p"), theme: Theme::brick_rigs() });
        h.cfg.animations = false;
        let mut app = Scenes::new().add(Only(Scope::InGame, "JOGO")).add(Only(Scope::MainMenu, "MENU")).add(Only(Scope::Both, "AMBOS"));
        let mut go = |h: &mut Host, scene: GameScene, inp: InputFrame| {
            let mut l = DrawList::new();
            let mut info = FrameInfo { scene, ..FrameInfo::default() };
            h.frame(&mut app, &inp, &mut info, &mut l, &mut FakeMeasure);
            texts(&l)
        };
        let t = go(&mut h, GameScene::MainMenu, InputFrame::default());
        assert!(t.contains(&"MENU".into()) && t.contains(&"AMBOS".into()) && !t.contains(&"JOGO".into()), "{t:?}");
        let t = go(&mut h, GameScene::InGame, InputFrame::default());
        assert!(t.contains(&"JOGO".into()) && t.contains(&"AMBOS".into()) && !t.contains(&"MENU".into()), "{t:?}");
        let t = go(&mut h, GameScene::Unknown, InputFrame::default());
        assert!(t.contains(&"AMBOS".into()) && !t.contains(&"JOGO".into()) && !t.contains(&"MENU".into()), "{t:?}");
        // abre jogando; ao voltar para o menu o painel fecha sozinho
        go(&mut h, GameScene::InGame, InputFrame::default());
        go(&mut h, GameScene::InGame, key(|i| i.toggle = true));
        assert!(h.open);
        go(&mut h, GameScene::MainMenu, InputFrame::default());
        assert!(!h.open);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn hud_outside_its_scene_draws_nothing_and_cannot_open() {
        use crate::scene::{GameScene, Scope};
        let (mut h, _d, root) = setup("outside");
        let mut app = Only(Scope::InGame, "JOGO");
        let mut l = DrawList::new();
        let mut info = FrameInfo { scene: GameScene::MainMenu, ..FrameInfo::default() };
        h.frame(&mut app, &key(|i| i.toggle = true), &mut info, &mut l, &mut FakeMeasure);
        assert!(l.is_empty(), "{:?}", l.cmds.len());
        assert!(!h.open && !h.wants_input_lock() && !h.wants_cursor());
        assert_eq!(h.swallow_mode(), SwallowMode::None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pause_menu_hides_game_huds_and_shows_pause_huds() {
        use crate::scene::{GameScene, Scenes, Scope};
        let (mut h, _d, root) = setup("pause");
        let mut app = Scenes::new().add(Only(Scope::InGame, "SOME")).add(Only(Scope::PauseMenu, "ESC")).add(Only(Scope::InGameAndPause, "FICA"));
        let mut go = |h: &mut Host, scene: GameScene, inp: InputFrame| {
            let mut l = DrawList::new();
            let mut info = FrameInfo { scene, ..FrameInfo::default() };
            h.frame(&mut app, &inp, &mut info, &mut l, &mut FakeMeasure);
            texts(&l)
        };
        let has = |t: &[String], s: &str| t.iter().any(|x| x == s);
        let t = go(&mut h, GameScene::InGame, InputFrame::default());
        assert!(has(&t, "SOME") && has(&t, "FICA") && !has(&t, "ESC"), "{t:?}");
        let t = go(&mut h, GameScene::Paused, InputFrame::default());
        assert!(!has(&t, "SOME") && has(&t, "FICA") && has(&t, "ESC"), "{t:?}");
        // o painel aberto sobrevive a abrir/fechar o Esc, e no Esc ainda configura o HUD "de jogo"
        go(&mut h, GameScene::InGame, key(|i| i.toggle = true));
        let t = go(&mut h, GameScene::Paused, InputFrame::default());
        assert!(h.open && has(&t, "SOME"), "{t:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn hide_key_hides_and_restores_the_cards() {
        let (mut h, mut app, root) = setup("hide");
        assert!(!run(&mut h, &mut app, InputFrame::default()).is_empty());
        assert!(run(&mut h, &mut app, key(|i| i.hide = true)).is_empty());
        assert!(h.hidden);
        assert!(!run(&mut h, &mut app, key(|i| i.hide = true)).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn disabled_hud_draws_nothing_and_cannot_open() {
        let (mut h, mut app, root) = setup("disabled");
        h.cfg.enabled = false;
        let l = run(&mut h, &mut app, key(|i| i.toggle = true));
        assert!(l.is_empty());
        assert!(!h.open);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn menu_edits_apply_and_presets_roundtrip() {
        let (mut h, mut app, root) = setup("preset");
        run(&mut h, &mut app, key(|i| i.toggle = true));
        run(&mut h, &mut app, InputFrame::default());
        // foco no 1o widget: Enter liga o toggle "Ligado"
        run(&mut h, &mut app, key(|i| i.enter = true));
        assert!(app.on);
        // Tab vai para a barra de presets (campo de nome); Baixo -> "Salvar preset"; Enter
        run(&mut h, &mut app, key(|i| i.tab = true));
        run(&mut h, &mut app, key(|i| i.down = true));
        run(&mut h, &mut app, key(|i| i.enter = true));
        let saved = std::fs::read_to_string(&h.store.default_file).unwrap();
        assert!(saved.contains("on=1"), "arquivo:\n{saved}");
        // muda e restaura pelo botao "Restaurar padroes" (ultimo)
        for _ in 0..3 {
            run(&mut h, &mut app, key(|i| i.down = true));
        }
        run(&mut h, &mut app, key(|i| i.down = true)); // ainda nos botoes
        // (a navegacao dá a volta; o importante: a acao Reset zera o app)
        h.run_action(&mut app, PresetAction::ResetDefaults);
        assert!(!app.on);
        // carrega o preset padrao salvo: volta a ligado
        h.run_action(&mut app, PresetAction::Load(String::new()));
        assert!(app.on);
        // preset nomeado
        app.level = 7.0;
        h.run_action(&mut app, PresetAction::Save("Meu Preset".into()));
        app.level = 1.0;
        h.run_action(&mut app, PresetAction::Load("Meu Preset".into()));
        assert_eq!(app.level, 7.0);
        h.run_action(&mut app, PresetAction::Delete("Meu Preset".into()));
        assert!(h.store.list().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn preset_never_disables_hud_or_changes_hotkey() {
        let (mut h, mut app, root) = setup("lock");
        let mut ini = Ini::new();
        ini.set("enabled", "0");
        ini.set("hotkey", "F9");
        ini.set("scale", "1.5");
        h.store.save("hostil", &ini).unwrap();
        h.run_action(&mut app, PresetAction::Load("hostil".into()));
        assert!(h.cfg.enabled);
        assert_eq!(h.cfg.hotkey, 0x75);
        assert_eq!(h.cfg.scale, 1.5);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_names_are_rejected_with_error_toast() {
        let (mut h, mut app, root) = setup("badname");
        h.run_action(&mut app, PresetAction::Save("???".into()));
        assert!(matches!(&h.toast, Some((_, true))));
        h.run_action(&mut app, PresetAction::Delete(String::new()));
        assert!(matches!(&h.toast, Some((_, true))));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn quality_zero_uses_far_fewer_commands() {
        let (mut h, mut app, root) = setup("quality");
        run(&mut h, &mut app, key(|i| i.toggle = true));
        h.cfg.quality = 2;
        let smooth = run(&mut h, &mut app, InputFrame::default()).len();
        h.cfg.quality = 0;
        let flat = run(&mut h, &mut app, InputFrame::default()).len();
        assert!(flat * 2 < smooth, "reta={flat} lisa={smooth}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn animation_eases_open_amount() {
        let (mut h, mut app, root) = setup("anim");
        h.cfg.animations = true;
        run(&mut h, &mut app, key(|i| i.toggle = true));
        assert!(h.amount > 0.0 && h.amount < 1.0);
        for _ in 0..120 {
            run(&mut h, &mut app, InputFrame::default());
        }
        assert_eq!(h.amount, 1.0);
        let _ = std::fs::remove_dir_all(root);
    }
}
