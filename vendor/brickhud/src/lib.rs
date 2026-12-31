//! # brickhud
//!
//! Biblioteca de HUD **no estilo do menu do Brick Rigs** para mods feitos com
//! [brickrust](https://crates.io/crates/brickrust) e `brickworks`.
//!
//! Leia o guia completo em `docs/02-BIBLIOTECA-BRICKHUD.md`. Resumo da arquitetura:
//!
//! ```text
//!  seu mod (HudApp)          modulos puros (testaveis em qualquer PC)          so com a feature `engine`
//!  ┌────────────┐   ┌──────────────────────────────────────────────────┐   ┌─────────────────────────┐
//!  │ overlay()  │──►│ host  ─► ui (widgets) ─► draw (Painter) ─► shape │   │ runtime: hooks do jogo   │
//!  │ menu()     │   │  │         │                                      │──►│ engine : DrawRect/Text   │
//!  │ settings   │   │ presets  anim, theme, color, ini, input, config  │   │ sys    : teclado, mouse  │
//!  └────────────┘   └──────────────────────────────────────────────────┘   └─────────────────────────┘
//! ```

#![allow(static_mut_refs, non_snake_case, non_upper_case_globals, clippy::missing_safety_doc)]

pub mod anim;
pub mod app;
pub mod color;
pub mod config;
pub mod draw;
pub mod geom;
pub mod host;
pub mod icons;
pub mod ini;
pub mod input;
pub mod lang;
pub mod presets;
pub mod scene;
pub mod settings_ui;
pub mod shape;
pub mod text;
pub mod theme;
pub mod ui;

#[cfg(feature = "engine")]
pub mod engine;
#[cfg(feature = "engine")]
pub mod runtime;
#[cfg(feature = "engine")]
pub mod sys;

/// Atalhos: `use brickhud::prelude::*;` traz o que quase todo mod precisa.
pub mod prelude {
    pub use crate::app::{FrameInfo, HudApp, HudContext};
    pub use crate::color::Color;
    pub use crate::geom::{Rect, Vec2};
    pub use crate::ini::Ini;
    pub use crate::icons::Icon;
    pub use crate::scene::{GameScene, Scenes, Scope};
    pub use crate::settings_ui;
    pub use crate::theme::Theme;
    pub use crate::ui::{ButtonStyle, Corner, SliderCfg, Ui};
}

/// Reexportacoes usadas pela macro `declare_mod!` (para o seu mod nao precisar depender do brickworks).
#[cfg(feature = "engine")]
#[doc(hidden)]
pub mod reexport {
    pub use brickworks::modinfo::ModInfo;
}
