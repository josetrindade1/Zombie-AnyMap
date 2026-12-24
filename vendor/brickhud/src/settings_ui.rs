//! # settings_ui - as secoes prontas "Aparencia" e "Comportamento"
//!
//! Para o seu mod oferecer, de graca, os controles das opcoes da propria biblioteca
//! (tamanho, opacidade, qualidade, teclado/mouse...), basta chamar dentro do `HudApp::menu`:
//!
//! ```ignore
//! brickhud::settings_ui::appearance(ui, cx.cfg);
//! brickhud::settings_ui::behavior(ui, cx.cfg);
//! ```

use crate::config::HudConfig;
use crate::ui::{SliderCfg, Ui};

/// Secao "Aparencia": tamanho, opacidade, qualidade, animacoes, cores e texto.
/// (Sem seletor de fonte; use [`appearance_fonts`] para te-lo.)
pub fn appearance(ui: &mut Ui, cfg: &mut HudConfig) {
    appearance_fonts(ui, cfg, &[]);
}

/// Como [`appearance`], mais um seletor de **fonte do texto** com as fontes do jogo
/// (`cx.info.fonts`). Trocar a fonte vale na hora; o item "Automática" = a padrao.
pub fn appearance_fonts(ui: &mut Ui, cfg: &mut HudConfig, fonts: &[String]) {
    ui.section("Aparência", |ui| {
        let mut scale = cfg.scale;
        if ui.slider("Tamanho da interface", &mut scale, &SliderCfg::new(0.5, 2.0).step(0.05).percent()) {
            cfg.scale = scale;
        }
        let mut op = cfg.opacity as f32;
        if ui.slider("Opacidade dos fundos", &mut op, &SliderCfg::new(30.0, 100.0).step(5.0).suffix("%")) {
            cfg.opacity = op.round() as u32;
        }
        let mut q = cfg.quality as usize;
        if ui.segmented("Qualidade do desenho", &mut q, &["Reta", "Arredondada", "Lisa"]) {
            cfg.quality = q as u32;
        }
        ui.toggle("Animações suaves", &mut cfg.animations);
        ui.toggle("Correção de cor (gama)", &mut cfg.gamma);
        ui.toggle("Texto sem acentos", &mut cfg.ascii_text);
        let styles: Vec<&str> = crate::theme::GAME_STYLES.iter().map(|s| s.0).collect();
        let mut st = cfg.ui_style as usize;
        if ui.picker("Estilo de cor do jogo", &mut st, &styles) {
            cfg.ui_style = st as u32;
        }
        ui.toggle("Texto nítido (fonte do jogo)", &mut cfg.native_font);
        ui.toggle("Texturas do jogo (F8)", &mut cfg.game_textures);
        if !fonts.is_empty() {
            let mut names: Vec<&str> = vec!["Automática"];
            names.extend(fonts.iter().map(|s| s.as_str()));
            let mut sel = crate::text::pick_name(&names[1..], &cfg.font).map(|i| i + 1).unwrap_or(0);
            if ui.picker("Fonte do texto", &mut sel, &names) {
                cfg.font = if sel == 0 { String::new() } else { names[sel].to_string() };
            }
        }
    });
}

/// Secao "Comportamento": travar movimento, teclado, mouse e log.
pub fn behavior(ui: &mut Ui, cfg: &mut HudConfig) {
    ui.section("Comportamento", |ui| {
        ui.toggle("Travar movimento (painel aberto)", &mut cfg.lock_input);
        ui.toggle("Bloquear setas/Enter no jogo", &mut cfg.swallow_keys);
        ui.toggle("Usar o mouse", &mut cfg.mouse);
        ui.enabled(cfg.mouse, |ui| {
            ui.toggle("Mostrar o cursor do mouse", &mut cfg.show_cursor);
        });
        ui.toggle("Rolar com a rodinha", &mut cfg.wheel);
        ui.toggle("Ler dados do jogo (velocidade...)", &mut cfg.game_data);
        ui.toggle("Log detalhado", &mut cfg.debug);
    });
}
