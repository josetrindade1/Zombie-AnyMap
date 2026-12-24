//! # scene - "estou no menu inicial ou jogando?" (o checker)
//!
//! Cada HUD diz **onde** quer aparecer com [`Scope`]; a biblioteca descobre a [`GameScene`] atual e
//! so desenha (e so deixa abrir o painel com F6) quando as duas combinam.
//!
//! ```ignore
//! impl HudApp for MeuHudDeCorrida {
//!     fn scope(&self) -> Scope { Scope::InGame }     // so dentro de um mapa
//!     // Scope::MainMenu = so no menu inicial | Scope::Both = nos dois (padrao)
//!     ...
//! }
//! ```
//!
//! ## Como a cena e descoberta
//! Pela **classe do `PlayerController`** do jogador (nomes conferidos no BR-SDK):
//!
//! | Classe (ou uma classe-mae) | Cena |
//! |---|---|
//! | `MenuPlayerController` | menu inicial |
//! | `BrickPlayerController` | jogando (inclui o editor de veiculos/mapas que use esse controller) |
//! | `PendingLevelPlayerController` | carregando (desconhecida) |
//! | qualquer outra | desconhecida (so HUDs `Scope::Both` aparecem) |
//!
//! ## Varios HUDs num mod so
//! [`Scenes`] junta varios `HudApp` e usa o `scope()` de cada um:
//!
//! ```ignore
//! Scenes::new().add(HudDeJogo::new()).add(HudDoMenu::new())
//! ```

use crate::app::{HudApp, HudContext};
use crate::ini::Ini;
use crate::ui::Ui;

/// Onde o jogador esta agora.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameScene {
    /// Ainda nao deu para saber (carregando, ou controller diferente).
    #[default]
    Unknown,
    /// Menu inicial (fora de um mapa).
    MainMenu,
    /// Dentro de um mapa, jogando.
    InGame,
    /// Dentro de um mapa, com a tela de menu do jogo aberta (Esc).
    Paused,
}

impl GameScene {
    pub fn is_in_game(self) -> bool {
        self == GameScene::InGame
    }

    pub fn is_main_menu(self) -> bool {
        self == GameScene::MainMenu
    }

    /// Nome para mostrar na tela / no log.
    pub fn label(self) -> &'static str {
        match self {
            GameScene::Unknown => "desconhecida",
            GameScene::MainMenu => "Menu inicial",
            GameScene::InGame => "Jogando",
            GameScene::Paused => "Menu do Esc",
        }
    }

    /// Descobre a cena pela heranca de classes do `PlayerController`, no formato
    /// `"BP_MenuPlayerController_C > MenuPlayerController > BasePlayerController > ..."`.
    ///
    /// ```
    /// use brickhud::scene::GameScene;
    /// let menu = "BP_MenuPlayerController_C > MenuPlayerController > BasePlayerController > PlayerController";
    /// assert_eq!(GameScene::from_class_chain(menu), GameScene::MainMenu);
    /// assert_eq!(GameScene::from_class_chain("BrickPlayerController > BasePlayerController"), GameScene::InGame);
    /// assert_eq!(GameScene::from_class_chain("PlayerController > Controller"), GameScene::Unknown);
    /// ```
    pub fn from_class_chain(chain: &str) -> GameScene {
        // compara o nome INTEIRO de cada classe (nao "contem"), para nao confundir nomes parecidos
        for class in chain.split('>').map(str::trim) {
            match class {
                "MenuPlayerController" => return GameScene::MainMenu,
                "BrickPlayerController" => return GameScene::InGame,
                "PendingLevelPlayerController" => return GameScene::Unknown,
                _ => {}
            }
        }
        GameScene::Unknown
    }
}

/// O pawn controlado e um **veiculo**? Ao dirigir, o Brick Rigs passa o controle para o proprio
/// `ABrickVehicle` (que e um `APawn`); o passageiro continua controlando o personagem.
///
/// ```
/// use brickhud::scene::is_vehicle_chain;
/// assert!(is_vehicle_chain("BP_BrickVehicle_C > BrickVehicle > Pawn > Actor"));
/// assert!(!is_vehicle_chain("BP_BrickCharacter_C > BrickCharacter > BaseCharacter > Character > Pawn"));
/// ```
pub fn is_vehicle_chain(chain: &str) -> bool {
    chain.split('>').any(|c| c.trim() == "BrickVehicle")
}

/// Onde um HUD quer aparecer (um conjunto de cenas).
///
/// | Constante | Jogando | Menu do Esc | Menu inicial |
/// |---|---|---|---|
/// | [`Scope::InGame`] - **some** quando abre o Esc | sim | nao | nao |
/// | [`Scope::PauseMenu`] - **so** no Esc | nao | sim | nao |
/// | [`Scope::InGameAndPause`] - nao some no Esc | sim | sim | nao |
/// | [`Scope::MainMenu`] | nao | nao | sim |
/// | [`Scope::Both`] - sempre (padrao) | sim | sim | sim |
///
/// Combine a vontade: `Scope::PauseMenu.and(Scope::MainMenu)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope(u8);

#[allow(non_upper_case_globals)]
impl Scope {
    pub const InGame: Scope = Scope(1);
    pub const MainMenu: Scope = Scope(2);
    pub const PauseMenu: Scope = Scope(4);
    pub const InGameAndPause: Scope = Scope(1 | 4);
    pub const Both: Scope = Scope(1 | 2 | 4);

    /// Uniao de duas escolhas.
    pub const fn and(self, o: Scope) -> Scope {
        Scope(self.0 | o.0)
    }

