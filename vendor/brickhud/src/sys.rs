//! # sys - as chamadas do Windows (so com a feature `engine`)
//!
//! Declaradas a mao, sem crates extras. O que este modulo faz:
//!
//! 1. **Teclado** (`GetAsyncKeyState`): "espia" se uma tecla esta apertada.
//! 2. **Foco**: so reagimos a teclas quando a janela do jogo esta em primeiro plano.
//! 3. **Mouse**: posicao do cursor *quando ele esta visivel* (o jogo esconde o cursor durante a
//!    partida; nesse caso o mouse simplesmente nao e usado).
//! 4. **Hook de mensagens** (`msghook`): um gancho `WH_GETMESSAGE` *so da thread do jogo* que
//!    (a) conta a rodinha do mouse, (b) captura letras digitadas (`WM_CHAR`) para o campo de nome
//!    do preset e (c) **esconde do jogo** as teclas de navegacao enquanto o painel esta aberto
//!    (para as setas nao guiarem o veiculo). Ele so troca `message` por `WM_NULL`; nao toca em mais nada.
//! 5. Pasta da DLL e hora local.
#![allow(non_snake_case)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, AtomicUsize, Ordering};

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetCursorInfo(pci: *mut CursorInfo) -> i32;
    fn ScreenToClient(hwnd: isize, p: *mut Point) -> i32;
    fn GetClientRect(hwnd: isize, r: *mut RectI) -> i32;
    fn SetWindowsHookExW(id: i32, proc_: unsafe extern "system" fn(i32, usize, isize) -> isize, hmod: isize, thread: u32) -> isize;
    fn CallNextHookEx(hook: isize, code: i32, wparam: usize, lparam: isize) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, address: *const u16, out_module: *mut isize) -> i32;
    fn GetModuleFileNameW(module: isize, buffer: *mut u16, size: u32) -> u32;
    fn GetLocalTime(st: *mut SystemTime);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RectI {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct CursorInfo {
    size: u32,
    flags: u32,
    cursor: isize,
    pos: Point,
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    dow: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    ms: u16,
}

/// Codigos de tecla virtual do Windows usados pela biblioteca.
pub mod vk {
    pub const LBUTTON: i32 = 0x01;
    pub const BACK: i32 = 0x08;
    pub const TAB: i32 = 0x09;
    pub const ENTER: i32 = 0x0D;
    pub const SHIFT: i32 = 0x10;
    pub const CONTROL: i32 = 0x11;
    pub const ESCAPE: i32 = 0x1B;
    pub const PAGE_UP: i32 = 0x21;
    pub const PAGE_DOWN: i32 = 0x22;
    pub const END: i32 = 0x23;
    pub const HOME: i32 = 0x24;
    pub const LEFT: i32 = 0x25;
    pub const UP: i32 = 0x26;
    pub const RIGHT: i32 = 0x27;
    pub const DOWN: i32 = 0x28;
    pub const INSERT: i32 = 0x2D;
    pub const DELETE: i32 = 0x2E;
    pub const NUMPAD2: i32 = 0x62;
    pub const NUMPAD4: i32 = 0x64;
    pub const NUMPAD6: i32 = 0x66;
    pub const NUMPAD8: i32 = 0x68;
}

/// A tecla esta apertada neste instante?
pub fn key_is_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

/// A janela em foco pertence a este processo (ou seja, ao Brick Rigs)?
pub fn game_has_focus() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}

/// Pasta onde esta a DLL deste mod. `anchor` = endereco de qualquer funcao do mod.
pub fn module_dir(anchor: usize) -> Option<PathBuf> {
    unsafe {
        let mut module: isize = 0;
        // 0x4 = FROM_ADDRESS, 0x2 = UNCHANGED_REFCOUNT
        if GetModuleHandleExW(0x6, anchor as *const u16, &mut module) == 0 {
            return None;
        }
        let mut buf = [0u16; 520];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        path.parent().map(|p| p.to_path_buf())
    }
}

