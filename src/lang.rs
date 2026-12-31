//! The HUD follows the game's language (Portuguese or English), unless the player forces one.
use super::*;
pub(crate) use brickhud::lang::tr;

static mut LIBRARY: Option<Handle> = None;
static mut LOGGED: String = String::new();

/// Culture code of the game ("en", "pt-BR"...).
unsafe fn game_language() -> Option<String> {
    if !h_valid(&LIBRARY) {
        LIBRARY = find_object_by_name("Default__KismetInternationalizationLibrary");
    }
    let lib = LIBRARY?;
    let mut f = FnCall::new(lib.ptr as *mut UObject, "GetCurrentLanguage")?;
    f.call();
    let (off, 16) = f.find("ReturnValue")? else { return None };
    let at = f.buf.buf.as_ptr().add(off);
    let data = *(at as *const *const u16);
    let num = *(at.add(8) as *const i32);
    if data.is_null() || !(2..=64).contains(&num) {
        return None;
    }
    String::from_utf16(core::slice::from_raw_parts(data, (num - 1) as usize)).ok()
}

pub(crate) unsafe fn refresh() {
    let code = match cfg().hud_language.as_str() {
        "pt" => "pt".to_string(),
        "en" => "en".to_string(),
        _ => game_language().unwrap_or_else(|| "en".to_string()),
    };
    brickhud::lang::set_portuguese(brickhud::lang::culture_is_portuguese(&code));
    if LOGGED != code {
        ilog!("idioma do HUD: '{}' (hud_language={})", code, cfg().hud_language);
        LOGGED = code;
    }
}
