//! Windows 2 MB Large Pages (`SeLockMemoryPrivilege`) detection and one-click
//! Win32 LSA grant (`LsaOpenPolicy` + `LsaAddAccountRights`) via UAC.
//!
//! Ported from `larp-more-better/larp-more-better` v0.8.1
//! (`launcher/apps/larp-launcher/src/large_pages.rs`, GPL-3.0-or-later) and
//! adapted for Redline's `pcsetup` checks and `SetupFix` flow.

use anyhow::{Context, Result, bail, ensure};

use super::{Check, Status};

/// Windows privilege name required for `VirtualAlloc(..., MEM_LARGE_PAGES)` and
/// mimalloc large OS pages.
pub const PRIVILEGE_NAME: &str = "SeLockMemoryPrivilege";

/// Environment variable consumed by mimalloc v3 before `main()` to enable
/// 2 MiB OS large pages for the Rust heap (silently falls back to 4 KiB if the
/// process token lacks `SeLockMemoryPrivilege`).
pub const ENV_MIMALLOC_LARGE_PAGES: &str = "MIMALLOC_ALLOW_LARGE_OS_PAGES";

/// Internal CLI flag passed when self-elevating via UAC `runas`.
pub const HELPER_ARG: &str = "--grant-large-pages";

/// Read-only status of `SeLockMemoryPrivilege` on the current process token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargePageStatus {
    /// Current process token holds `SeLockMemoryPrivilege`.
    Available,
    /// Current process is running under a UAC-filtered local Administrator
    /// token (`TokenElevationTypeLimited`), which strips `SeLockMemoryPrivilege`
    /// even after the right is granted and Windows has rebooted.
    FilteredAdminToken,
    /// Current process token does not hold `SeLockMemoryPrivilege`.
    NeedsPrivilege,
    /// Status could not be queried (non-Windows host or Win32 query error).
    Unknown,
}

/// Outcome of the opt-in UAC action to grant `SeLockMemoryPrivilege`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnableOutcome {
    /// Local Security Policy was updated; user must sign out or reboot once.
    EnabledNeedsSignOut,
    /// Local Security Policy was updated for a UAC-filtered local Administrator
    /// account; user must sign out/reboot once and launch as Administrator.
    GrantedRebootAndRunAsAdmin,
    /// Privilege was already present on the current process token.
    AlreadyAvailable,
    /// User canceled the UAC prompt; no system changes were made.
    Canceled,
}

