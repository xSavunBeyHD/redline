//! Optional native keyboard & mouse controls via TrueKeys (GPL-3.0, downloaded
//! on demand from GitHub and verified against pinned SHA-256 digests — never
//! bundled inside Redline release archives).
//!
//! Inspired by `ka1qux/clancy-larp`'s `nativekeys.rs`:
//! - Downloads `truekeys-0.4.4-windows.zip` into `<runtime_root>/truekeys/`.
//! - Verifies both the archive SHA-256 and every extracted member's SHA-256.
//! - Runs `truekeys-installer.exe --install|--uninstall <game_dir>` with no window.
//! - Sets `host_pad = keep` in `<game_dir>/truekeys.ini` so physical controllers
//!   continue to work alongside TrueKeys.
//! - Launch-time `LARP_MOUSE_RAW_THREAD=0` compatibility is already handled by
//!   `process::environment::apply_truekeys_compat`.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const VERSION: &str = "0.4.4";
pub const PAGE: &str = "https://github.com/FiveNine/truekeys/releases/tag/v0.4.4";
const URL: &str =
    "https://github.com/FiveNine/truekeys/releases/download/v0.4.4/truekeys-0.4.4-windows.zip";
/// Pinned SHA-256 of the upstream `truekeys-0.4.4-windows.zip` release archive.
const ZIP_SHA256: &str = "07ACA668F166BD896512E932180BB188855A1E194ADD10555A74284DA28CE8D5";
/// Maximum accepted download size (64 MiB safety cap).
const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
/// Subdirectory inside the upstream zip archive.
const ZIP_DIR: &str = "truekeys-0.4.4";
/// Exact members extracted into `<runtime_root>/truekeys/`, each SHA-256 verified.
const MEMBERS: [(&str, &str); 4] = [
    (
        "truekeys-installer.exe",
        "4EBB94184D58D735CB01F2101CFA27B61AE34DD8D09FE2BC6EE6B7E76ABC647D",
    ),
    (
        "truekeys.dll",
        "0AA8018F2AA3C5D9E7A5CCBA99DC405AE4A0AC3C29E14604D4D2600A97CAD48C",
    ),
    (
        "LICENSE.txt",
        "3972DC9744F6499F0F9B2DBF76696F2AE7AD8AF9B23DDE66D6AF86C9DFB36986",
    ),
    (
        "THIRD-PARTY.txt",
        "57D40A35888E7074BD7EFD4CD3877AB3ECBF30659D42220B895D90610F9A5560",
    ),
];

const LOADER: &str = "amd_fidelityfx_loader_xbox.dll";
const LOADER_ORIGINAL: &str = "amd_fidelityfx_loader_xbox_original.dll";
pub const INI: &str = "truekeys.ini";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub version: &'static str,
    pub page: &'static str,
    pub game_dir_ready: bool,
    pub cached: bool,
    pub installed: bool,
    pub host_pad_kept: bool,
    pub cache_dir: String,
}

/// Directory beside `redline.exe` where verified TrueKeys installer files live.
pub fn dir(root: &Path) -> PathBuf {
    root.join("truekeys")
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        File::open(path).with_context(|| format!("Opening {} for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02X}");
    }
    Ok(hex)
}

/// Whether all four pinned TrueKeys files are present and match their SHA-256.
pub fn cached(root: &Path) -> bool {
    let target = dir(root);
    MEMBERS
        .iter()
        .all(|(name, want)| sha256_file(&target.join(name)).is_ok_and(|got| got == *want))
}

/// Whether TrueKeys appears installed in `game_dir`: both loaders and `truekeys.ini`.
pub fn installed(game_dir: &Path) -> bool {
    !game_dir.as_os_str().is_empty()
        && game_dir.join(LOADER).is_file()
        && game_dir.join(LOADER_ORIGINAL).is_file()
        && game_dir.join(INI).is_file()
}

fn read_host_pad_kept(game_dir: &Path) -> bool {
    let Ok(text) = fs::read_to_string(game_dir.join(INI)) else {
        return false;
    };
    text.lines().any(|line| {
        let trimmed = line.split([';', '#']).next().unwrap_or("").trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            return false;
        };
        k.trim().eq_ignore_ascii_case("host_pad") && v.trim().eq_ignore_ascii_case("keep")
    })
}

