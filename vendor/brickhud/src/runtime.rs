//! # runtime - liga o `Host` ao Brick Rigs
//!
//! Este e o unico arquivo que "conhece" o jogo. Em uma figura:
//!
//! ```text
//!  jogo cria o HUD ───►  on_construct()  ───►  hook_hud()
//!  (AHUD, 1 por jogador)                       troca o ProcessEvent do objeto por pe_hook()
//!                                                     │
//!   a cada quadro o motor executa no HUD:             ▼
//!   ReceiveDrawHUD(SizeX, SizeY) ───────────►  pe_hook() ─► roda o original, depois hud_event()
//!                                                     │
//!                                                     ▼
//!                                      Runtime::frame()  (le o teclado, chama Host::frame,
//!                                                     │    trava o movimento, esconde teclas)
//!                                                     ▼
//!                                      DrawApi::flush()  = AHUD::DrawRect / DrawText
//! ```
//!
//! ## Por que `ReceiveDrawHUD`?
//! A Epic documenta que o Canvas do HUD *so e valido durante esse evento*. Como o motor o chama via
//! `ProcessEvent`, basta interceptar o `ProcessEvent` do objeto HUD e olhar qual funcao esta rodando.
//!
//! ## Por que copiar a vtable?
//! A tabela de funcoes virtuais da classe fica em memoria somente-leitura e e compartilhada por todas
//! as instancias. Copiamos a tabela para memoria nossa, trocamos **uma** entrada (ProcessEvent) e
//! apontamos so este objeto para a copia. Mais nada no jogo e alterado.

use crate::app::FrameInfo;
use crate::app::HudApp;
use crate::draw::DrawList;
use crate::engine::{self, log, DrawApi, EngineMeasure, FnCall, Global, ProcessEventFn};
use crate::geom::Vec2;
use crate::host::{Host, HostOptions, SwallowMode};
use crate::input::{InputFrame, KeyEdge};
use crate::scene::{is_vehicle_chain, GameScene};
use crate::sys::{self, msghook, vk};
use crate::theme::Theme;
use brickrust::ue::coreuobject::*;
use brickrust::ue::fname::FName;
use brickrust::ue::uclass::{UClass, UFunction};
use brickrust::utils::vtable::copy_vtable_estimate_size;
use core::mem::{offset_of, size_of, transmute};
use std::time::Instant;

/// Como o mod se apresenta.
pub struct Options {
    /// Base dos nomes de arquivo: `<stem>.ini`, `<stem>.log`, `<stem>_presets/`.
    pub file_stem: &'static str,
    pub version: &'static str,
    pub theme: Theme,
}

const KEY_COUNT: usize = 15;
const K_TOGGLE: usize = 0;
const K_UP: usize = 1;
const K_DOWN: usize = 2;
const K_LEFT: usize = 3;
const K_RIGHT: usize = 4;
const K_ENTER: usize = 5;
const K_ESC: usize = 6;
const K_TAB: usize = 7;
const K_PGUP: usize = 8;
const K_PGDN: usize = 9;
const K_HOME: usize = 10;
const K_END: usize = 11;
const K_BACK: usize = 12;
const K_HIDE: usize = 13;
const K_TEX: usize = 14;

struct Runtime {
    #[allow(dead_code)]
    opts: Options,
    host: Host,
    app: Box<dyn HudApp>,
    list: DrawList,
    api: Option<DrawApi>,
    probe_failed: bool,
    need_fonts: bool,
    textures_probed: bool,
    /// cache da cena: (classe do PlayerController, cena)
    scene_cache: (usize, GameScene),
    logged_scene: Option<GameScene>,
    /// `BrickGameInstance` (vive o jogo inteiro), para perguntar se o menu do Esc esta aberto.
    game_instance: *mut UObject,
    next_instance_search: u64,
    menu_method: u8,
    menu_open: bool,
    applied_font: String,
    font_names: Vec<String>,
    game_log_state: u8,
    /// cache: (classe do pawn, e um veiculo?)
    pawn_cache: (usize, bool),
    hud_class: String,
    // tempo
    last_frame: Instant,
    uptime: f32,
    frames: u64,
    fps: f32,
    // entrada
    keys: [KeyEdge; KEY_COUNT],
    mouse_prev_down: bool,
    /// O mouse ja se mexeu desde que o painel abriu? (prova de que o cursor esta livre, e nao preso no centro)
    mouse_live: bool,
    mouse_last: Option<(f32, f32)>,
    /// O mouse esta sendo usado neste momento (cursor visivel ou provadamente livre)?
    mouse_usable: bool,
    mouse_hw_visible: bool,
    open_frames: u32,
    cursor_diag_count: u32,
    // cursor do jogador (bShowMouseCursor)
    cursor_pc: *mut UObject,
    cursor_applied: bool,
    cursor_prev: bool,
    cursor_unavailable: bool,
    // diagnostico
    logged_open: bool,
    /// medias de FPS com o painel fechado e aberto (para o log de desempenho)
    fps_closed: f32,
    fps_open: (f32, u32),
    reported_draw_error: bool,
    logged_hook: bool,
    // trava de movimento
    input_controller: *mut UObject,
    move_locked: bool,
    look_locked: bool,
    lock_fail_count: u32,
    lock_given_up: bool,
}

