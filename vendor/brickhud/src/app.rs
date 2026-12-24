//! # app - a interface entre **o seu mod** e a biblioteca
//!
//! Para criar um HUD voce implementa um unico trait, [`HudApp`], e entrega o objeto a
//! biblioteca (veja `declare_mod!`). A biblioteca cuida de tudo o mais: achar o HUD do jogo,
//! desenhar a cada quadro, abrir/fechar o painel, teclado, mouse, rolagem, presets e `.ini`.
//!
//! ```ignore
//! struct MeuHud { mostrar_fps: bool }
//!
//! impl HudApp for MeuHud {
//!     // Desenhado SEMPRE (o mini-HUD). Use `ui.card(...)`.
//!     fn overlay(&mut self, ui: &mut Ui, cx: &mut HudContext) { ... }
//!
//!     // Desenhado so com o painel aberto (F6). Use `ui.section(...)`, `ui.toggle(...)`...
//!     fn menu(&mut self, ui: &mut Ui, cx: &mut HudContext) {
//!         ui.title("Meu HUD");
//!         ui.section("Opcoes", |ui| { ui.toggle("Mostrar FPS", &mut self.mostrar_fps); });
//!     }
//!
//!     // Presets / .ini: o que salvar, ler e restaurar
//!     fn write_settings(&self, ini: &mut Ini) { ini.set_bool("mostrar_fps", self.mostrar_fps); }
//!     fn read_settings(&mut self, ini: &Ini)  { self.mostrar_fps = ini.get_bool("mostrar_fps", true); }
//!     fn reset_settings(&mut self)            { *self = MeuHud { mostrar_fps: true }; }
//! }
//! ```

use crate::config::HudConfig;
use crate::ini::Ini;
use crate::scene::{GameScene, Scope};
use crate::ui::Ui;

/// Dados do jogo lidos da Unreal a cada quadro (so quando `game_data=1` e o jogador existe).
///
/// Vem de funcoes **estaveis da engine** (`AActor::GetVelocity`, `K2_GetActorLocation`) aplicadas ao
/// veiculo do jogador (ou ao proprio personagem, a pe). Nao depende de nomes de blueprints do jogo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameInfo {
    /// O jogador esta num veiculo (dirigindo ou de passageiro)?
    pub in_vehicle: bool,
    /// Esta no volante (controlando o veiculo)?
    pub is_driver: bool,
    /// Velocidade em km/h (do veiculo, ou do personagem a pe).
    pub speed_kmh: f32,
    /// Altitude em metros (eixo Z do mundo).
    pub altitude_m: f32,
    /// Velocidade vertical em m/s (positivo = subindo).
    pub vertical_ms: f32,
    /// Para onde a camera aponta: 0..360 graus (0 = eixo X do mundo, "Norte" do HUD).
    pub heading_deg: f32,
}

/// Informacoes do quadro atual (preenchidas pela biblioteca).
#[derive(Clone, Debug)]
pub struct FrameInfo {
    /// Quadros por segundo (suavizado).
    pub fps: f32,
    /// Duracao do ultimo quadro em segundos.
    pub dt: f32,
    /// Segundos desde que o mod carregou.
    pub uptime: f32,
    /// Tamanho do canvas do jogo em pixels reais.
    pub canvas: (i32, i32),
    /// Fator "pixel virtual -> pixel real" (1080p com escala 1.0 = 1.0).
    pub k: f32,
    /// Hora local `(hora, minuto, segundo)`, se o sistema informar.
    pub local_time: Option<(u32, u32, u32)>,
    /// Nome da classe do HUD do jogo (diagnostico).
    pub hud_class: String,
    /// O painel de configuracao esta aberto?
    pub menu_open: bool,
    /// De 0.0 (fechado) a 1.0 (aberto): para o overlay se esconder/aparecer junto.
    pub menu_amount: f32,
    /// Menu inicial, jogando ou desconhecida (veja o modulo `scene`).
    pub scene: GameScene,
    /// Dados do jogo (velocidade, altitude...), se disponiveis.
    pub game: Option<GameInfo>,
    /// Nomes das fontes (`UFont`) disponiveis no jogo (para o seletor de fonte).
    pub fonts: Vec<String>,
}

