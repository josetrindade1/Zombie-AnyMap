//! # engine - a ponte entre a biblioteca e a Unreal Engine
//!
//! O brickrust expoe as estruturas internas da engine. Este modulo junta o que o HUD precisa e
//! que nao existe pronto:
//!
//! 1. **Log** - grava em `<nome>.log` (ao lado da DLL) e tambem no `brickworks.txt` do jogo.
//! 2. **Reflexao** - descobrir o nome da classe de um objeto, se uma funcao existe, ler uma
//!    variavel, listar as fontes do jogo.
//! 3. **`FnCall`** - chamar *qualquer* funcao da engine **pelo nome**, com parametros pelo nome.
//!    Cada UFunction guarda a lista dos seus parametros (nome, posicao, tamanho); o `FnCall` le essa
//!    lista na hora, entao nao precisamos conhecer o layout de memoria de cabeca: se o nome ou o
//!    tamanho nao baterem, `put` devolve `false` e nada e escrito (em vez de derrubar o jogo).
//! 4. **`DrawApi`** - a versao *rapida* de `DrawRect`/`DrawText`/`GetTextSize`: acha as funcoes e as
//!    posicoes dos parametros **uma vez** e depois so preenche um buffer e chama o `ProcessEvent`
//!    original. E isso que torna viavel enviar ~1.500 retangulos por quadro.

#![allow(dead_code)]

use brickrust::ue::coreuobject::*;
use brickrust::ue::fname::{FName, GNames};
use brickrust::ue::fproperty::FProperty;
use brickrust::ue::uclass::{UClass, UFunction, UStruct};
use core::mem::size_of;
use std::cell::UnsafeCell;
use std::io::Write;
use std::sync::atomic::{AtomicPtr, Ordering};

/// Variavel global para a game thread da Unreal (um unico fio acessa; por isso `Sync` e seguro aqui).
pub struct Global<T>(UnsafeCell<T>);
unsafe impl<T> Sync for Global<T> {}
impl<T> Global<T> {
    pub const fn new(v: T) -> Global<T> {
        Global(UnsafeCell::new(v))
    }
    /// Acesso mutavel. So chame da game thread.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get(&self) -> &mut T {
        &mut *self.0.get()
    }
}

// =============================================================================================
// 1. LOG
// =============================================================================================


static LOG_FILE: Global<Option<std::fs::File>> = Global::new(None);
static T0: Global<Option<std::time::Instant>> = Global::new(None);
static DEBUG: Global<bool> = Global::new(false);

/// Abre o arquivo de log (apaga o da sessao anterior). Chamar uma vez, no `mod_init`.
pub unsafe fn init_log(name: &str, path: &std::path::Path) {
    let mut s = name.as_bytes().to_vec();
    s.push(0);
    *T0.get() = Some(std::time::Instant::now());
    *LOG_FILE.get() = std::fs::File::create(path).ok();
}

/// Liga/desliga as mensagens `debug!`.
pub fn set_debug(on: bool) {
    unsafe { *DEBUG.get() = on };
}

pub fn debug_enabled() -> bool {
    unsafe { *DEBUG.get() }
}

/// Escreve uma linha: `[  12.34] mensagem`. O numero e o tempo (s) desde que o mod carregou.
pub fn log_line(s: &str) {
    unsafe {
        let t = T0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        let line = format!("[{:8.2}] {}", t, s);
        if let Some(f) = LOG_FILE.get().as_mut() {
            let _ = writeln!(f, "{}", line);
            let _ = f.flush(); // grava na hora: se o jogo cair, o log ja esta no disco
        }
    }
}

/// `log!("texto {}", valor)` dentro da biblioteca.
macro_rules! log {
    ($($arg:tt)*) => {{ $crate::engine::log_line(&format!($($arg)*)); }};
}
pub(crate) use log;

// =============================================================================================
// 2. REFLEXAO
// =============================================================================================

/// Texto de um `FName` sem derrubar o jogo se o indice for invalido.
pub unsafe fn safe_name(n: &FName) -> String {
    let block = (n.comparison_index >> 16) as usize;
    let pool = GNames();
    if block >= 8192 || (pool.allocator.current_block as usize) < block || pool.allocator.blocks[block].is_null() {
        return String::from("?");
    }
    format!("{}", n)
}

/// Nome da classe de um objeto (ex.: `HUD`, `PlayerController`).
pub unsafe fn class_name_of(obj: *mut UObject) -> String {
    if obj.is_null() || (*obj).class_private.is_null() {
        return String::from("null");
    }
    safe_name(&(*(*obj).class_private).ustruct.ufield.uobject.name_private)
}

/// A heranca de uma classe, do filho para o pai: `BP_MeuHUD > HUD > Actor > Object`.
pub unsafe fn chain_string(cls: *mut UClass) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut cur = &(*cls).ustruct as *const UStruct;
    while !cur.is_null() && names.len() < 14 {
        names.push(safe_name(&(*cur).ufield.uobject.name_private));
        cur = (*cur).super_struct;
    }
    names.join(" > ")
}

/// A classe do objeto (ou de seus pais) tem uma funcao com este nome?
pub unsafe fn has_function(obj: *mut UObject, name: &'static str) -> bool {
    if obj.is_null() || (*obj).class_private.is_null() {
        return false;
    }
    !(*(*obj).class_private).FindFunctionByName(name, true).is_null()
}

/// (posicao na memoria, tamanho) de uma variavel do objeto, achada pela reflexao.
unsafe fn find_prop(obj: *mut UObject, name: &'static str) -> Option<(usize, i32)> {
    find_fprop(obj, name).map(|p| ((*p).offset_internal as usize, (*p).element_size))
}

