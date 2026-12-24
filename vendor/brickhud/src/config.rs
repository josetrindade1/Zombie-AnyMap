//! # config - opcoes da **biblioteca** (comuns a todo mod que a usa)
//!
//! O mod tem as proprias opcoes (guardadas pelo `HudApp`); estas aqui sao as da biblioteca:
//! tecla de abrir, tamanho, qualidade do desenho, comportamento do teclado/mouse...
//! Tudo e salvo no mesmo `.ini` (veja [`HudConfig::write`] / [`HudConfig::read`]).

use crate::ini::{parse_vk, vk_name, Ini};

/// Opcoes da biblioteca. `HudConfig::default()` sao os valores de fabrica.
#[derive(Clone, Debug, PartialEq)]
pub struct HudConfig {
    /// Liga/desliga o HUD inteiro (so pelo `.ini`; o painel nao mostra, para voce nunca se trancar fora).
    pub enabled: bool,
    /// Tecla que abre/fecha o painel (codigo virtual do Windows; F6 = 0x75).
    pub hotkey: u32,
    /// Tecla que esconde/mostra todo o HUD (F7 = 0x76), util para capturas de tela.
    pub hide_hotkey: u32,
    /// Escala da interface (0.5 a 2.0; 1.0 = tamanho normal numa tela de 1080p).
    pub scale: f32,
    /// Opacidade dos fundos em % (30 a 100).
    pub opacity: u32,
    /// Qualidade do desenho: 0 = reto (mais leve), 1 = cantos arredondados, 2 = cantos lisos (anti-serrilhado).
    pub quality: u32,
    /// Animacoes (fade, bolinha do toggle deslizando, rolagem suave...).
    pub animations: bool,
    /// Estilo de cor do jogo: 0 Padrao, 1 Azul, 2 Ciano, 3 Cinza, 4 Laranja, 5 Violeta.
    pub ui_style: u32,
    /// Texto desenhado no tamanho e no negrito reais da fonte do jogo (nitido).
    pub native_font: bool,
    /// (experimental) Desenha botoes e caixas com as **texturas do proprio jogo**. F8 alterna.
    pub game_textures: bool,
    /// Converte as cores de sRGB para linear (recomendado; desligue se as cores ficarem escuras).
    pub gamma: bool,
    /// Troca letras acentuadas por letras simples (use se aparecerem quadradinhos no lugar dos acentos).
    pub ascii_text: bool,
    /// Com o painel aberto, pede ao jogo para ignorar movimento e camera.
    pub lock_input: bool,
    /// Com o painel aberto, impede que o jogo "veja" as teclas de navegacao (setas, Enter...).
    pub swallow_keys: bool,
    /// Usa o mouse (clique, arrastar, rodinha) com o painel aberto.
    pub mouse: bool,
    /// Com o painel aberto, pede ao jogo para mostrar o cursor do mouse (`bShowMouseCursor`).
    pub show_cursor: bool,
    /// Usa a rodinha do mouse para rolar o painel.
    pub wheel: bool,
    /// Parte do nome da fonte do jogo a usar (vazio = automatica). Os nomes aparecem no log.
    pub font: String,
    /// Plano B: se o jogo nao tiver HUD, pede para o PlayerController criar um (ClientSetHUD).
    pub ensure_hud: bool,
    /// Le dados do jogo (velocidade, altitude) para o HUD mostrar.
    pub game_data: bool,
    /// Log detalhado (recomendado enquanto voce testa).
    pub debug: bool,
}

impl Default for HudConfig {
    fn default() -> Self {
        HudConfig {
            enabled: true,
            hotkey: 0x75, // F6
            hide_hotkey: 0x76,
            scale: 1.0,
            opacity: 100,
            quality: 2,
            animations: true,
            ui_style: 0,
            native_font: true,
            game_textures: false,
            gamma: true,
            ascii_text: false,
            lock_input: true,
            swallow_keys: true,
            mouse: true,
            show_cursor: true,
            wheel: true,
            font: String::new(),
            ensure_hud: true,
            game_data: true,
            debug: true,
        }
    }
}

