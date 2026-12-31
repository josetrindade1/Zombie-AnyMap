//! Multiplayer HUD: players who have the mod say hello to the host, and the host sends them the HUD data.
//! Both directions use engine messages of the PlayerController (`ServerExecRPC` up, `ClientMessage` down),
//! read and swallowed by a `ProcessEvent` hook. Players without the mod are never sent anything.
use super::*;
use crate::{panel, sync, wire};
use std::time::Instant;

struct Sub {
    pc: usize,
    idx: i32,
    hello: Instant,
    sent: Instant,
    /// set once the guest says it can draw zombie visuals
    visuals: Option<sync::Told>,
}

static mut SUBS: Vec<Sub> = Vec::new();
/// what the host last told this (non-host) player
static mut REMOTE: Option<(wire::HudState, Instant)> = None;
static mut HELLO_AT: Option<Instant> = None;
static mut NAMES: (u32, u32) = (0, 0); // ClientMessage, ServerExecRPC
static mut VISUAL_NAME: u32 = 0; // ClientReceiveLocalizedMessage
static mut LOGGED: bool = false;

pub(crate) unsafe fn reset() {
    SUBS.clear();
    REMOTE = None;
    HELLO_AT = None;
    sync::reset();
}

/// The host's data, if it is recent.
pub(crate) unsafe fn remote() -> Option<wire::HudState> {
    REMOTE.as_ref().filter(|(_, t)| t.elapsed().as_secs_f32() < 4.0).map(|(s, _)| s.clone())
}

unsafe fn send_string(pc: *mut UObject, func: &'static str, param: &str, text: &str) {
    let Some(mut f) = FnCall::new(pc, func) else { return };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let n = wide.len() as i32;
    let mut b = [0u8; 16];
    b[0..8].copy_from_slice(&(wide.as_ptr() as usize).to_ne_bytes());
    b[8..12].copy_from_slice(&n.to_ne_bytes());
    b[12..16].copy_from_slice(&n.to_ne_bytes());
    if f.put(param, 16, &b) {
        f.call(); // `wide` must live until here
    }
}

/// Reads an FString that is the first parameter of a function.
unsafe fn read_string(params: *mut ()) -> Option<String> {
    if params.is_null() {
        return None;
    }
    let data = *(params as *const *const u16);
    let num = *((params as *const u8).add(8) as *const i32);
    if data.is_null() || !(2..=4096).contains(&num) {
        return None;
    }
    let s = core::slice::from_raw_parts(data, (num - 1) as usize);
    if s.first() != Some(&(b'Z' as u16)) {
        return None; // the game's own messages: cheap way out
    }
    String::from_utf16(s).ok()
}

/// Called for every ProcessEvent of a PlayerController. Returns true if the message was ours.
pub(crate) unsafe fn on_event(pc: *mut UObject, function: *mut UFunction, params: *mut ()) -> bool {
    if function.is_null() {
        return false;
    }
    if NAMES.0 == 0 || NAMES.1 == 0 {
        NAMES = (FName::search_str("ClientMessage").comparison_index, FName::search_str("ServerExecRPC").comparison_index);
    }
    let id = (*function).ustruct.ufield.uobject.name_private.comparison_index;
    if VISUAL_NAME == 0 {
        VISUAL_NAME = FName::search_str("ClientReceiveLocalizedMessage").comparison_index;
    }
    if id == VISUAL_NAME && id != 0 {
        let guest = call_bool(pc, "HasAuthority") != Some(true) && call_bool(pc, "IsLocalController") == Some(true);
        return guest && sync::receive(params);
    }
    if id != NAMES.0 && id != NAMES.1 {
        return false;
    }
    let Some(text) = read_string(params) else { return false };
    let authority = call_bool(pc, "HasAuthority") == Some(true);
    let local = call_bool(pc, "IsLocalController") == Some(true);
    // client side: data from the host
    if id == NAMES.0 && !authority && local && text.starts_with(wire::DATA) {
        if let Some(s) = wire::decode(&text) {
            if REMOTE.is_none() {
                ilog!("MULTIPLAYER: recebendo o HUD do host (onda {})", s.wave);
            }
            REMOTE = Some((s, Instant::now()));
        }
        return true;
    }
    // host side: a remote player with the mod introduces itself
    if id == NAMES.1 && authority && !local && text == wire::HELLO_SYNC {
        if let Some(s) = SUBS.iter_mut().find(|s| s.pc == pc as usize) {
            s.visuals.get_or_insert_with(Default::default);
        }
        return true;
    }
    if id == NAMES.1 && authority && !local && text == wire::HELLO {
        let now = Instant::now();
        match SUBS.iter_mut().find(|s| s.pc == pc as usize) {
            Some(s) => {
                s.hello = now;
                s.idx = (*pc).internal_index;
            }
            None => {
                SUBS.push(Sub { pc: pc as usize, idx: (*pc).internal_index, hello: now, sent: now, visuals: None });
                ilog!("MULTIPLAYER: jogador com o mod entrou ({} recebendo o HUD)", SUBS.len());
            }
        }
        return true;
    }
    false
}

/// Tick of the local controller on a player who is not the host.
pub(crate) unsafe fn client_tick(pc: *mut UObject) {
    let wait = if remote().is_some() { 8.0 } else { 2.0 };
    if HELLO_AT.map_or(false, |t| t.elapsed().as_secs_f32() < wait) {
        return;
    }
    HELLO_AT = Some(Instant::now());
    if !LOGGED {
        LOGGED = true;
        ilog!("MULTIPLAYER: nao sou o host; pedindo o HUD (o host tambem precisa do mod)");
    }
    send_string(pc, "ServerExecRPC", "Msg", wire::HELLO);
    send_string(pc, "ServerExecRPC", "Msg", wire::HELLO_SYNC);
}

/// Tick, on the host, of another player's controller.
pub(crate) unsafe fn host_remote_tick(pc: *mut UObject) {
    let Some(i) = SUBS.iter().position(|s| s.pc == pc as usize) else { return };
    if !obj_valid(SUBS[i].pc, SUBS[i].idx) || SUBS[i].hello.elapsed().as_secs_f32() > 30.0 {
        SUBS.swap_remove(i);
        return;
    }
    if cfg().enabled {
        // every tick, so a ragdoll starts on the guest right away
        if let (Some(told), Some(st)) = (SUBS[i].visuals.as_mut(), STATE.as_ref()) {
            sync::host_tick(pc, told, st);
        }
    }
    if SUBS[i].sent.elapsed().as_secs_f32() < 0.33 || !cfg().enabled {
        return;
    }
    SUBS[i].sent = Instant::now();
    let Some(st) = STATE.as_ref() else { return };
    let blips = match player_pos(pc) {
        Some((_, at)) if cfg().hud_radar => panel::blips(st, at),
        _ => Vec::new(),
    };
    let text = wire::encode(&panel::hud_state(st, blips));
    send_string(pc, "ClientMessage", "S", &text);
}