/// Acha a `FProperty` (descricao de uma variavel) pelo nome, percorrendo a classe e as superclasses.
unsafe fn find_fprop(obj: *mut UObject, name: &'static str) -> Option<*const FProperty> {
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    // cache: a busca compara nomes como texto (cara) e e chamada todo quadro; a resposta so depende da classe
    let key = ((*obj).class_private as usize, name.as_ptr() as usize);
    if let Some((_, p)) = PROP_CACHE.get().iter().find(|(k, _)| *k == key) {
        return Some(*p as *const FProperty);
    }
    // brickrust 0.1.0+br1.11.5 nao expoe GetProperty_str em UStruct.
    // child_properties contem os FField/FProperty declarados em cada classe.
    // Propriedades herdadas ficam no super_struct, portanto percorremos toda a hierarquia.
    let mut current = &(*(*obj).class_private).ustruct as *const UStruct;
    let mut class_depth = 0usize;
    while !current.is_null() && class_depth < 64 {
        let mut p = (*current).child_properties as *const FProperty;
        let mut visited = 0usize;
        while !p.is_null() && visited < 4096 {
            if safe_name(&(*p).field.name_private) == name {
                if PROP_CACHE.get().len() < 64 {
                    PROP_CACHE.get().push((key, p as usize));
                }
                return Some(p);
            }
            p = (*p).field.next as *const FProperty;
            visited += 1;
        }
        current = (*current).super_struct;
        class_depth += 1;
    }
    None
}

/// Cache de `find_fprop`: ((classe, nome), FProperty).
static PROP_CACHE: Global<Vec<((usize, usize), usize)>> = Global::new(Vec::new());

/// Le uma variavel do tipo "ponteiro para objeto" (ex.: `PlayerOwner` de um HUD). Nulo se nao existir.
pub unsafe fn read_ptr(obj: *mut UObject, name: &'static str) -> *mut UObject {
    let Some((off, sz)) = find_prop(obj, name) else { return core::ptr::null_mut() };
    if sz != 8 {
        return core::ptr::null_mut();
    }
    let p = *((obj as *const u8).add(off) as *const *mut UObject);
    // descarta lixo: ponteiro baixo demais ou objeto sem classe
    if (p as usize) < 0x10000 || (*p).class_private.is_null() {
        return core::ptr::null_mut();
    }
    p
}

/// Acha uma classe (UClass) pelo nome exato, ex.: `"HUD"`. Nulo se nao achar.
pub unsafe fn find_class(name: &'static str) -> *mut UObject {
    let wanted = FName::search_str(name);
    if wanted.comparison_index == 0 {
        return core::ptr::null_mut();
    }
    let class_fn = FName::search_str("Class");
    let bp_class_fn = FName::search_str("BlueprintGeneratedClass");
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.name_private.comparison_index != wanted.comparison_index {
            continue;
        }
        // so serve se o OBJETO for uma classe (e nao, por exemplo, um objeto qualquer chamado "HUD")
        let kind = (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index;
        if kind == class_fn.comparison_index || kind == bp_class_fn.comparison_index {
            return obj as *mut UObject;
        }
    }
    core::ptr::null_mut()
}

// =============================================================================================
// 3. FnCall - chamar funcoes da engine pelo nome
// =============================================================================================

/// Buffer onde montamos os parametros. O motor le/escreve nele pelas posicoes reais de cada
/// parametro; 512 bytes zerados sobram para qualquer funcao que usamos.
#[repr(C, align(16))]
struct RawParams {
    buf: [u8; 512],
}

/// Um parametro de UFunction: nome, posicao no buffer e tamanho.
pub struct PInfo {
    pub name: String,
    pub off: usize,
    pub size: i32,
}

/// Cache: ponteiro da UFunction -> lista de parametros (lida uma vez so).
static FN_CACHE: Global<Vec<(usize, Vec<PInfo>)>> = Global::new(Vec::new());

/// Devolve o indice (no cache) da lista de parametros dessa funcao, lendo-a na primeira vez.
pub unsafe fn fn_info(f: *const UFunction) -> usize {
    let key = f as usize;
    if let Some(i) = FN_CACHE.get().iter().position(|(k, _)| *k == key) {
        return i;
    }
    let mut v: Vec<PInfo> = Vec::new();
    let mut p = (*f).ustruct.child_properties as *const FProperty;
    while !p.is_null() && v.len() < 40 {
        v.push(PInfo { name: safe_name(&(*p).field.name_private), off: (*p).offset_internal as usize, size: (*p).element_size });
        p = (*p).field.next as *const FProperty;
    }
    FN_CACHE.get().push((key, v));
    FN_CACHE.get().len() - 1
}

/// Uma chamada de funcao da engine em preparo.
///
/// ```ignore
/// let mut c = FnCall::new(hud, "DrawRect")?;            // acha a funcao pelo nome
/// c.put("ScreenX", 4, &10.0f32.to_ne_bytes());          // preenche parametros pelo nome (+ tamanho esperado)
/// c.call();                                             // executa
/// ```
pub struct FnCall {
    obj: *mut UObject,
    name: &'static str,
    ci: usize,
    buf: RawParams,
}

impl FnCall {
    /// `None` se o objeto nao tem uma funcao com esse nome.
    pub unsafe fn new(obj: *mut UObject, name: &'static str) -> Option<FnCall> {
        if obj.is_null() || (*obj).class_private.is_null() {
            return None;
        }
        let f = (*(*obj).class_private).FindFunctionByName(name, true);
        if f.is_null() {
            return None;
        }
        Some(FnCall { obj, name, ci: fn_info(f as *const UFunction), buf: RawParams { buf: [0u8; 512] } })
    }