static RT: Global<Option<Runtime>> = Global::new(None);
/// Para cada HUD ligado: (vtable nova, ProcessEvent original).
static HOOKS: Global<Vec<(usize, usize)>> = Global::new(Vec::new());
/// Estamos desenhando agora? Evita reentrada.
static IN_DRAW: Global<bool> = Global::new(false);
/// Indice do nome "ReceiveDrawHUD" na tabela de nomes da engine (0 = ainda nao procurado).
static DRAW_FNAME: Global<u64> = Global::new(0);
/// Funcoes ja vistas no HUD (so para o log de diagnostico).
static SEEN: Global<Vec<u64>> = Global::new(Vec::new());
static INITED: Global<bool> = Global::new(false);

// =============================================================================================
// 1. ENTRADA
// =============================================================================================

/// Inicia a biblioteca. Chamado pelo `mod_init` que a macro [`declare_mod!`] gera.
///
/// **Nenhuma funcao da engine pode ser chamada aqui** (ela ainda nao existe): so registramos os
/// hooks, e eles nos chamam quando chegar a hora.
pub unsafe fn start(anchor: usize, opts: Options, config_file: std::path::PathBuf, presets_dir: std::path::PathBuf, mut app: Box<dyn HudApp>) {
    if *INITED.get() {
        return;
    }
    *INITED.get() = true;

    // O carregador tenta abrir como DLL TUDO que esta em `brickworks/` (erro 193 no log dele):
    // o log fica na pasta do jogo, um nivel acima.
    let dir = sys::module_dir(anchor).unwrap_or_else(|| std::path::PathBuf::from("."));
    let log_name = format!("{}.log", opts.file_stem);
    let root = dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(&dir).to_path_buf();
    if root != dir {
        let _ = std::fs::remove_file(dir.join(&log_name)); // left there by older versions
    }
    engine::init_log(opts.file_stem, &root.join(&log_name));
    log!("{} v{} (brickhud {}) carregando | pasta do mod: {}", opts.file_stem, opts.version, env!("CARGO_PKG_VERSION"), dir.display());

    // prepara o brickrust (acha as funcoes da engine). Obrigatorio antes de qualquer outro uso.

    let mut host = Host::new(HostOptions {
        default_file: config_file,
        presets_dir,
        theme: opts.theme.clone(),
    });
    host.load(&mut *app);
    engine::set_debug(host.cfg.debug);
    log!("configuracao ({}): {:?}", host.store.default_file.display(), host.cfg);

    *RT.get() = Some(Runtime {
        opts,
        host,
        app,
        list: DrawList::new(),
        api: None,
        probe_failed: false,
        need_fonts: true,
        textures_probed: false,
        scene_cache: (0, GameScene::Unknown),
        logged_scene: None,
        game_instance: core::ptr::null_mut(),
        next_instance_search: 0,
        menu_method: 0,
        menu_open: false,
        applied_font: String::new(),
        font_names: Vec::new(),
        game_log_state: 0,
        pawn_cache: (0, false),
        hud_class: String::new(),
        last_frame: Instant::now(),
        uptime: 0.0,
        frames: 0,
        fps: 60.0,
        keys: [KeyEdge::default(); KEY_COUNT],
        mouse_prev_down: false,
        mouse_live: false,
        mouse_last: None,
        mouse_usable: false,
        mouse_hw_visible: false,
        open_frames: 0,
        cursor_diag_count: 0,
        cursor_pc: core::ptr::null_mut(),
        cursor_applied: false,
        cursor_prev: false,
        cursor_unavailable: false,
        logged_open: false,
        fps_closed: 0.0,
        fps_open: (0.0, 0),
        reported_draw_error: false,
        logged_hook: false,
        input_controller: core::ptr::null_mut(),
        move_locked: false,
        look_locked: false,
        lock_fail_count: 0,
        lock_given_up: false,
    });
    log!("hooks registrados; aguardando o jogo criar o HUD...");
}


// =============================================================================================
// 2. ACHAR O HUD E "GRUDAR" NELE
// =============================================================================================

/// Chamado para **cada objeto novo** da engine (milhares). Procuramos so os `AHUD`.
pub unsafe fn on_construct(_params: *mut FStaticConstructObjectParameters, obj: *mut UObjectBase) {
    if obj.is_null() {
        return;
    }
    let o = &*obj;
    // ignora o "molde" da classe (CDO): so interessam as instancias de verdade
    if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
        return;
    }
    if o.IsA("AHUD") {
        hook_hud(obj);
    }
}