impl Default for FrameInfo {
    fn default() -> Self {
        FrameInfo { fps: 60.0, dt: 1.0 / 60.0, uptime: 0.0, canvas: (1920, 1080), k: 1.0, local_time: None, hud_class: String::new(), menu_open: false, menu_amount: 0.0, scene: GameScene::Unknown, game: None, fonts: Vec::new() }
    }
}

impl FrameInfo {
    /// Tamanho do canvas em **pixels virtuais**.
    pub fn virtual_size(&self) -> (f32, f32) {
        (self.canvas.0 as f32 / self.k, self.canvas.1 as f32 / self.k)
    }
}

/// Ferramentas que a biblioteca entrega ao seu `HudApp` a cada quadro.
pub struct HudContext<'a> {
    /// Opcoes da biblioteca (pode editar: o efeito e imediato).
    pub cfg: &'a mut HudConfig,
    pub info: &'a FrameInfo,
    pub(crate) close: bool,
    pub(crate) toast: Option<(String, bool)>,
}

impl<'a> HudContext<'a> {
    pub fn new(cfg: &'a mut HudConfig, info: &'a FrameInfo) -> HudContext<'a> {
        HudContext { cfg, info, close: false, toast: None }
    }

    /// Pede para fechar o painel.
    pub fn close_menu(&mut self) {
        self.close = true;
    }

    /// Mostra uma mensagem passageira ("Salvo!") sobre a barra de presets.
    pub fn say(&mut self, text: &str) {
        self.toast = Some((text.to_string(), false));
    }

    /// Como `say`, mas em tom de erro (vermelho).
    pub fn say_error(&mut self, text: &str) {
        self.toast = Some((text.to_string(), true));
    }
}

/// O que o seu mod precisa implementar.
pub trait HudApp {
    /// **Onde este HUD aparece**: `Scope::InGame` (so jogando), `Scope::MainMenu` (so no menu inicial)
    /// ou `Scope::Both` (nos dois, o padrao). Pode mudar em tempo real (ex.: uma opcao do usuario).
    fn scope(&self) -> Scope {
        Scope::Both
    }

    /// Ha algo para mostrar nesta cena? (So precisa mudar se voce juntar varios HUDs, como `Scenes`.)
    fn active(&self, scene: GameScene) -> bool {
        self.scope().allows(scene)
    }

    /// O painel (F6) deste HUD pode ser aberto nesta cena? No menu do Esc vale tambem o que vale
    /// jogando, para voce conseguir configurar um HUD "de jogo" com o cursor do menu.
    fn menu_active(&self, scene: GameScene) -> bool {
        self.active(scene) || (scene == GameScene::Paused && self.active(GameScene::InGame))
    }

    /// Desenhado **todo quadro**, com o painel aberto ou fechado (o mini-HUD).
    /// Nao recebe teclado nem mouse.
    fn overlay(&mut self, _ui: &mut Ui, _cx: &mut HudContext) {}

    /// Conteudo do painel de configuracao (so quando aberto). Ja esta dentro de uma area rolavel.
    fn menu(&mut self, ui: &mut Ui, cx: &mut HudContext);

    /// Grava as opcoes do seu mod no `Ini` (o botao "Salvar preset" e o `.ini` principal usam isto).
    /// Use `ini.set_doc("chave", "valor", "explicacao")` para o arquivo ficar documentado.
    fn write_settings(&self, _ini: &mut Ini) {}

    /// Le as opcoes do seu mod (ao iniciar e no botao "Carregar preset"). Chave ausente = mantenha o valor.
    fn read_settings(&mut self, _ini: &Ini) {}

    /// Volta as opcoes do seu mod aos valores de fabrica (botao "Restaurar padroes").
    fn reset_settings(&mut self) {}

    /// Mostrar a barra de presets no rodape do painel?
    fn preset_bar(&self) -> bool {
        true
    }

    /// O painel acabou de abrir.
    fn on_open(&mut self) {}

    /// O painel acabou de fechar.
    fn on_close(&mut self) {}
}