    /// (posicao, tamanho) do parametro com esse nome.
    pub fn find(&self, n: &str) -> Option<(usize, i32)> {
        unsafe { FN_CACHE.get()[self.ci].1.iter().find(|p| p.name == n).map(|p| (p.off, p.size)) }
    }

    /// Escreve `bytes` no parametro `n`. So escreve se o parametro existe E tem o tamanho `want`
    /// esperado; senao devolve `false` e nao toca na memoria.
    pub unsafe fn put(&mut self, n: &str, want: i32, bytes: &[u8]) -> bool {
        match self.find(n) {
            Some((o, s)) if s == want && o + bytes.len() <= 512 => {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.buf.as_mut_ptr().add(o), bytes.len());
                true
            }
            _ => false,
        }
    }

    pub unsafe fn f32_(&mut self, n: &str, v: f32) -> bool {
        self.put(n, 4, &v.to_ne_bytes())
    }
    pub unsafe fn u8_(&mut self, n: &str, v: u8) -> bool {
        self.put(n, 1, &[v])
    }
    /// Ponteiro (objeto, classe...) - 8 bytes.
    pub unsafe fn ptr(&mut self, n: &str, v: usize) -> bool {
        self.put(n, 8, &v.to_ne_bytes())
    }

    /// Executa a funcao (via `ProcessEvent`).
    pub unsafe fn call(&mut self) {
        (*self.obj).CallFunction(self.name, &mut self.buf as *mut RawParams);
    }

    /// Le um `f32` que a funcao devolveu (parametros "out", ex.: `OutWidth`).
    pub unsafe fn read_f32(&self, n: &str) -> Option<f32> {
        match self.find(n) {
            Some((o, 4)) if o + 4 <= 512 => {
                let b = &self.buf.buf;
                Some(f32::from_ne_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
            }
            _ => None,
        }
    }

    /// Valor de retorno de 1 byte (bool/enum).
    pub unsafe fn ret_u8(&self) -> u8 {
        match self.find("ReturnValue") {
            Some((o, _)) if o < 512 => self.buf.buf[o],
            _ => 0,
        }
    }

    /// Valor de retorno do tipo ponteiro.
    pub unsafe fn ret_ptr(&self) -> usize {
        match self.find("ReturnValue") {
            Some((o, 8)) if o + 8 <= 512 => {
                let b = &self.buf.buf;
                usize::from_ne_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]])
            }
            _ => 0,
        }
    }

    /// Lista legivel dos parametros: `Text@0(16), TextColor@16(16), ...` (otimo para o log).
    /// Le um parametro/retorno `FVector`: 3 `float` (12 bytes, UE4) ou 3 `double` (24 bytes, UE5).
    pub unsafe fn read_vec3(&self, n: &str) -> Option<[f64; 3]> {
        let (off, size) = self.find(n)?;
        let b = self.buf.buf.get(off..off + size as usize)?;
        let f32_at = |i: usize| f32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as f64;
        let f64_at = |i: usize| f64::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
        let v = match size {
            12 => [f32_at(0), f32_at(4), f32_at(8)],
            24 => [f64_at(0), f64_at(8), f64_at(16)],
            _ => return None,
        };
        if v.iter().all(|x| x.is_finite()) {
            Some(v)
        } else {
            None
        }
    }

    pub fn describe(&self) -> String {
        unsafe { FN_CACHE.get()[self.ci].1.iter().map(|p| format!("{}@{}({})", p.name, p.off, p.size)).collect::<Vec<_>>().join(", ") }
    }
}

/// Parametros de uma UFunction (copia): nome, posicao no buffer e tamanho.
pub unsafe fn fn_params(f: *const UFunction) -> Vec<(String, usize, i32)> {
    let i = fn_info(f);
    FN_CACHE.get()[i].1.iter().map(|p| (p.name.clone(), p.off, p.size)).collect()
}

// =============================================================================================
// 4. FONTES
// =============================================================================================

/// Todas as fontes (`UFont`) carregadas no jogo: `(ponteiro, nome)`. Maximo de 300.
pub unsafe fn list_fonts() -> Vec<(usize, String)> {
    let font_cls = FName::search_str("Font");
    let mut v = Vec::new();
    if font_cls.comparison_index == 0 {
        return v;
    }
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
            continue;
        }
        if (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index == font_cls.comparison_index {
            v.push((obj as usize, safe_name(&o.name_private)));
            if v.len() >= 300 {
                break;
            }
        }
    }
    v
}

/// Escolhe a fonte: `want` (nome igual ou parte do nome, sem diferenciar maiusculas) ou, se vazio, a `Roboto` da engine.
pub fn pick_font(fonts: &[(usize, String)], want: &str) -> Option<(usize, String)> {
    let names: Vec<&str> = fonts.iter().map(|(_, n)| n.as_str()).collect();
    let idx = if want.trim().is_empty() {
        // automatico: a fonte de interface do jogo ("UIFont"); senao a "Roboto" exata da engine
        names.iter().position(|n| n.eq_ignore_ascii_case("UIFont")).or_else(|| names.iter().position(|n| n.eq_ignore_ascii_case("Roboto")))
    } else {
        crate::text::pick_name(&names, want)
    };
    idx.map(|i| fonts[i].clone())
}

// =============================================================================================
// 5. DrawApi - desenho rapido
// =============================================================================================