/// Troca o `ProcessEvent` do objeto HUD pelo nosso `pe_hook`.
unsafe fn hook_hud(obj: *mut UObjectBase) {
    if HOOKS.get().iter().any(|(vt, _)| *vt == (*obj).vtable as usize) {
        return; // este HUD ja foi ligado
    }
    if let Some(rt) = RT.get().as_ref() {
        if !rt.host.cfg.enabled {
            return;
        }
    }

    // Posicao do ProcessEvent na tabela: vem do proprio layout `UObjectVTable` do brickrust
    // (nada de numero magico). Dividimos por 8 porque cada entrada tem o tamanho de um ponteiro.
    let slot = offset_of!(UObjectVTable, ProcessEvent) / size_of::<usize>();

    let (new_vtable, count) = copy_vtable_estimate_size((*obj).vtable);
    if slot >= count {
        log!("ERRO: vtable do HUD pequena demais ({} entradas) para o slot {}", count, slot);
        return;
    }
    let original = *new_vtable.add(slot);
    *new_vtable.add(slot) = pe_hook as *const () as usize;
    (*obj).vtable = new_vtable;
    HOOKS.get().push((new_vtable as usize, original));

    let cls = (*obj).class_private as *mut UClass;
    log!(
        "HUD ligado: classe '{}' | heranca: {} | ProcessEvent no slot {} (vtable ~{} entradas)",
        engine::class_name_of(obj as *mut UObject),
        engine::chain_string(cls),
        slot,
        count
    );
}

/// Depois de um mapa carregar, procura HUDs que ja existiam antes do nosso hook.
/// Tambem e o diagnostico mais importante: diz se este jogo TEM um AHUD.
pub unsafe fn on_load_map() {
    log!("mapa carregado");
    let mut found = 0;
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
            continue;
        }
        if o.IsA("AHUD") {
            found += 1;
            hook_hud(obj as *mut UObjectBase);
        }
    }
    log!("HUDs (AHUD) existentes neste mapa: {}", found);
    let mut plan_b = false;
    if let Some(rt) = RT.get().as_mut() {
        rt.need_fonts = true; // as fontes podem ter sido recarregadas junto com o mapa
        rt.textures_probed = false; // idem para as texturas
        rt.host.textures_ready = false;
        plan_b = rt.host.cfg.ensure_hud;
    }
    let plan_b_on = plan_b;
    if found == 0 {
        log!("este mapa nao tem nenhum AHUD (normal no Brick Rigs){}", if plan_b_on { "; o plano B vai criar um" } else { "; ATENCAO: ensure_hud=0, entao nada sera desenhado" });
    }
    if plan_b {
        ensure_hud();
    }
}

/// Chamado de tempos em tempos com o PlayerController local. No convidado de uma partida online o
/// controlador so chega DEPOIS de o mapa carregar (e o servidor ainda pode apagar o HUD dele), entao
/// criar o HUD so no carregamento deixava o convidado sem HUD nenhum.
pub unsafe fn ensure_hud_for(pc: *mut UObject) {
    static mut CREATED: u32 = 0;
    match RT.get().as_ref() {
        Some(rt) if rt.host.cfg.enabled && rt.host.cfg.ensure_hud => {}
        _ => return,
    }
    if pc.is_null() {
        return;
    }
    let Some(mut get) = FnCall::new(pc, "GetHUD") else { return };
    get.call();
    let hud = get.ret_ptr();
    if hud != 0 {
        hook_hud(hud as *mut UObjectBase); // nao faz nada se ja estiver ligado
        return;
    }
    let hud_class = engine::find_class("HUD");
    if hud_class.is_null() {
        return;
    }
    if let Some(mut set) = FnCall::new(pc, "ClientSetHUD") {
        if set.ptr("NewHUDClass", hud_class as usize) {
            set.call();
            if CREATED < 20 {
                CREATED += 1;
                log!("plano B (durante a partida): o jogador local estava sem HUD; ClientSetHUD chamado");
            }
        }
    }
}

/// **Plano B** (`ensure_hud=1`): para cada jogador local sem HUD, pede ao PlayerController para
/// criar um com `ClientSetHUD(NewHUDClass)` (funcao documentada da Unreal).
unsafe fn ensure_hud() {
    let hud_class = engine::find_class("HUD");
    if hud_class.is_null() {
        log!("plano B: nao achei a classe HUD");
        return;
    }
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) || !o.IsA("APlayerController") {
            continue;
        }
        let pc = obj as *mut UObject;
        // so o jogador local (nao o dos outros, em multiplayer)
        match FnCall::new(pc, "IsLocalController") {
            Some(mut c) => {
                c.call();
                if c.ret_u8() == 0 {
                    continue;
                }
            }
            None => continue,
        }
        if let Some(mut c) = FnCall::new(pc, "GetHUD") {
            c.call();
            if c.ret_ptr() != 0 {
                log!("plano B: o PlayerController ja tem HUD");
                continue;
            }
        }
        match FnCall::new(pc, "ClientSetHUD") {
            Some(mut c) => {
                if c.ptr("NewHUDClass", hud_class as usize) {
                    c.call();
                    log!("plano B: ClientSetHUD chamado");
                } else {
                    log!("plano B: ClientSetHUD tem parametros diferentes: {}", c.describe());
                }
            }
            None => log!("plano B: o PlayerController nao tem ClientSetHUD"),
        }
    }
}