impl HudConfig {
    /// Mantem os valores dentro de limites seguros (um `.ini` editado a mao pode ter qualquer coisa).
    pub fn sanitize(&mut self) {
        self.scale = if self.scale.is_finite() { self.scale.clamp(0.5, 2.0) } else { 1.0 };
        self.opacity = self.opacity.clamp(30, 100);
        self.quality = self.quality.min(2);
        self.ui_style = self.ui_style.min(5);
        if self.hotkey == 0 || self.hotkey > 255 {
            self.hotkey = 0x75;
        }
        self.font = self.font.trim().chars().take(64).collect();
    }

    /// Le as opcoes de um `Ini` (chave ausente ou invalida = valor atual).
    pub fn read(&mut self, ini: &Ini) {
        self.enabled = ini.get_bool("hud_enabled", self.enabled);
        if let Some(k) = ini.get("hotkey").and_then(parse_vk) {
            self.hotkey = k;
        }
        if let Some(k) = ini.get("hide_hotkey").and_then(parse_vk) {
            self.hide_hotkey = k;
        }
        self.scale = ini.get_f32("scale", self.scale);
        self.opacity = ini.get_u32("opacity", self.opacity);
        self.quality = ini.get_u32("quality", self.quality);
        self.animations = ini.get_bool("animations", self.animations);
        self.ui_style = ini.get_u32("ui_style", self.ui_style);
        self.native_font = ini.get_bool("native_font", self.native_font);
        self.game_textures = ini.get_bool("game_textures", self.game_textures);
        self.gamma = ini.get_bool("gamma", self.gamma);
        self.ascii_text = ini.get_bool("ascii_text", self.ascii_text);
        self.lock_input = ini.get_bool("lock_input", self.lock_input);
        self.swallow_keys = ini.get_bool("swallow_keys", self.swallow_keys);
        self.mouse = ini.get_bool("mouse", self.mouse);
        self.show_cursor = ini.get_bool("show_cursor", self.show_cursor);
        self.wheel = ini.get_bool("wheel", self.wheel);
        self.font = ini.get_string("font", &self.font);
        self.ensure_hud = ini.get_bool("ensure_hud", self.ensure_hud);
        self.game_data = ini.get_bool("game_data", self.game_data);
        self.debug = ini.get_bool("hud_debug", self.debug);
        self.sanitize();
    }