/// Hora local do computador `(hora, minuto, segundo)`.
pub fn local_time() -> Option<(u32, u32, u32)> {
    unsafe {
        let mut st = SystemTime::default();
        GetLocalTime(&mut st);
        if st.year == 0 {
            None
        } else {
            Some((st.hour as u32, st.minute as u32, st.second as u32))
        }
    }
}

/// Estado do mouse sobre a janela do jogo.
#[derive(Clone, Copy, Debug)]
pub struct MouseSample {
    /// Posicao em pixels do **canvas** (ja corrigida se a janela tiver outra escala).
    pub x: f32,
    pub y: f32,
    pub down: bool,
    /// O cursor do sistema esta mesmo visivel na tela (ha um cursor e ele nao foi escondido)?
    pub hardware_visible: bool,
}

/// Le a posicao do mouse sobre a janela do jogo (se o jogo estiver em foco). `canvas` = tamanho do
/// canvas do jogo em pixels (para converter da area cliente da janela). Devolve a posicao **mesmo
/// com o cursor escondido**; `hardware_visible` diz se o jogador consegue ver o cursor do sistema.
pub fn mouse(canvas: (i32, i32)) -> Option<MouseSample> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() {
            return None;
        }
        let mut ci = CursorInfo { size: core::mem::size_of::<CursorInfo>() as u32, flags: 0, cursor: 0, pos: Point::default() };
        if GetCursorInfo(&mut ci) == 0 {
            return None;
        }
        let hardware_visible = (ci.flags & 1) != 0 && ci.cursor != 0;
        let mut p = ci.pos;
        if ScreenToClient(hwnd, &mut p) == 0 {
            return None;
        }
        let mut r = RectI::default();
        if GetClientRect(hwnd, &mut r) == 0 {
            return None;
        }
        let (cw, ch) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        if p.x < 0 || p.y < 0 || p.x >= cw || p.y >= ch {
            return None;
        }
        Some(MouseSample { x: p.x as f32 * canvas.0 as f32 / cw as f32, y: p.y as f32 * canvas.1 as f32 / ch as f32, down: key_is_down(vk::LBUTTON), hardware_visible })
    }
}

/// O gancho de mensagens da thread do jogo (rodinha, letras digitadas, esconder teclas).
pub mod msghook {
    use super::*;

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    const WM_KEYDOWN: u32 = 0x0100;
    const WM_CHAR: u32 = 0x0102;
    const WM_SYSKEYDOWN: u32 = 0x0104;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const WH_GETMESSAGE: i32 = 3;
    const PM_REMOVE: usize = 1;

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static SEEN: AtomicU32 = AtomicU32::new(0);
    /// 0 = nada, 1 = so navegacao, 2 = tudo (digitando)
    static SWALLOW: AtomicU8 = AtomicU8::new(0);
    static SWALLOW_WHEEL: AtomicBool = AtomicBool::new(false);
    static SWALLOW_MOUSE: AtomicBool = AtomicBool::new(false);
    static HOTKEY: AtomicU32 = AtomicU32::new(0x75);
    static WHEEL: AtomicI32 = AtomicI32::new(0);
    const RING: usize = 64;
    static CHARS: [AtomicU32; RING] = [const { AtomicU32::new(0) }; RING];
    static HEAD: AtomicUsize = AtomicUsize::new(0);
    static TAIL: AtomicUsize = AtomicUsize::new(0);

    /// Teclas de navegacao escondidas do jogo no modo 1.
    fn is_nav(vk: u32) -> bool {
        matches!(vk, 0x08 | 0x09 | 0x0D | 0x1B | 0x21..=0x28 | 0x2D | 0x2E | 0x62 | 0x64 | 0x66 | 0x68)
    }