// =============================================================================================
// 3. A INTERCEPTACAO: o ProcessEvent do HUD
// =============================================================================================

/// Substitui o `ProcessEvent` do objeto HUD. Rodamos o original primeiro (o jogo continua normal)
/// e so depois olhamos qual funcao foi.
unsafe extern "C" fn pe_hook(obj: *mut UObject, function: *mut UFunction, params: *mut ()) {
    let vtable = (*obj).vtable as usize;
    let mut original = 0usize;
    for (vt, orig) in HOOKS.get().iter() {
        if *vt == vtable {
            original = *orig;
            break;
        }
    }
    if original != 0 {
        let call: ProcessEventFn = transmute(original);
        call(obj, function, params);
        hud_event(obj, function, params, call);
    }
}

/// O HUD acabou de executar `function`. Se for o `ReceiveDrawHUD`, e hora de desenhar.
unsafe fn hud_event(hud: *mut UObject, function: *mut UFunction, params: *mut (), pe: ProcessEventFn) {
    if *IN_DRAW.get() || hud.is_null() || function.is_null() {
        return;
    }
    let name = &(*function).ustruct.ufield.uobject.name_private;
    let id = name.comparison_index as u64;

    // descobre (uma vez) o numero do nome "ReceiveDrawHUD": comparar numeros e bem mais barato que texto
    if *DRAW_FNAME.get() == 0 {
        *DRAW_FNAME.get() = FName::search_str("ReceiveDrawHUD").comparison_index as u64;
        if *DRAW_FNAME.get() == 0 {
            return;
        }
        log!("pronto para desenhar: ReceiveDrawHUD = nome #{}", *DRAW_FNAME.get());
    }

    // diagnostico: lista (uma vez cada) as funcoes que o HUD deste jogo executa
    if engine::debug_enabled() && SEEN.get().len() < 40 && !SEEN.get().contains(&id) {
        SEEN.get().push(id);
        log!("funcao executada no HUD: {}", engine::safe_name(name));
    }
    if id != *DRAW_FNAME.get() {
        return;
    }

    // ReceiveDrawHUD(int32 SizeX, int32 SizeY): o tamanho do Canvas em pixels
    let (sx, sy) = if params.is_null() {
        (1920, 1080)
    } else {
        let p = params as *const i32;
        (*p, *p.add(1))
    };
    if !(200..=16000).contains(&sx) || !(200..=16000).contains(&sy) {
        return;
    }
    let Some(rt) = RT.get().as_mut() else { return };
    *IN_DRAW.get() = true;
    rt.frame(hud, pe, sx, sy);
    *IN_DRAW.get() = false;
}

// =============================================================================================
// 4. O QUADRO
// =============================================================================================

impl Runtime {
    /// **O quadro.** `sx`/`sy` = tamanho do Canvas em pixels (vem do ReceiveDrawHUD).
    unsafe fn frame(&mut self, hud: *mut UObject, pe: ProcessEventFn, sx: i32, sy: i32) {
        // 1) tempo
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.0001, 0.25);
        self.last_frame = now;
        self.uptime += dt;
        self.frames += 1;
        let inst = 1.0 / dt;
        self.fps = if self.frames <= 2 { inst } else { self.fps * 0.92 + inst * 0.08 };

        // 2) primeiro quadro: acha as funcoes de desenho, instala o gancho de mensagens, escolhe a fonte
        if self.api.is_none() && !self.probe_failed {
            let cls = (*hud).class_private as *mut UClass;
            self.hud_class = engine::class_name_of(hud);
            log!("HUD em uso: classe '{}' | heranca: {}", self.hud_class, engine::chain_string(cls));
            match DrawApi::probe(hud) {
                Ok(a) => self.api = Some(a),
                Err(e) => {
                    log!("ERRO: {}; o mod nao vai desenhar nada.", e);
                    self.probe_failed = true;
                }
            }
            let ok = msghook::install();
            log!("gancho de mensagens (rodinha, digitacao, esconder teclas): {}", if ok { "instalado" } else { "FALHOU (o painel funciona so com o teclado)" });
        }
        if self.api.is_none() {
            return;
        }
        {
            let api = self.api.as_mut().unwrap();
            api.begin(hud, pe);
            if self.need_fonts || self.applied_font != self.host.cfg.font {
                self.need_fonts = false;
                self.applied_font = self.host.cfg.font.clone();
                self.font_names = Self::setup_font(api, &self.host.cfg.font);
            }
            if api.ref_h <= 0.0 && self.frames < 600 {
                api.calibrate();
            }
            api.native = self.host.cfg.native_font;
            if self.host.cfg.game_textures && !self.textures_probed {
                self.textures_probed = true;
                self.host.textures_ready = api.probe_textures();
                log!("texturas do jogo: {}", if self.host.textures_ready { "encontradas" } else { "indisponiveis (desenho proprio)" });
            }
            api.gamma = self.host.cfg.gamma;
            api.ascii = self.host.cfg.ascii_text;
        }
        if self.frames == 200 && !self.logged_hook {
            self.logged_hook = true;
            log!("gancho de mensagens: {} mensagens vistas ({})", msghook::seen(), if msghook::working() { "OK" } else { "NAO esta vendo mensagens: rodinha e digitacao indisponiveis" });
        }