pub fn status(root: &Path, game_dir: &Path) -> Status {
    let game_dir_ready = !game_dir.as_os_str().is_empty() && game_dir.is_dir();
    let is_installed = game_dir_ready && installed(game_dir);
    Status {
        version: VERSION,
        page: PAGE,
        game_dir_ready,
        cached: cached(root),
        installed: is_installed,
        host_pad_kept: is_installed && read_host_pad_kept(game_dir),
        cache_dir: dir(root).display().to_string(),
    }
}

/// Updates `key = value` inside an INI file while preserving unrelated lines
/// and comments. Inserts before the first section header (or appends) if absent.
pub fn set_ini_option(text: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if !trimmed.starts_with([';', '#', '['])
                && let Some((lhs, rhs)) = trimmed.split_once('=')
                && lhs.trim().eq_ignore_ascii_case(key)
            {
                found = true;
                let comment = rhs
                    .find([';', '#'])
                    .map(|idx| format!(" {}", rhs[idx..].trim_end()))
                    .unwrap_or_default();
                return format!("{key} = {value}{comment}");
            }
            line.to_owned()
        })
        .collect();

    if !found {
        let line = format!("{key} = {value}");
        if let Some(first_section) = out.iter().position(|l| l.trim_start().starts_with('[')) {
            out.insert(first_section, line);
        } else {
            out.push(line);
        }
    }

    let mut joined = out.join(newline);
    if text.ends_with('\n') || !joined.is_empty() {
        joined.push_str(newline);
    }
    joined
}

/// Downloads and verifies `truekeys-0.4.4-windows.zip`, extracting its four
/// pinned members into `<root>/truekeys/`.
pub fn fetch(root: &Path) -> Result<()> {
    if cached(root) {
        return Ok(());
    }
    let target = dir(root);
    fs::create_dir_all(&target)
        .with_context(|| format!("Creating TrueKeys folder {}", target.display()))?;

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("Redline-Launcher/{VERSION}"))
        .build()
        .context("Building HTTP client for TrueKeys download")?;

    let mut response = client
        .get(URL)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .with_context(|| format!("Downloading TrueKeys v{VERSION} from {URL}"))?;

    if let Some(len) = response.content_length() {
        ensure!(
            len <= MAX_DOWNLOAD_BYTES,
            "TrueKeys archive exceeds size limit ({len} bytes)"
        );
    }

    let mut temp_zip = tempfile::NamedTempFile::new_in(&target)
        .context("Creating temporary file for TrueKeys archive")?;
    let mut downloaded = 0u64;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = response.read(&mut buf)?;
        if n == 0 {
            break;
        }
        downloaded += n as u64;
        ensure!(
            downloaded <= MAX_DOWNLOAD_BYTES,
            "TrueKeys archive exceeds size limit"
        );
        hasher.update(&buf[..n]);
        temp_zip.write_all(&buf[..n])?;
    }
    temp_zip.flush()?;

    let mut got_zip_sha = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(got_zip_sha, "{byte:02X}");
    }
    ensure!(
        got_zip_sha.eq_ignore_ascii_case(ZIP_SHA256),
        "TrueKeys v{VERSION} zip SHA-256 mismatch (expected {ZIP_SHA256}, got {got_zip_sha})"
    );

    let zip_file = File::open(temp_zip.path()).context("Reopening downloaded TrueKeys zip")?;
    let mut archive = zip::ZipArchive::new(zip_file).context("Reading TrueKeys zip archive")?;

    for (name, want_sha) in MEMBERS {
        let member_path = format!("{ZIP_DIR}/{name}");
        let mut entry = archive
            .by_name(&member_path)
            .with_context(|| format!("Missing {member_path} in TrueKeys zip"))?;
        let mut staged = tempfile::NamedTempFile::new_in(&target)
            .with_context(|| format!("Staging {name} in {}", target.display()))?;
        let mut member_hasher = Sha256::new();
        let mut out_bytes = 0u64;
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out_bytes += n as u64;
            ensure!(
                out_bytes <= MAX_DOWNLOAD_BYTES,
                "TrueKeys member {name} exceeds size limit"
            );
            member_hasher.update(&buf[..n]);
            staged.write_all(&buf[..n])?;
        }
        staged.flush()?;

        let mut got_sha = String::with_capacity(64);
        for byte in member_hasher.finalize() {
            use std::fmt::Write as _;
            let _ = write!(got_sha, "{byte:02X}");
        }
        ensure!(
            got_sha.eq_ignore_ascii_case(want_sha),
            "{name} SHA-256 mismatch (expected {want_sha}, got {got_sha})"
        );

        let dest = target.join(name);
        staged
            .persist(&dest)
            .map_err(|e| e.error)
            .with_context(|| format!("Writing verified {name} to {}", dest.display()))?;
    }

    Ok(())
}