    /// Este HUD deve aparecer na cena `scene`? (Cena desconhecida: so quem e "sempre".)
    pub fn allows(self, scene: GameScene) -> bool {
        match scene {
            GameScene::InGame => self.0 & 1 != 0,
            GameScene::MainMenu => self.0 & 2 != 0,
            GameScene::Paused => self.0 & 4 != 0,
            GameScene::Unknown => self == Scope::Both,
        }
    }

    /// Posicao em [`Scope::LABELS`] (para guardar no `.ini` / usar num `picker`).
    pub fn to_index(self) -> usize {
        Scope::ALL.iter().position(|s| *s == self).unwrap_or(2)
    }

    pub fn from_index(i: usize) -> Scope {
        Scope::ALL.get(i).copied().unwrap_or(Scope::Both)
    }

    /// As escolhas, na mesma ordem de [`Scope::LABELS`] (0..=2 iguais a versao anterior).
    pub const ALL: [Scope; 5] = [Scope::InGame, Scope::MainMenu, Scope::Both, Scope::PauseMenu, Scope::InGameAndPause];
    pub const LABELS: [&'static str; 5] = ["Jogando (some no Esc)", "Menu inicial", "Sempre", "Só no Esc", "Jogando + Esc"];
}

impl Default for Scope {
    fn default() -> Self {
        Scope::Both
    }
}

/// Varios HUDs num mod so; cada um aparece onde o seu `scope()` mandar.
///
/// As opcoes de todos vao para o mesmo `.ini`: **use um prefixo diferente nas chaves de cada HUD**
/// (ex.: `menu_show`, `game_show`).
#[derive(Default)]
pub struct Scenes {
    apps: Vec<Box<dyn HudApp>>,
    /// opacidade atual de cada HUD (somem e aparecem suavemente)
    fades: Vec<f32>,
}

impl Scenes {
    pub fn new() -> Scenes {
        Scenes { apps: Vec::new(), fades: Vec::new() }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, app: impl HudApp + 'static) -> Scenes {
        self.apps.push(Box::new(app));
        self.fades.push(0.0);
        self
    }
}

impl HudApp for Scenes {
    fn active(&self, scene: GameScene) -> bool {
        self.apps.iter().any(|a| a.active(scene))
    }

    fn menu_active(&self, scene: GameScene) -> bool {
        self.apps.iter().any(|a| a.menu_active(scene))
    }

    fn overlay(&mut self, ui: &mut Ui, cx: &mut HudContext) {
        let (scene, dt, animate) = (cx.info.scene, cx.info.dt, cx.cfg.animations);
        let base = ui.p.alpha;
        for (a, fade) in self.apps.iter_mut().zip(self.fades.iter_mut()) {
            let target = if a.active(scene) { 1.0 } else { 0.0 };
            *fade = if animate { crate::anim::follow(*fade, target, dt, 14.0) } else { target };
            if *fade > 0.01 {
                ui.p.alpha = base * *fade;
                a.overlay(ui, cx);
            }
        }
        ui.p.alpha = base;
    }

    fn menu(&mut self, ui: &mut Ui, cx: &mut HudContext) {
        let scene = cx.info.scene;
        for a in self.apps.iter_mut().filter(|a| a.menu_active(scene)) {
            a.menu(ui, cx);
        }
    }

    fn write_settings(&self, ini: &mut Ini) {
        self.apps.iter().for_each(|a| a.write_settings(ini));
    }

    fn read_settings(&mut self, ini: &Ini) {
        self.apps.iter_mut().for_each(|a| a.read_settings(ini));
    }

    fn reset_settings(&mut self) {
        self.apps.iter_mut().for_each(|a| a.reset_settings());
    }

    fn on_open(&mut self) {
        self.apps.iter_mut().for_each(|a| a.on_open());
    }

    fn on_close(&mut self) {
        self.apps.iter_mut().for_each(|a| a.on_close());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_matrix() {
        use GameScene::*;
        for (scope, menu, game, pause, unknown) in [
            (Scope::InGame, false, true, false, false),
            (Scope::MainMenu, true, false, false, false),
            (Scope::Both, true, true, true, true),
            (Scope::PauseMenu, false, false, true, false),
            (Scope::InGameAndPause, false, true, true, false),
        ] {
            assert_eq!(scope.allows(Paused), pause, "{scope:?} no Esc");
            assert_eq!(scope.allows(MainMenu), menu, "{scope:?} no menu");
            assert_eq!(scope.allows(InGame), game, "{scope:?} jogando");
            assert_eq!(scope.allows(Unknown), unknown, "{scope:?} desconhecida");
            assert_eq!(Scope::from_index(scope.to_index()), scope);
        }
    }

    #[test]
    fn driver_pawn_is_the_vehicle_itself() {
        assert!(is_vehicle_chain("BrickVehicle > Pawn > Actor > Object"));
        assert!(!is_vehicle_chain("BrickCharacter > BaseCharacter > Character > Pawn"));
        assert!(!is_vehicle_chain("BrickVehicleDownloadReplicator > Actor")); // nome parecido nao conta
        assert!(!is_vehicle_chain(""));
    }

    #[test]
    fn scene_from_controller_chain() {
        let f = GameScene::from_class_chain;
        assert_eq!(f("BP_MenuPlayerController_C > MenuPlayerController > BasePlayerController > PlayerController > Controller"), GameScene::MainMenu);
        assert_eq!(f("BrickPlayerController > BasePlayerController > PlayerController"), GameScene::InGame);
        assert_eq!(f("PendingLevelPlayerController > BasePlayerController"), GameScene::Unknown);
        assert_eq!(f("BasePlayerController > PlayerController"), GameScene::Unknown);
        assert_eq!(f("MyBrickPlayerControllerX > PlayerController"), GameScene::Unknown); // nome parcial nao conta
        assert_eq!(f(""), GameScene::Unknown);
    }
}