        // 3) entrada
        let focus = sys::game_has_focus();
        let input = self.poll_input(dt, focus, (sx, sy));
        if input.textures && !self.textures_probed {
            self.textures_probed = true;
            if let Some(api) = self.api.as_mut() {
                self.host.textures_ready = api.probe_textures();
                log!("texturas do jogo: {}", if self.host.textures_ready { "encontradas" } else { "indisponiveis (desenho proprio)" });
            }
        }
        self.host.can_type = msghook::working();

        // 4) o quadro do HUD
        let was_open = self.host.open;
        let scene = self.detect_scene(hud);
        let mut info = FrameInfo {
            fps: self.fps,
            dt,
            uptime: self.uptime,
            canvas: (sx, sy),
            k: 1.0,
            local_time: sys::local_time(),
            hud_class: self.hud_class.clone(),
            menu_open: was_open,
            menu_amount: self.host.amount,
            scene,
            game: if self.host.cfg.game_data { self.read_game_info(hud) } else { None },
            fonts: self.font_names.clone(),
        };
        {
            let api = self.api.as_mut().unwrap();
            let mut meas = EngineMeasure { api };
            self.host.frame(&mut *self.app, &input, &mut info, &mut self.list, &mut meas);
        }
        engine::set_debug(self.host.cfg.debug);
        if self.host.open != was_open {
            log!("painel {}", if self.host.open { "ABERTO" } else { "fechado" });
        }

        // 5) cursor do mouse + travar movimento + esconder teclas do jogo
        self.sync_cursor(hud);
        self.sync_input_lock(hud);
        self.cursor_diagnostics();
        self.performance_log();
        let mode = self.host.swallow_mode();
        let m = match mode {
            SwallowMode::None => 0,
            SwallowMode::Nav => 1,
            SwallowMode::All => 2,
        };
        msghook::set_swallow(m, self.host.open && self.host.cfg.wheel, self.host.open && self.mouse_usable, self.host.cfg.hotkey);