/// Assinatura do `ProcessEvent` da Unreal.
pub type ProcessEventFn = unsafe extern "C" fn(*mut UObject, *mut UFunction, *mut ());

#[repr(C, align(16))]
struct Buf256([u8; 256]);

#[derive(Clone, Copy, Default)]
struct RectLayout {
    color: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

#[derive(Clone, Copy, Default)]
struct TextLayout {
    text: usize,
    color: usize,
    x: usize,
    y: usize,
    scale: usize,
    font: Option<usize>,
    scale_pos: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct SizeLayout {
    text: usize,
    w: usize,
    h: usize,
    scale: usize,
    font: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct TexLayout {
    tex: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    u: usize,
    v: usize,
    uw: usize,
    vh: usize,
    tint: usize,
    blend: usize,
    scale: usize,
}

/// Tamanho da letra (em "pontos" do Slate, 96 DPI) para uma linha de `size_px` pixels.
/// Calibrado pelo estilo do jogo: linha 21 = letra de 18 px = 13,5 pt.
fn font_points(size_px: f32) -> i32 {
    (size_px * 0.857 * 0.75).round().clamp(6.0, 200.0) as i32
}

/// O jeito rapido de desenhar: funcoes e posicoes de parametros resolvidas uma unica vez.
pub struct DrawApi {
    hud: *mut UObject,
    pe: Option<ProcessEventFn>,
    f_rect: *mut UFunction,
    f_text: *mut UFunction,
    f_size: *mut UFunction,
    rect_l: RectLayout,
    text_l: TextLayout,
    size_l: SizeLayout,
    /// Fonte em uso (`UFont*`), 0 = padrao da engine.
    pub font: usize,
    /// Altura de uma linha de texto na escala 1.0 (calibra o tamanho de todo o texto).
    pub ref_h: f32,
    /// Converte cores sRGB -> linear.
    pub gamma: bool,
    /// Tira acentos do texto.
    pub ascii: bool,
    /// Primeiro erro de desenho do quadro (para o log).
    pub error: Option<String>,
    sizes: std::collections::HashMap<(String, u32), (f32, f32)>,
    f_tex: *mut UFunction,
    tex_l: TexLayout,
    /// `UTexture2D*` de cada [`crate::draw::Skin`], na ordem de `Skin::ALL`.
    textures: [usize; 5],
    /// Onde ficam `LegacyFontSize` e `LegacyFontName` na fonte atual (None = sem texto nativo).
    legacy: Option<(usize, usize)>,
    real_bold: bool,
    names: [u64; 2],
    /// Usar o texto nativo (tamanho e negrito reais)?
    pub native: bool,
    native_sizes: std::collections::HashMap<(String, i32, bool), (f32, f32)>,
    buf: Buf256,
    /// Contadores de diagnostico do quadro.
    pub calls: u32,
}

fn find_off(params: &[(String, usize, i32)], name: &str, size: i32) -> Option<usize> {
    params.iter().find(|(n, _, s)| n == name && *s == size).map(|(_, o, _)| *o)
}

impl DrawApi {
    /// Procura `DrawRect`, `DrawText` e `GetTextSize` no HUD e valida os parametros.
    /// `Err` traz o motivo (vai para o log). Tambem escreve no log os parametros reais.
    pub unsafe fn probe(hud: *mut UObject) -> Result<DrawApi, String> {
        if hud.is_null() || (*hud).class_private.is_null() {
            return Err("HUD nulo".into());
        }
        let cls = (*hud).class_private;
        let find = |n: &'static str| (*cls).FindFunctionByName(n, true) as *mut UFunction;
        let (f_rect, f_text, f_size) = (find("DrawRect"), find("DrawText"), find("GetTextSize"));
        let describe = |name: &str, f: *mut UFunction| -> String {
            if f.is_null() {
                format!("  funcao {} = NAO EXISTE", name)
            } else {
                let p = fn_params(f);
                format!("  funcao {} = sim | parametros: {}", name, p.iter().map(|(n, o, s)| format!("{}@{}({})", n, o, s)).collect::<Vec<_>>().join(", "))
            }
        };
        log!("{}", describe("DrawRect", f_rect));
        log!("{}", describe("DrawText", f_text));
        log!("{}", describe("GetTextSize", f_size));
        if f_rect.is_null() || f_text.is_null() {
            return Err("o HUD deste jogo nao tem DrawRect/DrawText".into());
        }

        let pr = fn_params(f_rect);
        let rect_l = RectLayout {
            color: find_off(&pr, "RectColor", 16).ok_or("DrawRect: RectColor(16) nao encontrado")?,
            x: find_off(&pr, "ScreenX", 4).ok_or("DrawRect: ScreenX")?,
            y: find_off(&pr, "ScreenY", 4).ok_or("DrawRect: ScreenY")?,
            w: find_off(&pr, "ScreenW", 4).ok_or("DrawRect: ScreenW")?,
            h: find_off(&pr, "ScreenH", 4).ok_or("DrawRect: ScreenH")?,
        };
        let pt = fn_params(f_text);
        let text_l = TextLayout {
            text: find_off(&pt, "Text", 16).ok_or("DrawText: Text(16) nao encontrado")?,
            color: find_off(&pt, "TextColor", 16).ok_or("DrawText: TextColor")?,
            x: find_off(&pt, "ScreenX", 4).ok_or("DrawText: ScreenX")?,
            y: find_off(&pt, "ScreenY", 4).ok_or("DrawText: ScreenY")?,
            scale: find_off(&pt, "Scale", 4).ok_or("DrawText: Scale")?,
            font: find_off(&pt, "Font", 8).filter(|o| *o <= 112),
            scale_pos: find_off(&pt, "bScalePosition", 1),
        };
        let size_l = if f_size.is_null() {
            SizeLayout::default()
        } else {
            let ps = fn_params(f_size);
            SizeLayout {
                text: find_off(&ps, "Text", 16).unwrap_or(usize::MAX),
                w: find_off(&ps, "OutWidth", 4).unwrap_or(usize::MAX),
                h: find_off(&ps, "OutHeight", 4).unwrap_or(usize::MAX),
                scale: find_off(&ps, "Scale", 4).unwrap_or(usize::MAX),
                font: find_off(&ps, "Font", 8).filter(|o| *o <= 112),
            }
        };
        // todo offset vindo do jogo e validado antes de virar indice do buffer (nada de panic)
        let size_l = if [size_l.text, size_l.w, size_l.h, size_l.scale].iter().any(|o| *o != usize::MAX && *o > 112) { SizeLayout::default() } else { size_l };
        let max_off = [rect_l.h, text_l.text, text_l.scale, text_l.color].into_iter().max().unwrap_or(0);
        if max_off + 16 > 128 {
            return Err(format!("parametros de desenho em posicoes inesperadas (max {})", max_off));
        }
        Ok(DrawApi {
            hud,
            pe: None,
            f_rect,
            f_text,
            f_size: if size_l.w == usize::MAX || size_l.text == usize::MAX || size_l.h == usize::MAX || size_l.scale == usize::MAX { core::ptr::null_mut() } else { f_size },
            rect_l,
            text_l,
            size_l,
            font: 0,
            ref_h: 0.0,
            gamma: true,
            ascii: false,
            error: None,
            sizes: std::collections::HashMap::new(),
            f_tex: core::ptr::null_mut(),
            tex_l: TexLayout::default(),
            textures: [0; 5],
            legacy: None,
            real_bold: false,
            names: [0; 2],
            native: true,
            native_sizes: std::collections::HashMap::new(),
            buf: Buf256([0; 256]),
            calls: 0,
        })
    }

    /// Procura `DrawTexture` e as texturas de interface do jogo. `true` se tudo foi achado.
    pub unsafe fn probe_textures(&mut self) -> bool {
        if self.hud.is_null() {
            return false;
        }
        let cls = (*self.hud).class_private;
        let f = (*cls).FindFunctionByName("DrawTexture", true) as *mut UFunction;
        if f.is_null() {
            log!("texturas: o HUD nao tem DrawTexture");
            return false;
        }
        let p = fn_params(f);
        let g = |n: &str, s: i32| find_off(&p, n, s).filter(|o| *o <= 112);
        let l = (|| {
            Some(TexLayout {
                tex: g("Texture", 8)?,
                x: g("ScreenX", 4)?,
                y: g("ScreenY", 4)?,
                w: g("ScreenW", 4)?,
                h: g("ScreenH", 4)?,
                u: g("TextureU", 4)?,
                v: g("TextureV", 4)?,
                uw: g("TextureUWidth", 4)?,
                vh: g("TextureVHeight", 4)?,
                tint: g("TintColor", 16)?,
                blend: g("BlendMode", 1)?,
                scale: g("Scale", 4)?,
            })
        })();
        let Some(l) = l else {
            log!("texturas: DrawTexture tem parametros diferentes do esperado");
            return false;
        };
        let mut all = true;
        for (i, skin) in crate::draw::Skin::ALL.iter().enumerate() {
            self.textures[i] = find_named("Texture2D", skin.texture_name()) as usize;
            if self.textures[i] == 0 {
                log!("texturas: {} nao encontrada", skin.texture_name());
                all = false;
            }
        }
        self.tex_l = l;
        self.f_tex = if all { f } else { core::ptr::null_mut() };
        all
    }

    unsafe fn texture(&mut self, skin: crate::draw::Skin, pos: [f32; 4], uv: [f32; 4], color: crate::color::Color) {
        if self.f_tex.is_null() {
            return;
        }
        let tex = self.textures[crate::draw::Skin::ALL.iter().position(|s| *s == skin).unwrap_or(0)];
        for b in self.buf.0[..128].iter_mut() {
            *b = 0;
        }
        let l = self.tex_l;
        self.buf.0[l.tex..l.tex + 8].copy_from_slice(&tex.to_ne_bytes());
        for (o, v) in [l.x, l.y, l.w, l.h].into_iter().zip(pos) {
            self.put_f32(o, v);
        }
        for (o, v) in [l.u, l.v, l.uw, l.vh].into_iter().zip(uv) {
            self.put_f32(o, v);
        }
        self.put_color(l.tint, color.to_linear(self.gamma));
        self.buf.0[l.blend] = 2; // BLEND_Translucent
        self.put_f32(l.scale, 1.0);
        let f = self.f_tex;
        self.call(f);
    }

    /// Descobre se a fonte atual aceita tamanho/negrito nativos (`LegacyFontSize/Name`). Testa de
    /// verdade: mede em 10 pt e em 30 pt; so usa se o tamanho realmente mudar.
    unsafe fn probe_native_font(&mut self) {
        self.legacy = None;
        self.native_sizes.clear();
        if self.font == 0 || self.f_size.is_null() {
            return;
        }
        let font = self.font as *mut UObject;
        let (Some((so, 4)), Some((no, 8))) = (find_prop(font, "LegacyFontSize"), find_prop(font, "LegacyFontName")) else {
            log!("texto nativo: a fonte nao tem LegacyFontSize/LegacyFontName");
            return;
        };
        let name = |s: &'static str| {
            let n = FName::search_str(s);
            (n.comparison_index != 0).then(|| {
                let mut b = [0u8; 8];
                let sz = core::mem::size_of::<FName>().min(8);
                core::ptr::copy_nonoverlapping(&n as *const FName as *const u8, b.as_mut_ptr(), sz);
                u64::from_ne_bytes(b)
            })
        };
        let Some(regular) = name("Regular") else {
            return;
        };
        self.names = [regular, name("Bold").unwrap_or(regular)];
        self.legacy = Some((so, no));
        let small = self.measure_native("Ag", 10, false);
        let big = self.measure_native("Ag", 30, false);
        self.native_sizes.clear();
        match (small, big) {
            (Some(a), Some(b)) if b.1 > a.1 * 1.8 => {
                let r = self.measure_native("Carregar preset", 18, false).map(|v| v.0).unwrap_or(0.0);
                let bd = self.measure_native("Carregar preset", 18, true).map(|v| v.0).unwrap_or(0.0);
                log!("texto nativo OK (10pt={:.0}px, 30pt={:.0}px) | negrito real: {}", a.1, b.1, if (bd - r).abs() > 0.5 { "sim" } else { "nao (usando o simulado)" });
                self.real_bold = (bd - r).abs() > 0.5;
            }
            _ => {
                log!("texto nativo indisponivel (o tamanho nao muda); usando escala");
                self.legacy = None;
            }
        }
    }

    /// Ajusta a fonte, executa `f` e **restaura** os valores originais.
    unsafe fn with_font_style(&mut self, pt: i32, bold: bool, f: impl FnOnce(&mut Self)) {
        let Some((so, no)) = self.legacy else {
            return;
        };
        let base = self.font as *mut u8;
        let (ps, pn) = (base.add(so) as *mut i32, base.add(no) as *mut u64);
        let old = (ps.read_unaligned(), pn.read_unaligned());
        ps.write_unaligned(pt);
        pn.write_unaligned(self.names[bold as usize]);
        f(self);
        ps.write_unaligned(old.0);
        pn.write_unaligned(old.1);
    }

    pub fn uses_native(&self) -> bool {
        self.native && self.legacy.is_some()
    }

    unsafe fn measure_native(&mut self, s: &str, pt: i32, bold: bool) -> Option<(f32, f32)> {
        let key = (s.to_string(), pt, bold);
        if let Some(v) = self.native_sizes.get(&key) {
            return Some(*v);
        }
        let mut out = None;
        self.with_font_style(pt, bold, |api| out = api.measure_uncached(s, 1.0));
        if let Some(v) = out {
            if self.native_sizes.len() > 900 {
                self.native_sizes.clear();
            }
            self.native_sizes.insert(key, v);
        }
        out
    }

    /// Pode medir texto (a engine tem `GetTextSize` com os parametros certos)?
    pub fn can_measure(&self) -> bool {
        !self.f_size.is_null()
    }

    pub fn has_font_param(&self) -> bool {
        self.text_l.font.is_some() && self.size_l.font.is_some()
    }

    /// Chamado no inicio de cada quadro: qual HUD e qual `ProcessEvent` usar.
    pub fn begin(&mut self, hud: *mut UObject, pe: ProcessEventFn) {
        self.hud = hud;
        self.pe = Some(pe);
        self.error = None;
        self.calls = 0;
    }

    /// Troca a fonte (0 = padrao) e recalibra o tamanho. Se a nova fonte nao medir, volta ao padrao.
    pub unsafe fn set_font(&mut self, font: usize) -> bool {
        let ok = self.set_font_scaled(font);
        self.probe_native_font();
        ok
    }

    unsafe fn set_font_scaled(&mut self, font: usize) -> bool {
        self.font = if self.has_font_param() { font } else { 0 };
        self.sizes.clear();
        self.ref_h = 0.0;
        if self.calibrate() {
            return true;
        }
        if self.font != 0 {
            log!("AVISO: a fonte escolhida nao mediu texto; voltando a fonte padrao");
            self.font = 0;
            self.sizes.clear();
            return self.calibrate();
        }
        false
    }

    /// Mede "Ag" na escala 1.0. So funciona **dentro** do `ReceiveDrawHUD`.
    pub unsafe fn calibrate(&mut self) -> bool {
        if let Some((_, h)) = self.measure_scaled("Ag", 1.0) {
            self.ref_h = h;
            true
        } else {
            false
        }
    }

    unsafe fn call(&mut self, f: *mut UFunction) {
        if let Some(pe) = self.pe {
            self.calls += 1;
            pe(self.hud, f, self.buf.0.as_mut_ptr() as *mut ());
        }
    }

    fn put_f32(&mut self, off: usize, v: f32) {
        self.buf.0[off..off + 4].copy_from_slice(&v.to_ne_bytes());
    }

    fn put_color(&mut self, off: usize, c: [f32; 4]) {
        for (i, v) in c.iter().enumerate() {
            self.buf.0[off + i * 4..off + i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
    }

    fn put_fstring(&mut self, off: usize, utf16: &[u16]) {
        self.buf.0[off..off + 8].copy_from_slice(&(utf16.as_ptr() as usize).to_ne_bytes());
        self.buf.0[off + 8..off + 12].copy_from_slice(&(utf16.len() as i32).to_ne_bytes());
        self.buf.0[off + 12..off + 16].copy_from_slice(&(utf16.len() as i32).to_ne_bytes());
    }

    /// Retangulo cheio em pixels reais.
    pub unsafe fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: crate::color::Color) {
        for b in self.buf.0[..128].iter_mut() {
            *b = 0;
        }
        let l = self.rect_l;
        self.put_color(l.color, color.to_linear(self.gamma));
        self.put_f32(l.x, x);
        self.put_f32(l.y, y);
        self.put_f32(l.w, w);
        self.put_f32(l.h, h);
        let f = self.f_rect;
        self.call(f);
    }

    /// Texto com o canto superior esquerdo em `(x, y)`, na escala da engine.
    pub unsafe fn text_scaled(&mut self, x: f32, y: f32, s: &str, color: crate::color::Color, scale: f32) {
        for b in self.buf.0[..128].iter_mut() {
            *b = 0;
        }
        let utf16: Vec<u16> = s.encode_utf16().chain(Some(0)).collect(); // precisa viver ate o fim da chamada
        let l = self.text_l;
        self.put_fstring(l.text, &utf16);
        self.put_color(l.color, color.to_linear(self.gamma));
        self.put_f32(l.x, x);
        self.put_f32(l.y, y);
        self.put_f32(l.scale, scale);
        if let Some(o) = l.font {
            let f = self.font;
            self.buf.0[o..o + 8].copy_from_slice(&f.to_ne_bytes());
        }
        // bScalePosition = false (ja passamos pixels reais)
        let f = self.f_text;
        self.call(f);
    }

    /// Mede o texto na escala da engine. `None` se a medicao nao funcionar.
    pub unsafe fn measure_scaled(&mut self, s: &str, scale: f32) -> Option<(f32, f32)> {
        if self.f_size.is_null() {
            return None;
        }
        let key = (s.to_string(), scale.to_bits());
        if let Some(v) = self.sizes.get(&key) {
            return Some(*v);
        }
        let v = self.measure_uncached(s, scale)?;
        if self.sizes.len() > 900 {
            self.sizes.clear();
        }
        self.sizes.insert(key, v);
        Some(v)
    }

    unsafe fn measure_uncached(&mut self, s: &str, scale: f32) -> Option<(f32, f32)> {
        if self.f_size.is_null() {
            return None;
        }
        for b in self.buf.0[..128].iter_mut() {
            *b = 0;
        }
        let utf16: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
        let l = self.size_l;
        self.put_fstring(l.text, &utf16);
        self.put_f32(l.scale, scale);
        if let Some(o) = l.font {
            let f = self.font;
            self.buf.0[o..o + 8].copy_from_slice(&f.to_ne_bytes());
        }
        let f = self.f_size;
        self.call(f);
        let rd = |o: usize| f32::from_ne_bytes([self.buf.0[o], self.buf.0[o + 1], self.buf.0[o + 2], self.buf.0[o + 3]]);
        let (w, h) = (rd(l.w), rd(l.h));
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w < 20000.0 && h < 2000.0) {
            return None; // 0 = o Canvas nao estava valido; nao guarda no cache
        }
        Some((w, h))
    }

    /// Escala da engine que da uma linha de `size_px` pixels de altura.
    pub fn scale_for(&self, size_px: f32) -> f32 {
        let ref_h = if self.ref_h > 0.0 { self.ref_h } else { 22.0 };
        (size_px / ref_h).clamp(0.05, 12.0)
    }

    fn prepare<'s>(&self, s: &'s str) -> std::borrow::Cow<'s, str> {
        if self.ascii {
            std::borrow::Cow::Owned(crate::text::strip_accents(s))
        } else {
            std::borrow::Cow::Borrowed(s)
        }
    }