    unsafe extern "system" fn get_msg_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code >= 0 && wparam == PM_REMOVE && lparam != 0 {
            let m = &mut *(lparam as *mut Msg);
            SEEN.fetch_add(1, Ordering::Relaxed);
            match m.message {
                WM_MOUSEWHEEL => {
                    let delta = ((m.wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
                    WHEEL.fetch_add(delta, Ordering::Relaxed);
                    if SWALLOW_WHEEL.load(Ordering::Relaxed) {
                        m.message = 0; // WM_NULL
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let vk = m.wparam as u32;
                    let mode = SWALLOW.load(Ordering::Relaxed);
                    // nunca esconder atalhos com Alt (Alt+F4, Alt+Tab...) enquanto se digita
                    let system = m.message == WM_SYSKEYDOWN;
                    if vk != HOTKEY.load(Ordering::Relaxed) && ((mode == 1 && is_nav(vk)) || (mode == 2 && !system)) {
                        m.message = 0;
                    }
                }
                // botoes do mouse (apertar, soltar duplo): com o painel aberto o clique e so do painel.
                // O "soltar" (UP) passa sempre, para o jogo nunca achar que um botao ficou preso.
                0x0201 | 0x0203 | 0x0204 | 0x0206 | 0x0207 | 0x0209 | 0x020B | 0x020D => {
                    if SWALLOW_MOUSE.load(Ordering::Relaxed) {
                        m.message = 0;
                    }
                }
                WM_CHAR => {
                    if SWALLOW.load(Ordering::Relaxed) == 2 {
                        let h = HEAD.load(Ordering::Relaxed);
                        let t = TAIL.load(Ordering::Relaxed);
                        if h.wrapping_sub(t) < RING {
                            CHARS[h % RING].store(m.wparam as u32, Ordering::Relaxed);
                            HEAD.store(h.wrapping_add(1), Ordering::Release);
                        }
                        m.message = 0;
                    }
                }
                _ => {}
            }
        }
        CallNextHookEx(0, code, wparam, lparam)
    }

    /// Instala o gancho na **thread atual** (precisa ser a thread do jogo). Devolve `true` se instalou.
    pub fn install() -> bool {
        if INSTALLED.load(Ordering::Relaxed) {
            return true;
        }
        let h = unsafe { SetWindowsHookExW(WH_GETMESSAGE, get_msg_proc, 0, GetCurrentThreadId()) };
        if h != 0 {
            INSTALLED.store(true, Ordering::Relaxed);
        }
        h != 0
    }

    /// O gancho esta instalado E ja viu mensagens passarem (prova de que e a thread certa)?
    pub fn working() -> bool {
        INSTALLED.load(Ordering::Relaxed) && SEEN.load(Ordering::Relaxed) > 0
    }

    pub fn installed() -> bool {
        INSTALLED.load(Ordering::Relaxed)
    }

    pub fn seen() -> u32 {
        SEEN.load(Ordering::Relaxed)
    }

    /// `mode`: 0 nada, 1 navegacao, 2 tudo. `wheel`/`mouse`: esconde rodinha / cliques do jogo.
    pub fn set_swallow(mode: u8, wheel: bool, mouse: bool, hotkey: u32) {
        SWALLOW.store(mode, Ordering::Relaxed);
        SWALLOW_WHEEL.store(wheel, Ordering::Relaxed);
        SWALLOW_MOUSE.store(mouse, Ordering::Relaxed);
        HOTKEY.store(hotkey, Ordering::Relaxed);
    }

    /// Soma da rodinha desde a ultima chamada, em "cliques" (positivo = para cima).
    pub fn take_wheel() -> f32 {
        WHEEL.swap(0, Ordering::Relaxed) as f32 / 120.0
    }

    /// Letras digitadas desde a ultima chamada (so enquanto o modo de captura = 2).
    pub fn take_chars(out: &mut Vec<char>) {
        let h = HEAD.load(Ordering::Acquire);
        let mut t = TAIL.load(Ordering::Relaxed);
        while t != h {
            if let Some(c) = char::from_u32(CHARS[t % RING].load(Ordering::Relaxed)) {
                if !c.is_control() {
                    out.push(c);
                }
            }
            t = t.wrapping_add(1);
        }
        TAIL.store(t, Ordering::Relaxed);
    }
}