#[cfg(windows)]
fn run_installer(root: &Path, game_dir: &Path, flag: &str) -> Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let work_dir = dir(root);
    let exe = work_dir.join("truekeys-installer.exe");
    ensure!(exe.is_file(), "TrueKeys installer missing at {}", exe.display());

    let out = std::process::Command::new(&exe)
        .arg(flag)
        .arg(game_dir)
        .current_dir(&work_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .with_context(|| format!("Running {}", exe.display()))?;

    let lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .chain(String::from_utf8_lossy(&out.stderr).lines())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();

    if !out.status.success() {
        bail!(
            "{}",
            if lines.is_empty() {
                format!("truekeys-installer exited with {}", out.status)
            } else {
                lines.join("\n")
            }
        );
    }
    Ok(lines.join("\n"))
}

#[cfg(not(windows))]
fn run_installer(_root: &Path, _game_dir: &Path, _flag: &str) -> Result<String> {
    bail!("TrueKeys installer is only supported on Windows.")
}

/// Downloads/verifies TrueKeys if needed, installs it into `game_dir`, and sets
/// `host_pad = keep` in `truekeys.ini`.
pub fn install(root: &Path, game_dir: &Path) -> Result<String> {
    ensure!(
        !game_dir.as_os_str().is_empty() && game_dir.is_dir(),
        "Set your game folder in Settings first."
    );
    fetch(root)?;
    let output = run_installer(root, game_dir, "--install")?;
    let ini_path = game_dir.join(INI);
    if ini_path.is_file() {
        let text = fs::read_to_string(&ini_path)
            .with_context(|| format!("Reading {}", ini_path.display()))?;
        let updated = set_ini_option(&text, "host_pad", "keep");
        if updated != text {
            fs::write(&ini_path, updated)
                .with_context(|| format!("Writing {}", ini_path.display()))?;
        }
    }
    Ok(if output.is_empty() {
        format!("TrueKeys v{VERSION} installed (host_pad = keep).")
    } else {
        output
    })
}

/// Uninstalls TrueKeys from `game_dir` and restores the original game files.
pub fn uninstall(root: &Path, game_dir: &Path) -> Result<String> {
    ensure!(
        !game_dir.as_os_str().is_empty() && game_dir.is_dir(),
        "Set your game folder in Settings first."
    );
    fetch(root)?;
    let output = run_installer(root, game_dir, "--uninstall")?;
    Ok(if output.is_empty() {
        format!("TrueKeys v{VERSION} uninstalled.")
    } else {
        output
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_requires_both_loaders_and_ini() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        assert!(!installed(d));
        fs::write(d.join(LOADER), b"x").unwrap();
        assert!(!installed(d));
        fs::write(d.join(LOADER_ORIGINAL), b"x").unwrap();
        assert!(!installed(d));
        fs::write(d.join(INI), b"host_pad = keep\n").unwrap();
        assert!(installed(d));
        assert!(read_host_pad_kept(d));
    }

    #[test]
    fn set_ini_option_updates_existing_and_inserts_missing() {
        let orig = "# comment\nhost_pad = ignore ; drop real pad\n[foot]\nforward = W\n";
        let updated = set_ini_option(orig, "host_pad", "keep");
        assert!(updated.contains("host_pad = keep ; drop real pad"));
        assert!(updated.contains("[foot]"));
        assert!(updated.contains("forward = W"));

        let missing = "[foot]\nforward = W\n";
        let inserted = set_ini_option(missing, "host_pad", "keep");
        assert!(inserted.starts_with("host_pad = keep\n[foot]"));

        let crlf = "host_pad = ignore\r\n[foot]\r\n";
        let kept_crlf = set_ini_option(crlf, "host_pad", "keep");
        assert_eq!(kept_crlf, "host_pad = keep\r\n[foot]\r\n");
    }

    #[test]
    fn pinned_metadata_and_sha256_lengths_are_valid() {
        assert!(URL.ends_with(&format!("{ZIP_DIR}-windows.zip")));
        assert!(PAGE.ends_with(&format!("v{VERSION}")));
        assert_eq!(ZIP_SHA256.len(), 64);
        assert!(ZIP_SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(MEMBERS.len(), 4);
        for (_, sha) in MEMBERS {
            assert_eq!(sha.len(), 64);
            assert!(sha.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn sha256_file_matches_known_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("hello.txt");
        fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
    }
}