    /// Envia a lista de desenho inteira para o jogo.
    pub unsafe fn flush(&mut self, list: &crate::draw::DrawList, faux_bold: bool) {
        use crate::draw::Cmd;
        for c in &list.cmds {
            match c {
                Cmd::Rect { x, y, w, h, color } => self.rect(*x, *y, *w, *h, *color),
                Cmd::Tex { skin, x, y, w, h, u, v, uw, vh, color } => self.texture(*skin, [*x, *y, *w, *h], [*u, *v, *uw, *vh], *color),
                Cmd::Text { x, y, text, color, size, bold } => {
                    let scale = self.scale_for(*size);
                    let t = self.prepare(text).into_owned();
                    if self.uses_native() {
                        let (x, y, color, real) = (*x, *y, *color, self.real_bold);
                        let extra = (*bold && !real && faux_bold).then(|| (*size * 0.035).max(0.7));
                        self.with_font_style(font_points(*size), *bold, |api| {
                            api.text_scaled(x, y, &t, color, 1.0);
                            if let Some(d) = extra {
                                api.text_scaled(x + d, y, &t, color, 1.0);
                            }
                        });
                        continue;
                    }
                    self.text_scaled(*x, *y, &t, *color, scale);
                    if *bold && faux_bold {
                        // negrito simulado: o mesmo texto de novo, deslocado uma fracao de pixel
                        self.text_scaled(*x + (*size * 0.035).max(0.7), *y, &t, *color, scale);
                    }
                }
            }
        }
    }
}

