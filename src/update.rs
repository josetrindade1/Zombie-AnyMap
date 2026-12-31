//! "Your file is outdated" and the update button. Asks GitHub for the latest release on a background
//! thread; downloads only when the player clicks. No engine calls here.
use crate::release::{self, Version};
use core::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const LATEST: &str = "https://api.github.com/repos/josetrindade1/Zombie-AnyMap/releases/latest";
const PAGE: &str = "https://github.com/josetrindade1/Zombie-AnyMap/releases/latest";

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Outdated { latest: Version, dll: Option<(String, u64)> },
    Downloading,
    /// installed: the game must be restarted
    Restart(Version),
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set(s: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

pub fn current() -> Version {
    release::parse_version(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0))
}

pub fn show(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// One look per game session.
pub fn check_once() {
    {
        let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        if *s != Status::Idle {
            return;
        }
        *s = Status::Checking;
    }
    check();
}

pub fn check() {
    set(Status::Checking);
    let _ = std::thread::Builder::new().name("zam-update".into()).spawn(|| {
        let answer = net::get(LATEST, 1 << 20).and_then(|b| release::parse_release(&String::from_utf8_lossy(&b)).ok_or_else(|| "unexpected answer".to_string()));
        set(match answer {
            Ok(r) if r.version > current() => Status::Outdated { latest: r.version, dll: r.dll },
            Ok(_) => Status::UpToDate,
            Err(e) => Status::Failed(e),
        });
    });
}

/// Downloads the new DLL and swaps it in. `module` is the path of the DLL that is running.
pub fn install(module: PathBuf) {
    let Status::Outdated { latest, dll: Some((url, size)) } = status() else { return };
    set(Status::Downloading);
    let _ = std::thread::Builder::new().name("zam-update".into()).spawn(move || {
        let done = net::get(&url, 32 << 20).and_then(|data| {
            if release::valid_download(&data, size) {
                swap(&module, &data)
            } else {
                Err("incomplete or invalid download".to_string())
            }
        });
        set(match done {
            Ok(()) => Status::Restart(latest),
            Err(e) => Status::Failed(e),
        });
    });
}

/// Where the new and the old file wait: never inside `brickworks/`, the loader opens everything there.
fn side_files(module: &Path) -> Option<(PathBuf, PathBuf)> {
    let name = module.file_name()?.to_str()?;
    let mut dir = module.parent()?;
    if dir.file_name().is_some_and(|d| d.eq_ignore_ascii_case("brickworks")) {
        dir = dir.parent()?;
    }
    Some((dir.join(format!("{name}.new")), dir.join(format!("{name}.old"))))
}

/// A loaded DLL cannot be overwritten on Windows, but it can be renamed away.
pub fn swap(module: &Path, data: &[u8]) -> Result<(), String> {
    let (new, old) = side_files(module).ok_or("bad module path")?;
    std::fs::write(&new, data).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(module, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&new, module) {
        let _ = std::fs::rename(&old, module); // put the working file back
        return Err(e.to_string());
    }
    Ok(())
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(hwnd: *mut c_void, op: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Path of the DLL that contains `address`.
pub fn module_path(address: usize) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut handle = core::ptr::null_mut();
    // FROM_ADDRESS | UNCHANGED_REFCOUNT
    if unsafe { GetModuleHandleExW(0x4 | 0x2, address as *const c_void, &mut handle) } == 0 {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetModuleFileNameW(handle, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// Opens the releases page in the browser (fixed address).
pub fn open_page() {
    unsafe {
        ShellExecuteW(core::ptr::null_mut(), wide("open").as_ptr(), wide(PAGE).as_ptr(), core::ptr::null(), core::ptr::null(), 1);
    }
}

mod net {
    use super::{c_void, wide};

    #[link(name = "wininet")]
    extern "system" {
        fn InternetOpenW(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> *mut c_void;
        fn InternetOpenUrlW(net: *mut c_void, url: *const u16, headers: *const u16, len: u32, flags: u32, context: usize) -> *mut c_void;
        fn InternetReadFile(file: *mut c_void, buf: *mut u8, len: u32, read: *mut u32) -> i32;
        fn InternetCloseHandle(h: *mut c_void) -> i32;
        fn InternetSetOptionW(h: *mut c_void, option: u32, value: *const c_void, len: u32) -> i32;
        fn HttpQueryInfoW(req: *mut c_void, level: u32, buf: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
    }

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { InternetCloseHandle(self.0) };
        }
    }

    /// HTTPS GET (follows redirects), at most `max` bytes.
    pub fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
        unsafe {
            let agent = wide("ZombieAnyMap");
            let root = InternetOpenW(agent.as_ptr(), 0, core::ptr::null(), core::ptr::null(), 0);
            if root.is_null() {
                return Err("no internet access".into());
            }
            let root = Handle(root);
            let timeout: u32 = 15_000;
            for option in [2u32, 6] {
                InternetSetOptionW(root.0, option, &timeout as *const u32 as *const c_void, 4);
            }
            // RELOAD | NO_CACHE_WRITE | SECURE
            let req = InternetOpenUrlW(root.0, wide(url).as_ptr(), core::ptr::null(), 0, 0x8000_0000 | 0x0400_0000 | 0x0080_0000, 0);
            if req.is_null() {
                return Err("could not reach GitHub".into());
            }
            let req = Handle(req);
            let (mut code, mut len) = (0u32, 4u32);
            // STATUS_CODE | FLAG_NUMBER
            if HttpQueryInfoW(req.0, 19 | 0x2000_0000, &mut code as *mut u32 as *mut c_void, &mut len, core::ptr::null_mut()) == 0 || code != 200 {
                return Err(format!("GitHub answered {code}"));
            }
            let mut out = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let mut n = 0u32;
                if InternetReadFile(req.0, chunk.as_mut_ptr(), chunk.len() as u32, &mut n) == 0 {
                    return Err("connection lost".into());
                }
                if n == 0 {
                    return Ok(out);
                }
                out.extend_from_slice(&chunk[..n as usize]);
                if out.len() > max {
                    return Err("file too large".into());
                }
            }
        }
    }
}
