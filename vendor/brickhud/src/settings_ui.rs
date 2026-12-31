//! # settings_ui - as secoes prontas "Aparencia" e crate::lang::tr("Comportamento", "Behaviour")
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
/// (`cx.info.fonts`). Trocar a fonte vale na hora; o item crate::lang::tr("Automática", "Automatic") = a padrao.
pub fn appearance_fonts(ui: &mut Ui, cfg: &mut HudConfig, fonts: &[String]) {
    ui.section(crate::lang::tr("Aparência", "Appearance"), |ui| {
        let mut scale = cfg.scale;
        if ui.slider(crate::lang::tr("Tamanho da interface", "Interface size"), &mut scale, &SliderCfg::new(0.5, 2.0).step(0.05).percent()) {
            cfg.scale = scale;
        }
        let mut op = cfg.opacity as f32;
        if ui.slider(crate::lang::tr("Opacidade dos fundos", "Background opacity"), &mut op, &SliderCfg::new(30.0, 100.0).step(5.0).suffix("%")) {
            cfg.opacity = op.round() as u32;
        }
        let mut q = cfg.quality as usize;
        if ui.segmented(crate::lang::tr("Qualidade do desenho", "Drawing quality"), &mut q, &[crate::lang::tr("Reta", "Square"), crate::lang::tr("Arredondada", "Rounded"), crate::lang::tr("Lisa", "Smooth")]) {
            cfg.quality = q as u32;
        }
        ui.toggle(crate::lang::tr("Animações suaves", "Smooth animations"), &mut cfg.animations);
        ui.toggle(crate::lang::tr("Correção de cor (gama)", "Colour correction (gamma)"), &mut cfg.gamma);
        ui.toggle(crate::lang::tr("Texto sem acentos", "Text without accents"), &mut cfg.ascii_text);
        let styles: Vec<&str> = crate::theme::GAME_STYLES.iter().map(|s| english_style(s.0)).collect();
        let mut st = cfg.ui_style as usize;
        if ui.picker(crate::lang::tr("Estilo de cor do jogo", "Game colour style"), &mut st, &styles) {
            cfg.ui_style = st as u32;
        }
        ui.toggle(crate::lang::tr("Texto nítido (fonte do jogo)", "Sharp text (game font)"), &mut cfg.native_font);
        ui.toggle(crate::lang::tr("Texturas do jogo (F8)", "Game textures (F8)"), &mut cfg.game_textures);
        if !fonts.is_empty() {
            let mut names: Vec<&str> = vec![crate::lang::tr("Automática", "Automatic")];
            names.extend(fonts.iter().map(|s| s.as_str()));
            let mut sel = crate::text::pick_name(&names[1..], &cfg.font).map(|i| i + 1).unwrap_or(0);
            if ui.picker(crate::lang::tr("Fonte do texto", "Text font"), &mut sel, &names) {
                cfg.font = if sel == 0 { String::new() } else { names[sel].to_string() };
            }
        }
    });
}

/// Secao crate::lang::tr("Comportamento", "Behaviour"): travar movimento, teclado, mouse e log.
pub fn behavior(ui: &mut Ui, cfg: &mut HudConfig) {
    ui.section(crate::lang::tr("Comportamento", "Behaviour"), |ui| {
        ui.toggle(crate::lang::tr("Travar movimento (painel aberto)", "Lock movement (panel open)"), &mut cfg.lock_input);
        ui.toggle(crate::lang::tr("Bloquear setas/Enter no jogo", "Block arrows/Enter in game"), &mut cfg.swallow_keys);
        ui.toggle(crate::lang::tr("Usar o mouse", "Use the mouse"), &mut cfg.mouse);
        ui.enabled(cfg.mouse, |ui| {
            ui.toggle(crate::lang::tr("Mostrar o cursor do mouse", "Show the mouse cursor"), &mut cfg.show_cursor);
        });
        ui.toggle(crate::lang::tr("Rolar com a rodinha", "Scroll with the wheel"), &mut cfg.wheel);
        ui.toggle(crate::lang::tr("Ler dados do jogo (velocidade...)", "Read game data (speed...)"), &mut cfg.game_data);
        ui.toggle(crate::lang::tr("Log detalhado", "Detailed log"), &mut cfg.debug);
    });
}

fn english_style(name: &'static str) -> &'static str {
    let en = match name {
        "Padrão" => "Default",
        "Azul" => "Blue",
        "Ciano" => "Cyan",
        "Cinza" => "Grey",
        "Laranja" => "Orange",
        "Violeta" => "Violet",
        other => other,
    };
    if crate::lang::is_portuguese() {
        name
    } else {
        en
    }
}
