//! `LARP_HOST_NAME=<file name>`: the name the process' main module goes by
//! while mods load (auto-defaults to `victory.exe` when `mods/winmm.dll` exists).

/// Returns the configured host file name, or `"victory.exe"` when `mods/winmm.dll` is present.
pub fn configured() -> Option<String> {
    if let Ok(value) = std::env::var("LARP_HOST_NAME") {
        let name = value.trim();
        if name.is_empty() || matches!(name.to_ascii_lowercase().as_str(), "0" | "off" | "none") {
            return None;
        }
        if !valid(name) {
            tracing::warn!(value = name, "LARP_HOST_NAME is not a plain file name: ignored");
            return None;
        }
        return Some(name.to_owned());
    }
    let has_winmm = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("mods").join("winmm.dll").is_file()))
        .unwrap_or(false);
    has_winmm.then(|| "victory.exe".to_owned())
}

/// A file name only: no folder, drive or stream part, at most 200 UTF-16 units, not `.`/`..`.
pub fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= 200
        && name != "."
        && name != ".."
        && !name.chars().any(|c| {
            matches!(
                c,
                '\\' | '/' | ':' | '\0' | '<' | '>' | '"' | '|' | '?' | '*'
            )
        })
}

/// The folder part of `full` (up to and with its last separator) followed by `name`.
pub fn with_file_name(full: &[u16], name: &str) -> Vec<u16> {
    let cut = full
        .iter()
        .rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/'))
        .map_or(0, |i| i + 1);
    let mut out = full[..cut].to_vec();
    out.extend(name.encode_utf16());
    out
}

#[cfg(windows)]
use imp::rename_main_module;

#[cfg(not(windows))]
fn rename_main_module(_name: &str) -> Option<()> {
    None
}

/// Keeps the main module under `LARP_HOST_NAME` until dropped.
pub struct Guard {
    #[cfg(windows)]
    _renamed: Option<imp::Renamed>,
}

/// Shows the main module as `LARP_HOST_NAME` (or `victory.exe` for `mods/winmm.dll`) while mods load.
pub fn apply() -> Guard {
    let Some(name) = configured() else {
        return Guard {
            #[cfg(windows)]
            _renamed: None,
        };
    };
    let renamed = rename_main_module(&name);
    if renamed.is_some() {
        tracing::info!(name = %name, "main module shown under host_name until mods are loaded");
    } else {
        tracing::warn!(name = %name, "host_name: main module entry not found, name unchanged");
    }
    Guard {
        #[cfg(windows)]
        _renamed: renamed,
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::{c_char, c_void};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    const PEB_IMAGE_BASE: usize = 0x10;
    const PEB_LDR: usize = 0x18;
    const LDR_IN_LOAD_ORDER: usize = 0x10;
    const ENTRY_DLL_BASE: usize = 0x30;
    const ENTRY_FULL_NAME: usize = 0x48;
    const ENTRY_BASE_NAME: usize = 0x58;

    type LockFn = unsafe extern "system" fn(u32, *mut u32, *mut usize) -> i32;
    type UnlockFn = unsafe extern "system" fn(u32, usize) -> i32;

    struct LoaderLock {
        unlock: UnlockFn,
        cookie: usize,
    }

    impl LoaderLock {
        fn take() -> Option<Self> {
            let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain(Some(0)).collect();
            // SAFETY: NUL-terminated name; ntdll is in every process.
            let module = unsafe { GetModuleHandleW(ntdll.as_ptr()) };
            if module.is_null() {
                return None;
            }
            // SAFETY: exported by ntdll with these signatures.
            let (lock, unlock) = unsafe {
                let l = GetProcAddress(module, c"LdrLockLoaderLock".as_ptr());
                let u = GetProcAddress(module, c"LdrUnlockLoaderLock".as_ptr());
                if l.is_null() || u.is_null() {
                    return None;
                }
                (
                    std::mem::transmute::<*mut c_void, LockFn>(l),
                    std::mem::transmute::<*mut c_void, UnlockFn>(u),
                )
            };
            let mut cookie = 0usize;
            // SAFETY: flags 0 (wait, return status), no state out.
            let status = unsafe { lock(0, std::ptr::null_mut(), &mut cookie) };
            (status >= 0).then_some(Self { unlock, cookie })
        }
    }

    impl Drop for LoaderLock {
        fn drop(&mut self) {
            // SAFETY: the cookie of our own lock.
            unsafe { (self.unlock)(0, self.cookie) };
        }
    }

    fn peb() -> *const u8 {
        let peb: *const u8;
        // SAFETY: on x64 Windows `gs:[0x60]` is the current PEB.
        unsafe {
            core::arch::asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, readonly, preserves_flags))
        };
        peb
    }

    unsafe fn main_entry() -> Option<*mut u8> {
        let peb = peb();
        // SAFETY: the PEB is the process' own; its fields are pointers.
        unsafe {
            let base = *(peb.add(PEB_IMAGE_BASE) as *const usize);
            let ldr = *(peb.add(PEB_LDR) as *const *mut u8);
            if ldr.is_null() {
                return None;
            }
            let head = ldr.add(LDR_IN_LOAD_ORDER);
            let mut link = *(head as *const *mut u8);
            while !link.is_null() && link != head {
                if *(link.add(ENTRY_DLL_BASE) as *const usize) == base {
                    return Some(link);
                }
                link = *(link as *const *mut u8);
            }
        }
        None
    }

    fn leaked(text: Vec<u16>) -> UnicodeString {
        let length = (text.len() * 2) as u16;
        let mut text = text;
        text.push(0);
        let buffer = Box::leak(text.into_boxed_slice()).as_mut_ptr();
        UnicodeString {
            length,
            maximum_length: length + 2,
            buffer,
        }
    }

    pub struct Renamed {
        entry: *mut u8,
        full: UnicodeString,
        base: UnicodeString,
    }

    pub fn rename_main_module(name: &str) -> Option<Renamed> {
        let _lock = LoaderLock::take()?;
        // SAFETY: loader lock is held; strings are leaked so readers never see freed memory.
        unsafe {
            let entry = main_entry()?;
            let full_at = entry.add(ENTRY_FULL_NAME) as *mut UnicodeString;
            let base_at = entry.add(ENTRY_BASE_NAME) as *mut UnicodeString;
            let full = *full_at;
            let base = *base_at;
            let old: &[u16] = if full.buffer.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(full.buffer, usize::from(full.length / 2))
            };
            full_at.write(leaked(super::with_file_name(old, name)));
            base_at.write(leaked(name.encode_utf16().collect()));
            Some(Renamed { entry, full, base })
        }
    }

    impl Drop for Renamed {
        fn drop(&mut self) {
            let _lock = LoaderLock::take();
            // SAFETY: loader entry of main module lives for the whole process.
            unsafe {
                (self.entry.add(ENTRY_FULL_NAME) as *mut UnicodeString).write(self.full);
                (self.entry.add(ENTRY_BASE_NAME) as *mut UnicodeString).write(self.base);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_file_names_only() {
        assert!(valid("victory.exe"));
        assert!(!valid(""));
        assert!(!valid("a\\b.exe"));
        assert!(!valid("a/b.exe"));
    }

    #[test]
    fn keeps_the_folder() {
        let full: Vec<u16> = "C:\\dir\\vodka.exe".encode_utf16().collect();
        let out = String::from_utf16_lossy(&with_file_name(&full, "victory.exe"));
        assert_eq!(out, "C:\\dir\\victory.exe");
    }
}