    /// Grava as opcoes num `Ini` (chaves novas ganham um comentario explicativo).
    pub fn write(&self, ini: &mut Ini) {
        let b = |v: bool| if v { "1" } else { "0" };
        ini.set_doc("hud_enabled", b(self.enabled), "liga/desliga o HUD inteiro (1 = ligado, 0 = desligado)");
        ini.set_doc("hotkey", &vk_name(self.hotkey), "tecla que abre/fecha o painel: F1..F12, uma letra/numero (A-Z, 0-9) ou o codigo virtual do Windows");
        ini.set_doc("hide_hotkey", &vk_name(self.hide_hotkey), "tecla que esconde/mostra todo o HUD");
        ini.set_doc("scale", &format!("{}", self.scale), "tamanho da interface (0.5 a 2.0; 1.0 = normal)");
        ini.set_doc("opacity", &self.opacity.to_string(), "opacidade dos fundos em % (30 a 100)");
        ini.set_doc("quality", &self.quality.to_string(), "qualidade do desenho: 0 = reto (leve), 1 = cantos arredondados, 2 = cantos lisos (padrao)");
        ini.set_doc("animations", b(self.animations), "animacoes suaves (fade, toggles deslizando, rolagem)");
        ini.set_doc("ui_style", &self.ui_style.to_string(), "estilo de cor do jogo: 0 padrao, 1 azul, 2 ciano, 3 cinza, 4 laranja, 5 violeta");
        ini.set_doc("native_font", b(self.native_font), "texto no tamanho e negrito reais da fonte do jogo (nitido)");
        ini.set_doc("game_textures", b(self.game_textures), "(experimental) usa as texturas de botao do proprio jogo; a tecla F8 alterna");
        ini.set_doc("gamma", b(self.gamma), "converte as cores de sRGB para linear (1 = recomendado; ponha 0 se as cores ficarem escuras demais)");
        ini.set_doc("ascii_text", b(self.ascii_text), "1 = troca acentos por letras simples (use se aparecerem quadradinhos no lugar dos acentos)");
        ini.set_doc("lock_input", b(self.lock_input), "com o painel aberto, o jogo ignora movimento e camera");
        ini.set_doc("swallow_keys", b(self.swallow_keys), "com o painel aberto, o jogo nao recebe as teclas de navegacao (setas, Enter...) - evita guiar o veiculo sem querer");
        ini.set_doc("mouse", b(self.mouse), "usa o mouse (clique, arrastar, rodinha) com o painel aberto");
        ini.set_doc("show_cursor", b(self.show_cursor), "com o painel aberto, pede ao jogo para mostrar o cursor do mouse (se o cursor nao aparecer, o mod desenha um proprio)");
        ini.set_doc("wheel", b(self.wheel), "usa a rodinha do mouse para rolar o painel");
        ini.set_doc("font", &self.font, "parte do nome da fonte do jogo a usar (vazio = automatica). Os nomes disponiveis aparecem no log");
        ini.set_doc("ensure_hud", b(self.ensure_hud), "PLANO B (1 = ligado, padrao): o Brick Rigs nao cria um HUD sozinho; o mod pede um HUD ao jogador. Sem isso nada e desenhado");
        ini.set_doc("game_data", b(self.game_data), "le dados do jogo (velocidade e altitude do veiculo) para o HUD mostrar; 0 = nao le nada do jogo");
        ini.set_doc("hud_debug", b(self.debug), "log detalhado no arquivo .log (deixe 1 enquanto estiver testando)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_through_ini() {
        let mut c = HudConfig::default();
        c.scale = 1.25;
        c.opacity = 80;
        c.quality = 1;
        c.hotkey = 0x77;
        c.font = "Roboto".into();
        let mut ini = Ini::new();
        c.write(&mut ini);
        let mut d = HudConfig::default();
        d.read(&Ini::parse(&ini.to_text()));
        assert_eq!(c, d);
    }

    #[test]
    fn plan_b_and_cursor_are_on_by_default() {
        let c = HudConfig::default();
        assert!(c.ensure_hud, "o Brick Rigs nao tem AHUD: o plano B precisa vir ligado");
        assert!(c.show_cursor);
        // um .ini antigo, sem as chaves novas, continua valendo e herda os padroes novos
        let mut d = HudConfig::default();
        d.read(&Ini::parse("scale=1.2\n"));
        assert!(d.ensure_hud && d.show_cursor);
    }

    #[test]
    fn sanitize_clamps_garbage() {
        let mut c = HudConfig::default();
        c.read(&Ini::parse("scale=99\nopacity=1\nquality=9\nhotkey=999\n"));
        assert_eq!(c.scale, 2.0);
        assert_eq!(c.opacity, 30);
        assert_eq!(c.quality, 2);
        assert_eq!(c.hotkey, 0x75);
        c.read(&Ini::parse("scale=nan\n"));
        assert!(c.scale.is_finite());
    }

    #[test]
    fn written_file_is_documented() {
        let mut ini = Ini::new();
        HudConfig::default().write(&mut ini);
        let t = ini.to_text();
        assert!(t.contains("; tecla que abre/fecha o painel"));
        assert!(t.contains("hotkey=F6"));
        // todas as chaves tem comentario
        assert_eq!(t.matches("; ").count() >= ini.keys().len(), true);
    }
}