        // 6) desenho
        {
            let api = self.api.as_mut().unwrap();
            api.flush(&self.list, self.host.theme.faux_bold);
            if let Some(e) = api.error.take() {
                if !self.reported_draw_error {
                    self.reported_draw_error = true;
                    log!("ERRO de desenho: {}", e);
                }
            }
        }
        if self.frames == 3 {
            let (r, t) = self.host.last_counts;
            log!("desenhando: canvas {}x{} | k={:.2} | fonte {} | ref_h={:.1} | {:.0} FPS | {} retangulos, {} textos", sx, sy, info.k, self.api.as_ref().unwrap().font, self.api.as_ref().unwrap().ref_h, self.fps, r, t);
        }
        if self.host.open && !self.logged_open {
            self.logged_open = true;
            let (r, t) = self.host.last_counts;
            log!("painel aberto: {} retangulos + {} textos por quadro ({} chamadas ao jogo)", r, t, self.api.as_ref().unwrap().calls);
        }
    }

    /// **O checker**: menu inicial ou jogando? Olha a classe do `PlayerController` do HUD
    /// (veja `scene::GameScene::from_class_chain`). So recalcula quando a classe muda.
    unsafe fn detect_scene(&mut self, hud: *mut UObject) -> GameScene {
        let pc = engine::read_ptr(hud, "PlayerOwner");
        if pc.is_null() || (*pc).class_private.is_null() {
            return GameScene::Unknown;
        }
        let cls = (*pc).class_private as usize;
        if self.scene_cache.0 != cls {
            let chain = engine::chain_string((*pc).class_private as *mut UClass);
            self.scene_cache = (cls, GameScene::from_class_chain(&chain));
            log!("PlayerController: {}", chain);
        }
        let mut scene = self.scene_cache.1;
        // dentro de um mapa: a tela do Esc esta aberta?
        if scene == GameScene::InGame && self.game_menu_open(pc) {
            scene = GameScene::Paused;
        }
        if self.logged_scene != Some(scene) {
            self.logged_scene = Some(scene);
            log!("cena: {}", scene.label());
        }
        scene
    }

    /// A tela de menu do jogo (Esc) esta aberta?
    ///
    /// Pergunta ao proprio jogo: `BrickGameInstance.WindowManagerWidget.IsMenuOpen()` (BR-SDK).
    /// Se isso nao existir nesta versao, usa o plano B: o jogo esta mostrando o cursor?
    unsafe fn game_menu_open(&mut self, pc: *mut UObject) -> bool {
        if self.game_instance.is_null() && self.frames >= self.next_instance_search {
            self.next_instance_search = self.frames + 300;
            self.game_instance = engine::find_instance("BrickGameInstance");
        }
        if !self.game_instance.is_null() {
            let wm = engine::read_ptr(self.game_instance, "WindowManagerWidget");
            if !wm.is_null() {
                if let Some(mut c) = FnCall::new(wm, "IsMenuOpen") {
                    c.call();
                    self.menu_open = c.ret_u8() != 0;
                    if self.menu_method != 1 {
                        self.menu_method = 1;
                        log!("menu do Esc: usando WindowManagerWidget.IsMenuOpen()");
                    }
                    return self.menu_open;
                }
            }
        }
        // plano B: cursor visivel = algum menu aberto (ignorando o cursor que NOS ligamos)
        if !self.cursor_applied {
            if let Ok(b) = engine::bool_prop(pc, "bShowMouseCursor") {
                self.menu_open = b.get();
                if self.menu_method != 2 {
                    self.menu_method = 2;
                    log!("menu do Esc: IsMenuOpen indisponivel; usando o cursor do jogo como indicio");
                }
            }
        }
        self.menu_open
    }

    /// Le velocidade e altitude do jogador (do veiculo em que ele esta sentado, ou do personagem a pe).
    ///
    /// Usa **so funcoes estaveis da engine** (`APlayerController::K2_GetPawn`, `AActor::GetVelocity`,
    /// `AActor::K2_GetActorLocation`) mais, para achar o veiculo, `GetVehicleSeat` (do personagem do
    /// Brick Rigs) e `GetVehicle` (do assento) — conforme o BR-SDK. Se alguma funcao nao existir
    /// nesta versao, cai no personagem; se nada funcionar devolve `None` (e o log diz uma vez).
    unsafe fn read_game_info(&mut self, hud: *mut UObject) -> Option<crate::app::GameInfo> {
        let pc = engine::read_ptr(hud, "PlayerOwner");
        let pawn = engine::call_ptr(pc, "K2_GetPawn") as *mut UObject;
        if pawn.is_null() {
            if self.game_log_state == 0 {
                self.game_log_state = 1;
                log!("dados do jogo: ainda sem personagem (normal no menu); tento de novo a cada quadro");
            }
            return None;
        }
        // Motorista: o jogo entrega o controle ao proprio veiculo, entao o pawn JA E o veiculo.
        // Passageiro: o pawn continua sendo o personagem, sentado num assento.
        let pawn_class = (*pawn).class_private as usize;
        if self.pawn_cache.0 != pawn_class {
            let chain = engine::chain_string((*pawn).class_private as *mut UClass);
            self.pawn_cache = (pawn_class, is_vehicle_chain(&chain));
            log!("pawn controlado: {} | e veiculo: {}", chain, self.pawn_cache.1);
        }
        let is_driver = self.pawn_cache.1;
        let vehicle = if is_driver {
            pawn
        } else {
            let seat = engine::call_ptr(pawn, "GetVehicleSeat") as *mut UObject;
            if seat.is_null() { core::ptr::null_mut() } else { engine::call_ptr(seat, "GetVehicle") as *mut UObject }
        };
        let target = if vehicle.is_null() { pawn } else { vehicle };
        let vel = engine::call_vec3(target, "GetVelocity");
        let loc = engine::call_vec3(target, "K2_GetActorLocation");
        let (Some(v), Some(l)) = (vel, loc) else {
            if self.game_log_state != 3 {
                self.game_log_state = 3;
                log!("AVISO dados do jogo: GetVelocity/K2_GetActorLocation indisponiveis em '{}'; desligando a leitura", engine::class_name_of(target));
            }
            return None;
        };
        if self.game_log_state != 2 {
            self.game_log_state = 2;
            log!("dados do jogo OK: personagem '{}' | veiculo: {}", engine::class_name_of(pawn), if vehicle.is_null() { "nenhum (a pe)".to_string() } else { engine::class_name_of(vehicle) });
        }
        // unidades da Unreal: centimetros e cm/s
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() * 0.036;
        // FRotator = (Pitch, Yaw, Roll): o Yaw e o rumo da camera
        let heading = engine::call_vec3(pc, "GetControlRotation").map(|r| (r[1] as f32).rem_euclid(360.0)).unwrap_or(0.0);
        Some(crate::app::GameInfo { is_driver, heading_deg: heading, in_vehicle: !vehicle.is_null(), speed_kmh: speed as f32, altitude_m: (l[2] / 100.0) as f32, vertical_ms: (v[2] / 100.0) as f32 })
    }

    /// Escolhe a fonte (config `font` ou a Roboto da engine) e registra as disponiveis no log.
    unsafe fn setup_font(api: &mut DrawApi, want: &str) -> Vec<String> {
        let fonts = engine::list_fonts();
        log!("fontes (UFont) disponiveis no jogo: {}", fonts.len());
        if engine::debug_enabled() {
            let names: Vec<&str> = fonts.iter().take(60).map(|(_, n)| n.as_str()).collect();
            log!("  {}", names.join(", "));
        }
        let names: Vec<String> = fonts.iter().map(|(_, n)| n.clone()).collect();
        match engine::pick_font(&fonts, want) {
            Some((ptr, name)) => {
                if api.set_font(ptr) {
                    log!("fonte escolhida: {} (ref_h = {:.1})", if api.font != 0 { name } else { "padrao da engine".to_string() }, api.ref_h);
                } else {
                    log!("AVISO: nao consegui medir texto (ainda); vou tentar de novo nos proximos quadros");
                }
            }
            None => {
                if !want.is_empty() {
                    log!("AVISO: nenhuma fonte com '{}' no nome; usando a padrao da engine", want);
                }
                api.set_font(0);
                log!("fonte: padrao da engine (ref_h = {:.1})", api.ref_h);
            }
        }
        names
    }

    /// Le teclado e mouse deste quadro. (Todas as teclas sao consultadas sempre, para a deteccao de borda ficar certa.)
    fn poll_input(&mut self, dt: f32, focus: bool, canvas: (i32, i32)) -> InputFrame {
        let cfg = &self.host.cfg;
        let down = |code: i32| focus && sys::key_is_down(code);
        let keys = &mut self.keys;
        let mut hit = |i: usize, d: bool, repeat: bool| keys[i].update(d, dt, repeat);
        let mut f = InputFrame::default();
        f.toggle = hit(K_TOGGLE, down(cfg.hotkey as i32), false);
        f.textures = hit(K_TEX, down(0x77), false);
        f.hide = hit(K_HIDE, down(cfg.hide_hotkey as i32), false);
        f.up = hit(K_UP, down(vk::UP) || down(vk::NUMPAD8), true);
        f.down = hit(K_DOWN, down(vk::DOWN) || down(vk::NUMPAD2), true);
        f.left = hit(K_LEFT, down(vk::LEFT) || down(vk::NUMPAD4), true);
        f.right = hit(K_RIGHT, down(vk::RIGHT) || down(vk::NUMPAD6), true);
        f.enter = hit(K_ENTER, down(vk::ENTER), false);
        f.escape = hit(K_ESC, down(vk::ESCAPE), false);
        f.tab = hit(K_TAB, down(vk::TAB), false);
        f.page_up = hit(K_PGUP, down(vk::PAGE_UP), true);
        f.page_down = hit(K_PGDN, down(vk::PAGE_DOWN), true);
        f.home = hit(K_HOME, down(vk::HOME), false);
        f.end = hit(K_END, down(vk::END), false);
        f.backspace = hit(K_BACK, down(vk::BACK), true);
        f.shift = down(vk::SHIFT);
        f.ctrl = down(vk::CONTROL);

        // letras digitadas (so chegam enquanto o campo de nome esta em edicao) e rodinha
        msghook::take_chars(&mut f.typed);
        let wheel = msghook::take_wheel();
        if self.host.open && cfg.wheel {
            f.wheel = wheel;
        }
        // mouse: so com o painel aberto e **depois que ele se mexer** (prova de que o cursor esta livre).
        // Se o jogo o mantiver preso no centro, ignoramos: senao um clique "sem querer" ativaria o item do meio.
        self.mouse_usable = false;
        if self.host.open && cfg.mouse && focus {
            if let Some(m) = sys::mouse(canvas) {
                self.mouse_hw_visible = m.hardware_visible;
                let moved = self.mouse_last.map(|(x, y)| (x - m.x).abs() > 1.5 || (y - m.y).abs() > 1.5).unwrap_or(false);
                if moved {
                    self.mouse_live = true;
                }
                self.mouse_last = Some((m.x, m.y));
                if self.mouse_live {
                    self.mouse_usable = true;
                    f.mouse = Some(Vec2::new(m.x, m.y));
                    f.software_cursor = !m.hardware_visible;
                    f.mouse_down = m.down;
                    f.mouse_pressed = m.down && !self.mouse_prev_down;
                    f.mouse_released = !m.down && self.mouse_prev_down;
                    self.mouse_prev_down = m.down;
                } else {
                    self.mouse_prev_down = false;
                }
            } else {
                self.mouse_prev_down = false;
            }
        } else {
            self.mouse_prev_down = false;
            self.mouse_live = false;
            self.mouse_last = None;
        }
        f
    }

    /// Pede ao jogo para mostrar o cursor do mouse enquanto o painel esta aberto.
    ///
    /// Durante a partida o Brick Rigs esconde o cursor (`PlayerController.bShowMouseCursor = false`)
    /// e usa o mouse para a camera. Ligamos essa variavel (e guardamos o valor anterior para
    /// restaurar ao fechar). A variavel e um **bit**: `engine::bool_prop` valida o layout antes
    /// de qualquer escrita. Se nao der, o mod desenha um cursor proprio (ver `Ui::draw_cursor`).
    unsafe fn sync_cursor(&mut self, hud: *mut UObject) {
        if self.cursor_unavailable {
            return;
        }
        let want = self.host.wants_cursor();
        let pc = engine::read_ptr(hud, "PlayerOwner");
        if pc.is_null() {
            return;
        }
        if self.cursor_pc != pc {
            // outro PlayerController: o estado antigo nao vale para ele
            self.cursor_pc = pc;
            self.cursor_applied = false;
            self.cursor_prev = false;
        }
        // reaplica de tempos em tempos: se o jogo desligar o cursor por conta propria, ligamos de novo
        let due = want != self.cursor_applied || (want && self.frames % 30 == 0);
        if !due {
            return;
        }
        match engine::bool_prop(pc, "bShowMouseCursor") {
            Ok(bp) => {
                if want {
                    if !self.cursor_applied {
                        self.cursor_prev = bp.get();
                        log!("cursor: bShowMouseCursor era {} -> ligando", self.cursor_prev);
                    }
                    bp.set(true);
                    self.cursor_applied = true;
                } else {
                    bp.set(self.cursor_prev);
                    self.cursor_applied = false;
                    log!("cursor: bShowMouseCursor restaurado para {}", self.cursor_prev);
                }
            }
            Err(e) => {
                log!("AVISO cursor: {}; vou usar o cursor proprio do mod.", e);
                self.cursor_unavailable = true;
            }
        }
    }

    /// Uma vez por sessao: compara o FPS com o painel fechado e aberto.
    fn performance_log(&mut self) {
        if self.fps_open.1 == u32::MAX {
            return;
        }
        if !self.host.open {
            self.fps_closed = self.fps;
            self.fps_open = (0.0, 0);
            return;
        }
        self.fps_open.0 += self.fps;
        self.fps_open.1 += 1;
        if self.fps_open.1 == 240 {
            let (r, t) = self.host.last_counts;
            log!("desempenho: ~{:.0} FPS com o painel fechado, ~{:.0} FPS aberto ({} retangulos, {} textos). Se pesar: quality=1", self.fps_closed, self.fps_open.0 / 240.0, r, t);
            self.fps_open.1 = u32::MAX;
        }
    }

    /// Escreve no log (3 vezes por sessao) o estado do mouse meio segundo depois do painel abrir.
    fn cursor_diagnostics(&mut self) {
        if !self.host.open {
            self.open_frames = 0;
            return;
        }
        self.open_frames += 1;
        if self.open_frames == 45 && self.cursor_diag_count < 3 {
            self.cursor_diag_count += 1;
            log!(
                "mouse: cursor do sistema visivel={} | mouse se mexeu={} | usando mouse={} | cursor proprio={} | cursor forcado={}",
                self.mouse_hw_visible,
                self.mouse_live,
                self.mouse_usable,
                self.mouse_usable && !self.mouse_hw_visible,
                self.cursor_applied
            );
        }
    }

    /// Mantem os bloqueios de movimento e camera alinhados ao estado do painel.
    ///
    /// As funcoes `SetIgnoreMoveInput/SetIgnoreLookInput` **acumulam** chamadas (3x true exige 3x
    /// false). Por isso so chamamos quando o estado realmente muda.
    unsafe fn sync_input_lock(&mut self, hud: *mut UObject) {
        let mut want = self.host.wants_input_lock();
        if self.lock_given_up {
            want = false;
        }
        let pc = engine::read_ptr(hud, "PlayerOwner");
        if pc.is_null() {
            // PlayerOwner pode ficar nulo por um quadro numa transicao. Nao descartamos o estado
            // anterior para nao repetir um TRUE ja aplicado.
            if want != self.move_locked || want != self.look_locked {
                self.lock_fail_count = self.lock_fail_count.saturating_add(1);
            } else {
                self.lock_fail_count = 0;
            }
        } else {
            // troca de PlayerController: o estado antigo nao descreve o novo objeto
            if self.input_controller != pc {
                self.input_controller = pc;
                self.move_locked = false;
                self.look_locked = false;
                self.lock_fail_count = 0;
            }
            if want == self.move_locked && want == self.look_locked {
                self.lock_fail_count = 0;
                return;
            }
            let mut failed = false;
            if self.move_locked != want {
                if set_input_component(pc, "SetIgnoreMoveInput", "bNewMoveInput", want) {
                    self.move_locked = want;
                } else {
                    failed = true;
                }
            }
            if self.look_locked != want {
                if set_input_component(pc, "SetIgnoreLookInput", "bNewLookInput", want) {
                    self.look_locked = want;
                } else {
                    failed = true;
                }
            }
            if failed {
                self.lock_fail_count = self.lock_fail_count.saturating_add(1);
            } else {
                self.lock_fail_count = 0;
                if engine::debug_enabled() {
                    log!("movimento {}", if want { "TRAVADO (painel aberto)" } else { "liberado" });
                }
            }
        }
        if self.lock_fail_count >= 120 && !self.lock_given_up {
            self.lock_given_up = true;
            log!("AVISO: nao consegui controlar o bloqueio de movimento/camera; desativando o bloqueio e tentando liberar o que ja foi travado.");
        }
    }
}

/// Altera um dos bloqueios do PlayerController.
unsafe fn set_input_component(pc: *mut UObject, func: &'static str, param: &'static str, on: bool) -> bool {
    let Some(mut call) = FnCall::new(pc, func) else {
        return false;
    };
    if !call.u8_(param, on as u8) {
        return false;
    }
    call.call();
    true
}

// =============================================================================================
// 5. A MACRO QUE O SEU MOD USA
// =============================================================================================