/// Medidor de texto que usa a engine (`GetTextSize`).
pub struct EngineMeasure<'a> {
    pub api: &'a mut DrawApi,
}

impl crate::draw::TextMeasure for EngineMeasure<'_> {
    fn measure(&mut self, text: &str, size_px: f32, bold: bool) -> (f32, f32) {
        unsafe {
            let scale = self.api.scale_for(size_px);
            let t = self.api.prepare(text).into_owned();
            if self.api.uses_native() {
                if let Some(v) = self.api.measure_native(&t, font_points(size_px), bold) {
                    return v;
                }
            }
            match self.api.measure_scaled(&t, scale) {
                Some((w, h)) => (if bold { w * 1.03 } else { w }, h),
                None => (t.chars().count() as f32 * size_px * 0.5, size_px),
            }
        }
    }
}


// =============================================================================================
// 6. VARIAVEIS BOOL (bitfield), ex.: PlayerController.bShowMouseCursor
// =============================================================================================

/// Uma variavel `bool` da engine. Na Unreal elas costumam ser **bits** dentro de um byte, entao
/// nao basta ler/escrever 1 byte: e preciso a mascara que a propria `FBoolProperty` informa.
pub struct BoolProp {
    ptr: *mut u8,
    byte_mask: u8,
    field_mask: u8,
}