/// Strictly validate a Windows SID string matching `^S-1-[0-9]+(-[0-9]+)*$`.
pub fn is_valid_sid(sid: &str) -> bool {
    if sid.len() > 184 {
        return false;
    }
    let Some(rest) = sid.strip_prefix("S-1-") else {
        return false;
    };
    let mut parts = rest.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

/// Classify `LargePageStatus` from `TokenPrivileges` presence and whether the
/// process holds a UAC-filtered Administrator token.
pub fn classify_token_status(
    has_lock_memory_priv: bool,
    is_limited_admin_token: bool,
) -> LargePageStatus {
    if has_lock_memory_priv {
        LargePageStatus::Available
    } else if is_limited_admin_token {
        LargePageStatus::FilteredAdminToken
    } else {
        LargePageStatus::NeedsPrivilege
    }
}

/// Map a successful LSA grant to the honest post-UAC outcome.
pub fn outcome_for_grant_success(pre_uac_status: LargePageStatus) -> EnableOutcome {
    match pre_uac_status {
        LargePageStatus::FilteredAdminToken => EnableOutcome::GrantedRebootAndRunAsAdmin,
        _ => EnableOutcome::EnabledNeedsSignOut,
    }
}

/// Build safe, injection-proof CLI arguments for self-elevated
/// `redline-launcher.exe --grant-large-pages <SID>`.
pub fn format_runas_params(sid: &str) -> Result<String> {
    ensure!(is_valid_sid(sid), "Invalid Windows SID: {sid}");
    Ok(format!("{HELPER_ARG} {sid}"))
}

/// Encode a Windows privilege name for `LSA_UNICODE_STRING`.
pub fn encode_lsa_privilege_utf16(name: &str) -> Result<(Vec<u16>, u16, u16)> {
    ensure!(
        !name.is_empty() && !name.contains('\0'),
        "Invalid LSA privilege name"
    );
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    let byte_len = wide
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .context("LSA privilege name exceeds u16 byte length")?;
    wide.push(0);
    let max_byte_len = wide
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .context("LSA privilege name exceeds u16 maximum byte length")?;
    Ok((wide, byte_len, max_byte_len))
}

/// Format common Win32 error codes returned by LSA grant helpers.
pub fn format_win32_error_code(code: u32) -> String {
    match code {
        5 => "Access denied (Win32 error 5 / ERROR_ACCESS_DENIED)".to_owned(),
        87 => "Invalid parameter (Win32 error 87 / ERROR_INVALID_PARAMETER)".to_owned(),
        1317 => "Account does not exist (Win32 error 1317 / ERROR_NO_SUCH_USER)".to_owned(),
        1337 => "Invalid Windows SID (Win32 error 1337 / ERROR_INVALID_SID)".to_owned(),
        other => format!("Win32 error {other} (0x{other:08X})"),
    }
}

/// Builds the PC Setup row shown under `System → Status → PC recommendations`.
pub(crate) fn check_large_pages() -> Check {
    const TITLE: &str = "Windows Large Pages (2 MB)";
    match query_status() {
        LargePageStatus::Available => Check::new(
            "largepages",
            TITLE,
            Status::Ok,
            "SeLockMemoryPrivilege active. 2 MB Large Pages can reduce CPU/TLB overhead.",
        ),
        LargePageStatus::FilteredAdminToken => Check::new(
            "largepages",
            TITLE,
            Status::Info,
            "Optional: grant 'Lock pages in memory' (SeLockMemoryPrivilege) for lower CPU overhead. On a UAC-filtered Administrator account, sign out/reboot once and launch as Administrator after granting.",
        )
        .fix("Enable Large Pages", false, false),
        LargePageStatus::NeedsPrivilege => Check::new(
            "largepages",
            TITLE,
            Status::Info,
            "Optional: grant 'Lock pages in memory' (SeLockMemoryPrivilege) so Windows can allocate 2 MB Large Pages for lower CPU/TLB overhead. Sign out or reboot once after enabling.",
        )
        .fix("Enable Large Pages", false, false),
        LargePageStatus::Unknown => Check::new(
            "largepages",
            TITLE,
            Status::Info,
            "Could not query SeLockMemoryPrivilege status on this system.",
        ),
    }
}

/// Apply the one-click action for `SetupFix::LargePages`.
pub(crate) fn apply_enable() -> Result<String> {
    match enable_large_pages()? {
        EnableOutcome::AlreadyAvailable => {
            Ok("Large Pages (SeLockMemoryPrivilege) is already enabled on this Windows session.".into())
        }
        EnableOutcome::EnabledNeedsSignOut => Ok(
            "Granted SeLockMemoryPrivilege ('Lock pages in memory'). Sign out or reboot Windows once to activate 2 MB Large Pages."
                .into(),
        ),
        EnableOutcome::GrantedRebootAndRunAsAdmin => Ok(
            "Granted SeLockMemoryPrivilege. Because this is a UAC-filtered Administrator account, sign out or reboot once and launch as Administrator to use 2 MB Large Pages."
                .into(),
        ),
        EnableOutcome::Canceled => bail!("UAC prompt canceled — no system changes made."),
    }
}

#[cfg(not(windows))]
pub fn query_status() -> LargePageStatus {
    LargePageStatus::Unknown
}

#[cfg(not(windows))]
pub fn enable_large_pages() -> Result<EnableOutcome> {
    bail!("Large Pages setup is only supported on Windows.")
}

#[cfg(windows)]
pub fn query_status() -> LargePageStatus {
    win::query_status_impl()
}

#[cfg(windows)]
pub fn enable_large_pages() -> Result<EnableOutcome> {
    win::enable_impl()
}

/// Entry point when invoked as `redline-launcher.exe --grant-large-pages <SID>`.
#[cfg(windows)]
pub fn helper_main(sid_arg: Option<&std::ffi::OsStr>) -> i32 {
    let Some(sid) = sid_arg.and_then(|s| s.to_str()) else {
        return 1337;
    };
    if !is_valid_sid(sid) {
        return 1337;
    }
    match win::grant_privilege_for_sid(sid) {
        Ok(()) => 0,
        Err(code) => code as i32,
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use super::*;
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, LUID, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
    use windows::Win32::Security::{
        GetTokenInformation, LookupPrivilegeValueW, TOKEN_ELEVATION_TYPE, TOKEN_PRIVILEGES,
        TOKEN_QUERY, TOKEN_USER, TokenElevationType, TokenElevationTypeLimited, TokenPrivileges,
        TokenUser,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
    };
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, PWSTR, w};

    #[repr(C)]
    struct LsaObjectAttributes {
        length: u32,
        root_directory: *mut c_void,
        object_name: *mut c_void,
        attributes: u32,
        security_descriptor: *mut c_void,
        security_quality_of_service: *mut c_void,
    }

    #[repr(C)]
    struct LsaUnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn LsaOpenPolicy(
            system_name: *const LsaUnicodeString,
            object_attributes: *mut LsaObjectAttributes,
            desired_access: u32,
            policy_handle: *mut *mut c_void,
        ) -> u32;
        fn LsaAddAccountRights(
            policy_handle: *mut c_void,
            account_sid: *mut c_void,
            user_rights: *const LsaUnicodeString,
            count_of_rights: u32,
        ) -> u32;
        fn LsaClose(object_handle: *mut c_void) -> u32;
        fn LsaNtStatusToWinError(status: u32) -> u32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    const POLICY_CREATE_ACCOUNT: u32 = 0x0000_0010;
    const POLICY_LOOKUP_NAMES: u32 = 0x0000_0800;

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn query_status_impl() -> LargePageStatus {
        let mut token = HANDLE::default();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
            return LargePageStatus::Unknown;
        }
        let guard = HandleGuard(token);

        let mut target = LUID::default();
        let priv_w: Vec<u16> = PRIVILEGE_NAME.encode_utf16().chain(Some(0)).collect();
        if unsafe { LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(priv_w.as_ptr()), &mut target) }
            .is_err()
        {
            return LargePageStatus::Unknown;
        }

        let mut needed = 0u32;
        let _ = unsafe { GetTokenInformation(guard.0, TokenPrivileges, None, 0, &mut needed) };
        if needed == 0 {
            return LargePageStatus::Unknown;
        }
        let mut buf = vec![0u8; needed as usize];
        if unsafe {
            GetTokenInformation(
                guard.0,
                TokenPrivileges,
                Some(buf.as_mut_ptr().cast()),
                needed,
                &mut needed,
            )
        }
        .is_err()
        {
            return LargePageStatus::Unknown;
        }

        let has_priv = unsafe {
            let tp = &*(buf.as_ptr().cast::<TOKEN_PRIVILEGES>());
            let slice = std::slice::from_raw_parts(tp.Privileges.as_ptr(), tp.PrivilegeCount as usize);
            slice
                .iter()
                .any(|p| p.Luid.LowPart == target.LowPart && p.Luid.HighPart == target.HighPart)
        };

        let mut elev_type = TOKEN_ELEVATION_TYPE::default();
        let mut elev_len = 0u32;
        let is_limited = unsafe {
            GetTokenInformation(
                guard.0,
                TokenElevationType,
                Some(std::ptr::from_mut(&mut elev_type).cast()),
                size_of::<TOKEN_ELEVATION_TYPE>() as u32,
                &mut elev_len,
            )
        }
        .is_ok()
            && elev_type == TokenElevationTypeLimited;

        classify_token_status(has_priv, is_limited)
    }

    fn current_user_sid() -> Result<String> {
        let mut token = HANDLE::default();
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
            .context("OpenProcessToken failed")?;
        let guard = HandleGuard(token);

        let mut needed = 0u32;
        let _ = unsafe { GetTokenInformation(guard.0, TokenUser, None, 0, &mut needed) };
        ensure!(needed > 0, "GetTokenInformation(TokenUser) returned zero length");
        let mut buf = vec![0u8; needed as usize];
        unsafe {
            GetTokenInformation(
                guard.0,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                needed,
                &mut needed,
            )
        }
        .context("GetTokenInformation(TokenUser) failed")?;

        let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
        let mut sid_str = PWSTR::null();
        unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_str) }
            .context("ConvertSidToStringSidW failed")?;
        let sid = unsafe { sid_str.to_string() }.context("Invalid UTF-16 SID string")?;
        unsafe {
            let _ = LocalFree(sid_str.0.cast());
        }
        ensure!(is_valid_sid(&sid), "Queried SID failed validation");
        Ok(sid)
    }

    pub(super) fn grant_privilege_for_sid(sid_str: &str) -> std::result::Result<(), u32> {
        if !is_valid_sid(sid_str) {
            return Err(1337);
        }
        let sid_w: Vec<u16> = sid_str.encode_utf16().chain(Some(0)).collect();
        let mut sid_ptr = windows::Win32::Security::PSID::default();
        if unsafe { ConvertStringSidToSidW(PCWSTR(sid_w.as_ptr()), &mut sid_ptr) }.is_err()
            || sid_ptr.0.is_null()
        {
            return Err(1337);
        }

        let mut attrs = LsaObjectAttributes {
            length: size_of::<LsaObjectAttributes>() as u32,
            root_directory: std::ptr::null_mut(),
            object_name: std::ptr::null_mut(),
            attributes: 0,
            security_descriptor: std::ptr::null_mut(),
            security_quality_of_service: std::ptr::null_mut(),
        };
        let mut policy: *mut c_void = std::ptr::null_mut();
        let open_status = unsafe {
            LsaOpenPolicy(
                std::ptr::null(),
                &mut attrs,
                POLICY_CREATE_ACCOUNT | POLICY_LOOKUP_NAMES,
                &mut policy,
            )
        };
        let open_err = unsafe { LsaNtStatusToWinError(open_status) };
        if open_err != 0 || policy.is_null() {
            unsafe {
                let _ = LocalFree(sid_ptr.0);
            }
            return Err(if open_err != 0 { open_err } else { 5 });
        }

        let (mut priv_w, len_bytes, max_bytes) =
            encode_lsa_privilege_utf16(PRIVILEGE_NAME).map_err(|_| 87u32)?;
        let right = LsaUnicodeString {
            length: len_bytes,
            maximum_length: max_bytes,
            buffer: priv_w.as_mut_ptr(),
        };
        let add_status = unsafe { LsaAddAccountRights(policy, sid_ptr.0, &right, 1) };
        let add_err = unsafe { LsaNtStatusToWinError(add_status) };
        unsafe {
            let _ = LsaClose(policy);
            let _ = LocalFree(sid_ptr.0);
        }
        if add_err == 0 { Ok(()) } else { Err(add_err) }
    }

    pub(super) fn enable_impl() -> Result<EnableOutcome> {
        let pre = query_status_impl();
        if pre == LargePageStatus::Available {
            return Ok(EnableOutcome::AlreadyAvailable);
        }
        let sid = current_user_sid()?;
        let params = format_runas_params(&sid)?;
        let exe = std::env::current_exe().context("Could not resolve launcher path")?;
        let exe_w: Vec<u16> = exe.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        let params_w: Vec<u16> = params.encode_utf16().chain(Some(0)).collect();

        let mut op = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            lpDirectory: PCWSTR::null(),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };

        if let Err(err) = unsafe { ShellExecuteExW(&mut op) } {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(EnableOutcome::Canceled);
            }
            return Err(err).context("Could not start elevated Large Pages helper");
        }

        let proc_guard = HandleGuard(op.hProcess);
        let wait = unsafe { WaitForSingleObject(proc_guard.0, 120_000) };
        if wait == WAIT_TIMEOUT {
            bail!("Timed out waiting for elevated Large Pages helper.");
        }
        ensure!(wait == WAIT_OBJECT_0, "WaitForSingleObject failed for Large Pages helper.");

        let mut exit_code = 1u32;
        unsafe {
            GetExitCodeProcess(proc_guard.0, &mut exit_code)
                .context("GetExitCodeProcess failed")?;
        }
        if exit_code != 0 {
            bail!(
                "Windows refused SeLockMemoryPrivilege: {}",
                format_win32_error_code(exit_code)
            );
        }
        Ok(outcome_for_grant_success(pre))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SID: &str = "S-1-5-21-3623811015-3361044348-30300820-1001";
    const ADMIN_SID: &str = "S-1-5-32-544";

    #[test]
    fn sid_validator_accepts_valid_and_rejects_injections() {
        for good in [TEST_SID, ADMIN_SID, "S-1-1-0", "S-1-5-18", "S-1-5-21-0-0-0-500"] {
            assert!(is_valid_sid(good), "expected valid SID: {good}");
        }
        for bad in [
            "",
            "S-1-",
            "S-1-5-",
            "S-1--5",
            "S-2-5-21-1001",
            "s-1-5-21-1001",
            "*S-1-5-21-1001",
            "S-1-5-21-1001 ",
            " S-1-5-21-1001",
            "S-1-5-21-1001,BUILTIN\\Users",
            "S-1-5-21-1001; calc.exe",
            "S-1-5-21-1001\r\nSeDebugPrivilege = *S-1-1-0",
            "S-1-5-21-abc",
            "Administrators",
        ] {
            assert!(!is_valid_sid(bad), "expected invalid SID: {bad:?}");
        }
    }

    #[test]
    fn classify_token_status_distinguishes_all_states() {
        assert_eq!(classify_token_status(true, false), LargePageStatus::Available);
        assert_eq!(classify_token_status(true, true), LargePageStatus::Available);
        assert_eq!(classify_token_status(false, true), LargePageStatus::FilteredAdminToken);
        assert_eq!(classify_token_status(false, false), LargePageStatus::NeedsPrivilege);
    }

    #[test]
    fn outcome_for_grant_success_handles_filtered_admin_vs_standard() {
        assert_eq!(
            outcome_for_grant_success(LargePageStatus::FilteredAdminToken),
            EnableOutcome::GrantedRebootAndRunAsAdmin
        );
        assert_eq!(
            outcome_for_grant_success(LargePageStatus::NeedsPrivilege),
            EnableOutcome::EnabledNeedsSignOut
        );
        assert_eq!(
            outcome_for_grant_success(LargePageStatus::Unknown),
            EnableOutcome::EnabledNeedsSignOut
        );
    }

    #[test]
    fn encode_lsa_privilege_utf16_matches_win32_contract() -> Result<()> {
        let (wide, len_bytes, max_bytes) = encode_lsa_privilege_utf16(PRIVILEGE_NAME)?;
        assert_eq!(len_bytes, 42);
        assert_eq!(max_bytes, 44);
        assert_eq!(wide.len(), 22);
        assert_eq!(*wide.last().unwrap(), 0);
        assert_eq!(String::from_utf16(&wide[..21])?, PRIVILEGE_NAME);
        assert!(encode_lsa_privilege_utf16("").is_err());
        assert!(encode_lsa_privilege_utf16("SeLock\0Memory").is_err());
        Ok(())
    }

    #[test]
    fn format_runas_params_accepts_only_valid_sids() -> Result<()> {
        let params = format_runas_params(TEST_SID)?;
        assert_eq!(params, format!("{HELPER_ARG} {TEST_SID}"));
        assert!(format_runas_params("bad-sid").is_err());
        assert!(format_runas_params("S-1-5-21-1001 --other").is_err());
        Ok(())
    }

    #[test]
    fn format_win32_error_code_formats_known_and_unknown_codes() {
        assert!(format_win32_error_code(5).contains("Access denied"));
        assert!(format_win32_error_code(87).contains("Invalid parameter"));
        assert!(format_win32_error_code(1317).contains("Account does not exist"));
        assert!(format_win32_error_code(1337).contains("Invalid Windows SID"));
        assert_eq!(format_win32_error_code(1722), "Win32 error 1722 (0x000006BA)");
    }
}