impl BoolProp {
    pub unsafe fn get(&self) -> bool {
        (*self.ptr & self.field_mask) != 0
    }

    pub unsafe fn set(&self, v: bool) {
        *self.ptr = (*self.ptr & !self.field_mask) | if v { self.byte_mask } else { 0 };
    }
}

/// Acha uma variavel `bool` de `obj` pelo nome. **Valida** o layout antes de devolver (se algo nao
/// bater, devolve `Err` e nada e escrito na memoria do jogo).
///
/// O `FBoolProperty` guarda, logo depois do `FProperty`: `FieldSize, ByteOffset, ByteMask, FieldMask`.
pub unsafe fn bool_prop(obj: *mut UObject, name: &'static str) -> Result<BoolProp, String> {
    let Some(p) = find_fprop(obj, name) else {
        return Err(format!("variavel '{}' nao existe em '{}'", name, class_name_of(obj)));
    };
    let fsz = size_of::<FProperty>();
    if !(0x60..=0x98).contains(&fsz) {
        return Err(format!("tamanho inesperado de FProperty ({:#x})", fsz));
    }
    if (*p).element_size != 1 || (*p).array_dim != 1 {
        return Err(format!("'{}' nao parece um bool (tamanho {}, dim {})", name, (*p).element_size, (*p).array_dim));
    }
    let b = (p as *const u8).add(fsz);
    let (field_size, byte_offset, byte_mask, field_mask) = (*b, *b.add(1), *b.add(2), *b.add(3));
    if field_size != 1 || byte_offset >= 8 || byte_mask == 0 || field_mask == 0 || !byte_mask.is_power_of_two() || !field_mask.is_power_of_two() {
        return Err(format!("layout de bool invalido para '{}' (FieldSize={}, ByteOffset={}, ByteMask={:#x}, FieldMask={:#x})", name, field_size, byte_offset, byte_mask, field_mask));
    }
    let off = (*p).offset_internal as usize + byte_offset as usize;
    let class_size = (*(*obj).class_private).ustruct.properties_size.max(0) as usize;
    if off >= class_size {
        return Err(format!("posicao de '{}' ({:#x}) fora do objeto ({:#x} bytes)", name, off, class_size));
    }
    Ok(BoolProp { ptr: (obj as *mut u8).add(off), byte_mask, field_mask })
}


/// Chama `obj.nome()` e devolve o ponteiro de retorno (0 se a funcao nao existir ou der nulo).
pub unsafe fn call_ptr(obj: *mut UObject, name: &'static str) -> usize {
    if obj.is_null() {
        return 0;
    }
    match FnCall::new(obj, name) {
        Some(mut c) => {
            c.call();
            c.ret_ptr()
        }
        None => 0,
    }
}

/// Chama `obj.nome()` e devolve o `FVector` de retorno (`ReturnValue`).
pub unsafe fn call_vec3(obj: *mut UObject, name: &'static str) -> Option<[f64; 3]> {
    if obj.is_null() {
        return None;
    }
    let mut c = FnCall::new(obj, name)?;
    c.call();
    c.read_vec3("ReturnValue")
}

/// Acha a primeira instancia (nao o CDO) cuja heranca contem a classe `class_name`.
/// Varre `GObjects` inteiro: use so de vez em quando e apenas para objetos que duram o jogo todo.
pub unsafe fn find_instance(class_name: &'static str) -> *mut UObject {
    let want = FName::search_str(class_name).comparison_index;
    if want == 0 {
        return core::ptr::null_mut();
    }
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.class_private.is_null() || o.object_flags.contains(EObjectFlags::RF_ClassDefaultObject) {
            continue;
        }
        let mut c = &(*o.class_private).ustruct as *const UStruct;
        let mut depth = 0;
        while !c.is_null() && depth < 32 {
            if (*c).ufield.uobject.name_private.comparison_index == want {
                return obj as *mut UObject;
            }
            c = (*c).super_struct;
            depth += 1;
        }
    }
    core::ptr::null_mut()
}

/// Acha um objeto pelo nome e pelo nome da classe (ex.: `("Texture2D", "T_Button")`).
pub unsafe fn find_named(class_name: &'static str, object_name: &'static str) -> *mut UObject {
    let (c, n) = (FName::search_str(class_name).comparison_index, FName::search_str(object_name).comparison_index);
    if c == 0 || n == 0 {
        return core::ptr::null_mut();
    }
    for obj in GObjects().iter() {
        if obj.is_null() {
            continue;
        }
        let o = &*obj;
        if o.name_private.comparison_index == n && !o.class_private.is_null() && (*o.class_private).ustruct.ufield.uobject.name_private.comparison_index == c {
            return obj as *mut UObject;
        }
    }
    core::ptr::null_mut()
}
