use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tempfile::NamedTempFile;
use zip::ZipArchive;

const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
const MAX_MEMBER: u64 = 192 * 1024 * 1024;
const NR_DLL: &str = "nvngx_dlssnr.dll";
// Only the pinned NR archive and its two known DLLs need higher limits.
const NR_ARCHIVE_SIZE: u64 = 745_405_590;
const NR_MAX_MEMBER: u64 = 276_162_560;

const OG_VODKA_PINNED_TAG: &str = "v0.8.1";
const OG_VODKA_PINNED_ZIP_SHA256: &str =
    "e12bd35aa927ef22825e6ae130b85f83de66baf06bf6e869c755f0d3662de040";
const REDLINE_SHADER_BUNDLE_URL: &str =
    "https://redline-assets.engucludualartv.workers.dev/shader-bundle-v0.8.1.zip";
const REDLINE_SHADER_BUNDLE_SHA256: &str =
    "53ebc1e0661a23d808340e7be4eed59594fd27a3eb0573e0a68eb7c3fe49c2b7";
#[cfg_attr(not(test), allow(dead_code))]
const OG_VODKA_GITHUB_API: &str = "https://api.github.com/repos/skuza-oss/vodka/releases/latest";
#[cfg_attr(not(test), allow(dead_code))]
const OG_VODKA_LATEST_PAGE: &str = "https://github.com/skuza-oss/vodka/releases/latest";
const OG_VODKA_TAG_PAGE: &str = "https://github.com/skuza-oss/vodka/releases/tag/";
const OG_VODKA_DOWNLOADS: &str = "https://github.com/skuza-oss/vodka/releases/download";
const OG_VODKA_ZIP_ASSET: &str = "vodka-win64.zip";
const OG_VODKA_SUMS_ASSET: &str = "SHA256SUMS.txt";
pub const SHADER_MANIFEST_NAME: &str = "shader-pack-manifest.json";
pub const SHADER_BUNDLE_MANIFEST_NAME: &str = "redline-shader-bundle.json";
pub const SHADER_BUNDLE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShaderBundleManifest {
    pub schema_version: u32,
    pub bundle_id: String,
    pub version: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShaderManifest {
    pub tag: String,
    pub archive_sha256: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderSyncOutcome {
    UpToDate {
        tag: String,
        count: usize,
    },
    Updated {
        previous_tag: Option<String>,
        tag: String,
        count: usize,
        removed: usize,
    },
}

#[derive(Deserialize)]
struct OgRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<OgAsset>,
}

#[derive(Deserialize)]
struct OgAsset {
    name: String,
    browser_download_url: String,
}

struct Member {
    name: &'static str,
    in_archive: &'static str,
    sha256: &'static str,
}

impl Member {
    fn size_limit(&self) -> u64 {
        if self.name == NR_DLL {
            NR_MAX_MEMBER
        } else {
            MAX_MEMBER
        }
    }

    const fn new(name: &'static str, in_archive: &'static str, sha256: &'static str) -> Self {
        Self {
            name,
            in_archive,
            sha256,
        }
    }
}

enum Source {
    Archive {
        url: &'static str,
        pin: Option<&'static str>,
    },
    Files {
        base: &'static str,
    },
    /// The replacement shaders of upstream VODKA's newest release (`sync_latest_shaders`).
    LatestOgVodkaShaders,
    /// `vodka-nr-win64.zip` of this fork's release (`install_nr`).
    RdnaNr,
}

struct Package {
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    folder: &'static str,
    source: Source,
    members: &'static [Member],
}

impl Package {
    fn is_nr(&self) -> bool {
        matches!(self.id, "dlss-nr" | "dlss-nr-compat")
    }

    fn download_limit(&self) -> u64 {
        if self.is_nr() {
            NR_ARCHIVE_SIZE
        } else {
            MAX_DOWNLOAD
        }
    }
}

const PACKAGES: &[Package] = &[
    Package {
        id: "nr",
        title: "Redline neural rendering",
        detail: "AMD neural rendering library (vodka_nr.dll in the nr folder) from Redline's release, with the model extractor. The model comes from your own nvngx_dlssnr.dll.",
        folder: "nr",
        source: Source::RdnaNr,
        members: &[],
    },
    Package {
        id: "shaders",
        title: "Replacement shaders",
        detail: "Verified Redline shader bundle (shader-bundle.zip or redline-shader-bundle.json) installed automatically into shader-replace/ with SHA-256 verification.",
        folder: "shader-replace",
        source: Source::LatestOgVodkaShaders,
        members: include!(concat!(env!("OUT_DIR"), "/shader_pack.rs")),
    },
    Package {
        id: "agility",
        title: "Direct3D 12 Agility SDK 1.620.2",
        detail: "Microsoft’s Direct3D 12 runtime.",
        folder: "D3D12",
        source: Source::Archive {
            url: "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg",
            pin: None,
        },
        members: &[
            Member::new(
                "D3D12Core.dll",
                "build/native/bin/x64/D3D12Core.dll",
                "70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "c30b054818f141f016901bbb6260069bed3bdb0ee30bbad52f389258ec1a50af",
            ),
        ],
    },
    Package {
        id: "sdl",
        title: "SDL3 3.4.20",
        detail: "Window and controller support.",
        folder: "",
        source: Source::Archive {
            url: "https://github.com/libsdl-org/SDL/releases/download/release-3.4.20/SDL3-3.4.20-win32-x64.zip",
            pin: None,
        },
        members: &[
            Member::new(
                "SDL3.dll",
                "SDL3.dll",
                "66844F10251CC1C10619ED5D8E4E3224F564900EE6D69BA87D63DE782ADDAE40",
            ),
            Member::new(
                "sdl3-license.txt",
                "LICENSE.txt",
                "1c040b8271b37e5076359f8fd54240e371114112924d2df81ef87c7d6a1dfdfd",
            ),
        ],
    },
    Package {
        id: "dlss",
        title: "NVIDIA DLSS 310.9.16",
        detail: "DLSS upscaling for GeForce RTX.",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689/lib/Windows_x86_64/rel",
        },
        members: &[Member::new(
            "nvngx_dlss.dll",
            "",
            "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
        )],
    },
    Package {
        id: "dlss-rr",
        title: "NVIDIA DLSS Ray Reconstruction 310.9.16",
        detail: "Reduces noise in reflections and lighting on RTX cards.",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689/lib/Windows_x86_64/rel",
        },
        members: &[Member::new(
            "nvngx_dlssd.dll",
            "",
            "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
        )],
    },
    Package {
        id: "dlss-latewarp",
        title: "NVIDIA Reflex 2 Frame Warp 310.7",
        detail: "Reduces camera input latency on RTX cards (optional).",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7",
        },
        members: &[Member::new(
            "nvngx_latewarp.dll",
            "",
            "4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2",
        )],
    },
    Package {
        id: "dlss-int8",
        title: "DLSS INT8 Accelerator 0.4.3-bugfix2",
        detail: "Speeds up DLSS on RTX 20 and 30 series cards.",
        folder: "dlss-int8",
        source: Source::Archive {
            url: "https://github.com/sdli1995/dlssg_for_sm86/releases/download/0.4.3-bugfix2/dlssg-release-0.4.3-bugfix2-x64.zip",
            pin: Some("032735c063d372d52961ca4583d449fa2f800be74d5d6373da3ee9b574bc0860"),
        },
        members: &[
            // Use a private name so Windows only loads the DLL when VODKA requests it.
            Member::new(
                "dlssg_sm86.dll",
                "version.dll",
                "898190fe1521027cd6b3a2a881a2558a993be7dbf9c94ec90c6128e36f634a56",
            ),
            Member::new(
                "dlssg_sm86/backend/sm86_backend.dll",
                "dlssg_sm86/backend/sm86_backend.dll",
                "2e73ff16db16cf75bd9aecfdbe918520c112db4595572602bab0be311e472fdb",
            ),
            Member::new(
                "dlssg_sm86/kernels/fg_kernels.dll",
                "dlssg_sm86/kernels/fg_kernels.dll",
                "1b98a185873edefbfac0fbc2874b1da85289b84c963d340f87c7cc5e7eaff7b3",
            ),
            Member::new(
                "dlssg_sm86/runtime/nvngx_dlssg.dll",
                "dlssg_sm86/runtime/nvngx_dlssg.dll",
                "cadee1aa6db3907babdc3285da2aebc4553d92b89c38ba3eae8abd8bba1bea72",
            ),
            Member::new(
                "dlssg_sm86/sr/nvngx_dlss.dll",
                "dlssg_sm86/sr/nvngx_dlss.dll",
                "858ccff96360c3098db9264cd6f13d04a027e09b6ce7ad5bbc297570e824b4f2",
            ),
            Member::new(
                "dlssg_sm86/sr/sr_kernels.dll",
                "dlssg_sm86/sr/sr_kernels.dll",
                "da77fb2ee39137145545511b68a179c85942b32615ddc615dcc4807a9c48801c",
            ),
            Member::new(
                "dlssg_sm86/rr/nvngx_dlssd.dll",
                "dlssg_sm86/rr/nvngx_dlssd.dll",
                "8be37e0da7a04852a84e45315f7d231ca59a3c3c71f6b4ea9680e883966b3cbf",
            ),
            Member::new(
                "dlssg_sm86/rr/rr_kernels.dll",
                "dlssg_sm86/rr/rr_kernels.dll",
                "66450c1e516c8341323adb95eb4b872b8165ee6bec0edc0c7919368c94d4cc7a",
            ),
            Member::new(
                "THIRD_PARTY_NOTICES.txt",
                "THIRD_PARTY_NOTICES.txt",
                "4963071aad4988b4b2323a35eb36ae0fbb23faba3d50be03cf0d85313f5206b9",
            ),
        ],
    },
    Package {
        id: "fsr",
        title: "AMD FidelityFX 2.4.0",
        detail: "FSR upscaling and 2× frame generation.",
        folder: "fsr",
        source: Source::Files {
            base: "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin",
        },
        members: &[
            Member::new(
                "amd_fidelityfx_loader_dx12.dll",
                "",
                "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
            ),
            Member::new(
                "amd_fidelityfx_upscaler_dx12.dll",
                "",
                "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
            ),
            Member::new(
                "amd_fidelityfx_framegeneration_dx12.dll",
                "",
                "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
            ),
        ],
    },
    Package {
        id: "xess",
        title: "Intel XeSS 3.0.2",
        detail: "XeSS upscaling and frame generation (2×–4×; 3×/4× on NVIDIA and AMD by an in-memory unlock of this version).",
        folder: "xess",
        source: Source::Archive {
            url: "https://github.com/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip",
            pin: Some("88b8a373f30e33f3558a77a93e634f11b8132fc3047ea1a8edeead32b8471990"),
        },
        members: &[
            Member::new(
                "libxess.dll",
                "bin/libxess.dll",
                "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7",
            ),
            Member::new(
                "libxess_fg.dll",
                "bin/libxess_fg.dll",
                "ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27",
            ),
            Member::new(
                "libxell.dll",
                "bin/libxell.dll",
                "d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df",
            ),
        ],
    },
    Package {
        id: "streamline",
        title: "NVIDIA Streamline 2.14.16",
        detail: "DLSS frame generation and NVIDIA Reflex.",
        folder: "streamline",
        source: Source::Archive {
            url: "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip",
            pin: Some("32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b"),
        },
        // Member pins come from the archive verified against the release pin above.
        members: &[
            Member::new(
                "sl.interposer.dll",
                "bin/x64/sl.interposer.dll",
                "b1d7395aebd7b9722841d64dcf7433680020b6a8e421f851c16d5ba0c2182edf",
            ),
            Member::new(
                "sl.common.dll",
                "bin/x64/sl.common.dll",
                "38eea3b4209afc455636ea372b5933d65fcc13becec6c84d101dcfc4d8648f75",
            ),
            Member::new(
                "sl.dlss_g.dll",
                "bin/x64/sl.dlss_g.dll",
                "3ed9538df724993bea8a050195a6a78b9c8c8a566d5b05ade477aab3c390e90f",
            ),
            Member::new(
                "sl.reflex.dll",
                "bin/x64/sl.reflex.dll",
                "443577e869352436ff7ec8f4d9c90418d3e95368436ce219261e0f4f07a38122",
            ),
            Member::new(
                "sl.pcl.dll",
                "bin/x64/sl.pcl.dll",
                "5698c38e722318681f215c9fe68e45b9bedd51378acc699d8eee26e961e57770",
            ),
            Member::new(
                "nvngx_dlssg.dll",
                "bin/x64/nvngx_dlssg.dll",
                "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7",
            ),
        ],
    },
    Package {
        id: "mfg",
        title: "Universal MFG-Unlocker 1.7.3",
        detail: "Enables DLSS frame generation on RTX 20, 30 and 40 series cards.",
        folder: "mfg",
        source: Source::Archive {
            url: "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip",
            pin: Some("004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222"),
        },
        members: &[Member::new(
            "MFGUnlocker.dll",
            "MFGUnlocker.dll",
            "ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c",
        )],
    },
];

#[derive(Clone, Copy, PartialEq, Serialize)]
enum State {
    Verified,
    Installed,
    Missing,
}

impl State {
    fn needs_explicit_install(self) -> bool {
        self != State::Verified
    }

    fn needs_bulk_install(self) -> bool {
        self == State::Missing
    }
}

#[derive(Serialize)]
pub struct Status {
    id: &'static str,
    title: String,
    detail: &'static str,
    folder: &'static str,
    status: State,
    missing: Vec<String>,
    mismatched: Vec<String>,
}

impl Status {
    fn needs_file(&self, member: &Member, automatic: bool) -> bool {
        self.missing.iter().any(|name| name == member.name)
            || (!automatic && self.mismatched.iter().any(|name| name == member.name))
    }

    pub(crate) fn verification(&self) -> String {
        let state = match self.status {
            State::Verified => "verified",
            State::Missing => "missing",
            State::Installed => "unverified",
        };
        let mut summary = format!("{}: {state}", self.id);
        if !self.missing.is_empty() {
            summary.push_str(&format!(" (missing: {})", self.missing.join(", ")));
        }
        if !self.mismatched.is_empty() {
            summary.push_str(&format!(
                " (hash mismatch or unreadable: {})",
                self.mismatched.join(", ")
            ));
        }
        summary
    }
}

#[derive(Clone, Serialize)]
struct Progress<'a> {
    id: &'static str,
    message: &'a str,
    bytes: u64,
    total: Option<u64>,
}

fn progress(app: &AppHandle, package: &Package, message: &str, bytes: u64, total: Option<u64>) {
    let _ = app.emit(
        "runtime-progress",
        Progress {
            id: package.id,
            message,
            bytes,
            total,
        },
    );
}

fn hash(source: impl Read, limit: u64) -> Result<String> {
    let mut hash = Sha256::new();
    let bytes = std::io::copy(&mut source.take(limit + 1), &mut hash)?;
    ensure!(bytes <= limit, "File exceeds the download limit");
    Ok(format!("{:x}", hash.finalize()))
}

fn verify(actual: &str, expected: &str, file: &str) -> Result<()> {
    ensure!(
        actual.eq_ignore_ascii_case(expected),
        "SHA-256 mismatch for {file}. Expected {expected}, received {actual}"
    );
    Ok(())
}

fn status(root: &Path, package: &Package) -> Status {
    let dir = root.join(package.folder);
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    let mut title = package.title.to_owned();
    // The synced pack is checked against its own manifest, so a newer
    // upstream release is never called damaged.
    if matches!(package.source, Source::LatestOgVodkaShaders)
        && let Some(manifest) = read_shader_manifest(root)
    {
        title = format!("Replacement shaders ({})", manifest.tag);
        for (name, expected) in &manifest.files {
            let file = dir.join(name);
            if !file.is_file() {
                missing.push(name.clone());
            } else if !File::open(file)
                .ok()
                .and_then(|file| hash(file, MAX_MEMBER).ok())
                .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
            {
                mismatched.push(name.clone());
            }
        }
    } else if matches!(package.source, Source::RdnaNr) {
        let library = dir.join(crate::nr::LIBRARY);
        if !library.is_file() {
            missing.push(crate::nr::LIBRARY.to_owned());
        } else if crate::nr::library_abi(&library) != Some(crate::nr::ABI) {
            // Made for another core: "update the NR package".
            mismatched.push(crate::nr::LIBRARY.to_owned());
        }
        if !dir.join(crate::nr::EXTRACTOR).is_file() {
            missing.push(crate::nr::EXTRACTOR.to_owned());
        }
    } else {
        for member in package.members {
            let file = dir.join(member.name);
            if !file.is_file() {
                missing.push(member.name.to_owned());
            } else if !File::open(file)
                .ok()
                .and_then(|file| hash(file, member.size_limit()).ok())
                .is_some_and(|actual| actual.eq_ignore_ascii_case(member.sha256))
            {
                mismatched.push(member.name.to_owned());
            }
        }
    }
    let status = if !missing.is_empty() {
        State::Missing
    } else if !mismatched.is_empty() {
        State::Installed
    } else {
        State::Verified
    };
    Status {
        id: package.id,
        title,
        detail: package.detail,
        folder: package.folder,
        status,
        missing,
        mismatched,
    }
}

pub fn list(root: Option<&Path>) -> Vec<Status> {
    PACKAGES
        .iter()
        .filter(|p| crate::platform::runtime_allowed(p.id))
        .map(|package| {
            if let Some(root) = root {
                status(root, package)
            } else {
                Status {
                    id: package.id,
                    title: package.title.to_owned(),
                    detail: package.detail,
                    folder: package.folder,
                    status: State::Missing,
                    missing: if matches!(package.source, Source::RdnaNr) {
                        vec![
                            crate::nr::LIBRARY.to_owned(),
                            crate::nr::EXTRACTOR.to_owned(),
                        ]
                    } else {
                        package
                            .members
                            .iter()
                            .map(|file| file.name.to_owned())
                            .collect()
                    },
                    mismatched: Vec::new(),
                }
            }
        })
        .collect()
}

// reqwest's outer display often contains only the URL. Classify the causes
// without sending network details or URL parameters to the UI (#819).
fn transfer_problem(error: &(dyn std::error::Error + 'static)) -> String {
    let mut cause = Some(error);
    let mut connection = false;
    while let Some(err) = cause {
        if let Some(request) = err.downcast_ref::<reqwest::Error>() {
            if let Some(code) = request.status() {
                return format!("HTTP error {}.", code.as_u16());
            }
            if request.is_timeout() {
                return "Connection timed out.".into();
            }
            connection |= request.is_connect();
        } else {
            let text = err.to_string().to_ascii_lowercase();
            if text.contains("certificate") || text.contains("unknownissuer") {
                return "Certificate verification failed.".into();
            }
            if text.contains("dns") || text.contains("failed to lookup address") {
                return "DNS lookup failed.".into();
            }
            if err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
            {
                return "Connection timed out.".into();
            }
        }
        cause = err.source();
    }
    if connection {
        "Connection failed."
    } else {
        "Network request failed."
    }
    .into()
}

#[derive(Debug)]
pub(crate) struct InstallCancelled;

impl std::fmt::Display for InstallCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Runtime installation canceled")
    }
}

impl std::error::Error for InstallCancelled {}

// One lease spans the webview's per-package IPC calls, including verification
// between downloads. A new batch invalidates any outstanding older lease.
#[derive(Clone)]
pub(crate) struct InstallBatch {
    pub(crate) automatic: bool,
    deadline: Instant,
    cancel: tokio_util::sync::CancellationToken,
}

impl InstallBatch {
    pub(crate) fn new(automatic: bool) -> Self {
        Self {
            automatic,
            deadline: Instant::now() + Duration::from_secs(if automatic { 300 } else { 900 }),
            cancel: Default::default(),
        }
    }

    pub(crate) fn cancel(&self) {
        self.cancel.cancel();
    }

    pub(crate) fn remaining(&self) -> Result<Duration> {
        ensure!(!self.cancel.is_cancelled(), InstallCancelled);
        let left = self.deadline.saturating_duration_since(Instant::now());
        ensure!(!left.is_zero(), "Connection timed out.");
        Ok(left)
    }
}

fn download(
    report: impl Fn(&str, u64, Option<u64>),
    client: &Client,
    package: &Package,
    dir: &Path,
    url: &str,
    name: &str,
    batch: &InstallBatch,
) -> Result<NamedTempFile> {
    let problem = |error: &reqwest::Error| {
        anyhow::anyhow!(
            "Could not download {}. {}",
            package.title,
            transfer_problem(error)
        )
    };
    // Cancel even a stalled connection/read. Dropping the future also drops its
    // temporary file. Disk work runs on the existing blocking installer thread.
    let transfer = async {
        let request = client.get(url).timeout(batch.remaining()?);
        let mut response = request
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| problem(&error))?;
        let total = response.content_length();
        let limit = package.download_limit();
        ensure!(
            total.is_none_or(|bytes| bytes <= limit),
            "{name} exceeds the download size limit"
        );
        let mut file = NamedTempFile::new_in(dir)?;
        let mut bytes = 0;
        let mut last = Instant::now();
        report(name, 0, total);
        while let Some(chunk) = response.chunk().await.map_err(|error| problem(&error))? {
            batch.remaining()?;
            bytes += chunk.len() as u64;
            ensure!(bytes <= limit, "{name} exceeds the download size limit");
            file.write_all(&chunk)?;
            if last.elapsed() >= Duration::from_millis(100) {
                report(name, bytes, total);
                last = Instant::now();
            }
        }
        report(name, bytes, total);
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    };
    tauri::async_runtime::block_on(batch.cancel.run_until_cancelled(transfer))
        .context(InstallCancelled)?
}

fn stage(mut source: impl Read, parent: &Path, member: &Member) -> Result<NamedTempFile> {
    // Stage on the runtime filesystem so persisting into a subdirectory is atomic.
    let mut output = NamedTempFile::new_in(parent)?;
    let limit = member.size_limit();
    let bytes = std::io::copy(&mut source.by_ref().take(limit + 1), &mut output)?;
    ensure!(
        bytes <= limit,
        "{} exceeds the file size limit",
        member.name
    );
    output.seek(SeekFrom::Start(0))?;
    verify(&hash(&mut output, limit)?, member.sha256, member.name)?;
    output.as_file().sync_all()?;
    Ok(output)
}

type Staged<'a> = Vec<(&'a Member, NamedTempFile)>;

fn extract<'a>(
    mut archive: impl Read + Seek,
    parent: &Path,
    package: &'a Package,
    missing: Option<&[String]>,
) -> Result<Staged<'a>> {
    if let Source::Archive { pin: Some(pin), .. } = package.source {
        verify(
            &hash(&mut archive, package.download_limit())?,
            pin,
            "the runtime archive",
        )?;
        archive.seek(SeekFrom::Start(0))?;
    }
    let mut archive = ZipArchive::new(archive).context("Opening the runtime archive")?;
    package
        .members
        .iter()
        .filter(|member| missing.is_none_or(|names| names.iter().any(|name| name == member.name)))
        .map(|member| {
            let entry = archive
                .by_name(member.in_archive)
                .with_context(|| format!("Finding {} in the runtime archive", member.in_archive))?;
            Ok((member, stage(entry, parent, member)?))
        })
        .collect()
}

struct InstalledFile {
    destination: PathBuf,
    backup: Option<tempfile::TempPath>,
}

impl InstalledFile {
    fn rollback(self) -> Result<()> {
        let path = self.destination;
        if let Some(mut backup) = self.backup {
            // If a newly installed DLL is already locked, leave the original
            // recoverable and report its location rather than dropping it.
            backup.disable_cleanup(true);
            fs::rename(&backup, &path)
                .with_context(|| format!("Restoring {} from {}", path.display(), backup.display()))
        } else {
            fs::remove_file(&path).with_context(|| format!("Removing {}", path.display()))
        }
    }
}

fn install_member(
    destination: &Path,
    file: NamedTempFile,
    automatic: bool,
    journal: &mut Vec<InstalledFile>,
) -> Result<()> {
    let parent = destination.parent().context("Missing runtime directory")?;
    fs::create_dir_all(parent)?;
    // Even a manual repair can race with a file arriving during the download.
    let backup = match file.persist_noclobber(destination) {
        Ok(_) => None,
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            if automatic {
                return Ok(());
            }
            let metadata = fs::symlink_metadata(destination)?;
            ensure!(metadata.is_file(), "Expected a regular file");
            #[cfg(windows)]
            ensure!(
                !metadata.permissions().readonly(),
                "Runtime file is read-only"
            );
            // Keep the old DLL in place until replacement. A hard link would
            // share the DLL's Windows delete lock and could strand the backup.
            let backup = NamedTempFile::new_in(parent)?.into_temp_path();
            fs::copy(destination, &backup)?;
            e.file.persist(destination)?;
            Some(backup)
        }
        Err(e) => return Err(e.error.into()),
    };
    journal.push(InstalledFile {
        destination: destination.to_owned(),
        backup,
    });
    Ok(())
}

fn guarded_commit(dir: &Path, staged: Staged<'_>, batch: Option<&InstallBatch>) -> Result<()> {
    // Block shutdown only while replacing files and restoring or retiring backups.
    let _transaction = crate::updater::begin_file_transaction()?;
    commit(dir, staged, batch)
}

fn commit(dir: &Path, staged: Staged<'_>, batch: Option<&InstallBatch>) -> Result<()> {
    // Check cancellation/deadline once before committing any file so a batch
    // cannot stop midway through a multi-DLL package (e.g. Streamline) and
    // leave a presence marker on disk without its companion DLLs.
    if let Some(batch) = batch {
        batch.remaining()?;
    }
    let automatic = batch.is_some_and(|batch| batch.automatic);
    let mut journal = Vec::with_capacity(staged.len());
    for (member, file) in staged {
        let destination = dir.join(member.name);
        if let Err(error) = install_member(&destination, file, automatic, &mut journal) {
            let mut error = error.context(format!("Installing {}", destination.display()));
            for installed in journal.into_iter().rev() {
                if let Err(failure) = installed.rollback() {
                    error = error.context(format!("Rollback failed: {failure:#}"));
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

fn lookup(id: &str) -> Result<&'static Package> {
    PACKAGES
        .iter()
        .find(|package| package.id == id && crate::platform::runtime_allowed(id))
        .context("Unknown runtime package")
}

// IPC accepts package IDs only. Resolve the existing directory again here,
// including junctions, instead of trusting a path assembled by the webview.
fn component_dir(root: &Path, id: Option<&str>) -> Result<PathBuf> {
    let Some(id) = id else {
        return Ok(root.to_owned());
    };
    let target = root.join(lookup(id)?.folder);
    if !target.try_exists()? {
        return Ok(root.to_owned());
    }
    ensure!(
        target.is_dir() && target.canonicalize()?.starts_with(root.canonicalize()?),
        "Component folder is outside the installation"
    );
    Ok(target)
}

#[tauri::command]
pub(crate) fn open_runtime_folder(larp_exe: PathBuf, id: Option<String>) -> crate::Reply<()> {
    crate::reply((|| {
        crate::platform::validate_runtime(&larp_exe)?;
        let root = crate::process::runtime_dir(&larp_exe)?;
        ensure!(root.is_absolute(), "Select an absolute installation path");
        crate::platform::open(component_dir(&root, id.as_deref())?.as_os_str())
    })())
}

// Keep the two NR directories distinct even if one is a junction to the
// other. Deny directory renames but allow staging and renaming files inside.
fn prepare_dir(root: &Path, package: &Package) -> Result<(PathBuf, Option<File>)> {
    let dir = root.join(package.folder);
    fs::create_dir_all(&dir)?;
    #[cfg(windows)]
    if package.is_nr() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let guard = File::options()
            .read(true)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(&dir)?;
        let meta = guard.metadata()?;
        ensure!(
            meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
            "Cannot install Neural Rendering into a linked directory"
        );
        // Also reject a link in the opposite direction, from the other
        // package to this otherwise ordinary directory.
        let other = root.join(if package.id == "dlss-nr" {
            "dlss-nr-compat"
        } else {
            "dlss"
        });
        ensure!(
            !other.try_exists()? || !same_file::is_same_file(&dir, other)?,
            "Neural Rendering requires separate runtime directories"
        );
        return Ok((dir, Some(guard)));
    }
    Ok((dir, None))
}

fn install_one(
    app: &AppHandle,
    client: &Client,
    root: &Path,
    package: &Package,
    current: &Status,
    batch: &InstallBatch,
) -> Result<()> {
    if matches!(package.source, Source::LatestOgVodkaShaders) {
        batch.remaining()?;
        sync_latest_shaders(
            root,
            |message, bytes, total| {
                progress(app, package, message, bytes, total);
            },
            || batch.remaining().map(|_| ()),
        )?;
        return Ok(());
    }
    if matches!(package.source, Source::RdnaNr) {
        batch.remaining()?;
        return install_nr(root, |message, bytes, total| {
            progress(app, package, message, bytes, total);
        });
    }
    let (dir, _guard) = prepare_dir(root, package)?;
    let report = |message: &str, bytes, total| progress(app, package, message, bytes, total);
    let missing = batch.automatic.then_some(current.missing.as_slice());
    let staged = match package.source {
        Source::Archive { url, .. } => {
            let file = download(
                report,
                client,
                package,
                &dir,
                url,
                if package.is_nr() {
                    "Downloading…"
                } else {
                    "Downloading official archive"
                },
                batch,
            )?;
            progress(app, package, "Verifying archive files", 0, None);
            extract(file, &dir, package, missing)?
        }
        Source::Files { base } => {
            let mut staged = Vec::new();
            for member in package
                .members
                .iter()
                .filter(|member| current.needs_file(member, batch.automatic))
            {
                let file = download(
                    report,
                    client,
                    package,
                    &dir,
                    &format!("{base}/{}", member.name),
                    member.name,
                    batch,
                )?;
                staged.push((member, stage(file, &dir, member)?));
            }
            staged
        }
        Source::LatestOgVodkaShaders | Source::RdnaNr => unreachable!("handled above"),
    };
    progress(app, package, "Installing verified files", 0, None);
    guarded_commit(&dir, staged, Some(batch))
}

// vodka-rdna: "install all" takes VODKA's shaders and what an AMD card uses. NVIDIA's DLSS,
// Streamline and MFG-Unlocker, and Intel's XeSS, stay single installs.
fn bulk_packages() -> impl Iterator<Item = &'static Package> {
    PACKAGES.iter().filter(|p| {
        matches!(p.id, "shaders" | "agility" | "sdl" | "fsr")
            && crate::platform::runtime_allowed(p.id)
    })
}

pub fn install(app: &AppHandle, root: &Path, id: Option<&str>, batch: &InstallBatch) -> Result<()> {
    let automatic = batch.automatic;
    batch.remaining()?;
    let client = Client::builder()
        .https_only(true)
        // Play waits for the DLL writer to release the install lock. These limit
        // connecting and each stalled read; `deadline` bounds the whole transfer.
        .connect_timeout(Duration::from_secs(if automatic { 5 } else { 15 }))
        .read_timeout(Duration::from_secs(if automatic { 45 } else { 900 }))
        .user_agent(format!(
            "Redline-Launcher/{}",
            crate::updater::CURRENT_VERSION
        ))
        .build()?;
    if let Some(id) = id {
        let package = lookup(id)?;
        let current = status(root, package);
        let needed = if matches!(package.source, Source::LatestOgVodkaShaders) {
            !automatic || current.status != State::Verified || read_shader_manifest(root).is_none()
        } else if automatic {
            current.status.needs_bulk_install()
        } else {
            current.status.needs_explicit_install()
        };
        if needed {
            install_one(app, &client, root, package, &current, batch)?;
        }
        return Ok(());
    }
    let mut errors = Vec::new();
    for package in bulk_packages() {
        let current = status(root, package);
        let needed = if matches!(package.source, Source::LatestOgVodkaShaders) {
            current.status != State::Verified || read_shader_manifest(root).is_none()
        } else {
            current.status.needs_bulk_install()
        };
        if needed && let Err(error) = install_one(app, &client, root, package, &current, batch) {
            if error.is::<InstallCancelled>() {
                return Err(error);
            }
            errors.push(format!("{}: {error:#}", package.title));
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

pub fn import(app: &AppHandle, root: &Path, id: &str, files: &[PathBuf]) -> Result<()> {
    let package = lookup(id)?;
    ensure!(!files.is_empty(), "Choose at least one runtime file");
    let (dir, _guard) = prepare_dir(root, package)?;
    let mut staged = Vec::new();
    for file in files {
        let display = file
            .file_name()
            .context("Missing file name")?
            .to_string_lossy();
        progress(app, package, &format!("Verifying {display}"), 0, None);
        let mut source = File::open(file).with_context(|| format!("Opening {}", file.display()))?;
        if matches!(package.source, Source::RdnaNr) {
            let _transaction = crate::updater::begin_file_transaction()?;
            extract_nr(source, root, None)?;
            continue;
        }
        if matches!(package.source, Source::LatestOgVodkaShaders) {
            let lower = display.to_ascii_lowercase();
            ensure!(
                lower.ends_with(".zip") || lower == SHADER_BUNDLE_MANIFEST_NAME,
                "Geçersiz dosya seçildi ({display}). Redline shader bundle (.zip), shader paketi (.zip) veya redline-shader-bundle.json seçin. (Choose a shader bundle .zip or redline-shader-bundle.json.)"
            );
            let previous = read_shader_manifest(root);
            let (tag, archive_sha, extracted) = if lower == SHADER_BUNDLE_MANIFEST_NAME {
                let bundle_dir = file.parent().unwrap_or(Path::new("."));
                let (manifest, staged) = extract_shader_bundle_dir(bundle_dir, file, &dir)?;
                (manifest.version, format!("bundle:{}", manifest.bundle_id), staged)
            } else {
                let (bundle_tag, archive_sha, staged) = extract_shader_bundle_or_og_zip(source, &dir, None)?;
                (bundle_tag.unwrap_or_else(|| format!("imported:{display}")), archive_sha, staged)
            };
            let _transaction = crate::updater::begin_file_transaction()?;
            install_extracted_shaders(
                root,
                &dir,
                tag,
                archive_sha,
                extracted,
                previous.as_ref(),
            )?;
            continue;
        }
        let actual = hash(&mut source, package.download_limit())?;
        source.seek(SeekFrom::Start(0))?;
        if let Some(member) = package
            .members
            .iter()
            .find(|member| actual.eq_ignore_ascii_case(member.sha256))
        {
            staged.push((member, stage(source, &dir, member)?));
        } else if matches!(package.source, Source::Archive { .. }) {
            staged.extend(extract(source, &dir, package, None).with_context(|| {
                format!(
                    "{} is not a verified file or archive for {}",
                    display, package.title
                )
            })?);
        } else {
            bail!(
                "SHA-256 mismatch: {display} does not match a file for {}",
                package.title
            );
        }
    }
    guarded_commit(&dir, staged, None)
}

pub fn read_shader_manifest(root: &Path) -> Option<ShaderManifest> {
    let text = fs::read_to_string(root.join(SHADER_MANIFEST_NAME)).ok()?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let manifest: ShaderManifest = serde_json::from_str(trimmed).ok()?;
    (!manifest.tag.trim().is_empty() && !manifest.files.is_empty()).then_some(manifest)
}

fn write_shader_manifest(root: &Path, manifest: &ShaderManifest) -> Result<()> {
    let json = serde_json::to_string_pretty(manifest)?;
    let mut temp = NamedTempFile::new_in(root)?;
    temp.write_all(json.as_bytes())?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(root.join(SHADER_MANIFEST_NAME))
        .context("Saving shader-pack-manifest.json")?;
    Ok(())
}

pub fn has_local_shaders(dir: &Path) -> bool {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .any(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dxil"))
        })
}

fn allowed_shader_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    if host.contains('@') || host.contains(':') {
        return false;
    }
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "codeload.github.com"
    )
}

fn parse_checksum(contents: &str, filename: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next().unwrap_or("").trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name.eq_ignore_ascii_case(filename)
                || Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(filename)))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn valid_shader_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn validate_bundle_manifest(manifest: &ShaderBundleManifest) -> Result<()> {
    ensure!(
        manifest.schema_version == SHADER_BUNDLE_SCHEMA_VERSION,
        "Desteklenmeyen shader bundle sürümü (schemaVersion={}, beklenen={}). Redline'ı veya shader bundle'ı güncelleyin. (Unsupported shader bundle schemaVersion={}.)",
        manifest.schema_version,
        SHADER_BUNDLE_SCHEMA_VERSION,
        manifest.schema_version
    );
    ensure!(
        !manifest.bundle_id.trim().is_empty(),
        "Shader bundle manifest eksik: bundleId boş."
    );
    ensure!(
        !manifest.version.trim().is_empty(),
        "Shader bundle manifest eksik: version boş."
    );
    ensure!(
        !manifest.files.is_empty(),
        "Shader bundle manifest içinde hiç dosya tanımlı değil."
    );
    let mut has_dxil = false;
    for (name, sha) in &manifest.files {
        ensure!(
            valid_shader_filename(name),
            "Shader bundle içinde geçersiz dosya adı: '{name}'."
        );
        ensure!(
            sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "Shader bundle içinde '{name}' için geçersiz SHA-256 değeri."
        );
        if name.to_ascii_lowercase().ends_with(".dxil") {
            has_dxil = true;
        }
    }
    ensure!(
        has_dxil,
        "Shader bundle içinde hiç .dxil shader dosyası yok."
    );
    Ok(())
}

fn read_shader_bundle_manifest(path: &Path) -> Result<ShaderBundleManifest> {
    let text = fs::read_to_string(path).with_context(|| {
        format!("Shader bundle manifest okunamadı: '{}'", path.display())
    })?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let manifest: ShaderBundleManifest = serde_json::from_str(trimmed).with_context(|| {
        format!("Shader bundle manifest bozuk (geçersiz JSON): '{}'", path.display())
    })?;
    validate_bundle_manifest(&manifest)?;
    Ok(manifest)
}

fn format_bundle_verification_error(missing: &[String], mismatched: &[String], source_label: &str) -> anyhow::Error {
    let mut parts = Vec::new();
    if !missing.is_empty() {
        let preview = missing.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
        parts.push(format!("{} eksik ({preview})", missing.len()));
    }
    if !mismatched.is_empty() {
        let preview = mismatched.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
        parts.push(format!("{} bozuk/SHA-256 uyumsuz ({preview})", mismatched.len()));
    }
    anyhow!(
        "Shader bundle doğrulaması başarısız ({source_label}): {}. Kurulum iptal edildi, mevcut dosyalarınız korunmuştur. (Shader bundle verification failed; existing files were kept intact.)",
        parts.join("; ")
    )
}

fn check_bundle_overwrite_guard(
    root: &Path,
    dir: &Path,
    incoming_version: &str,
    incoming_archive_sha: &str,
    previous: Option<&ShaderManifest>,
    force: bool,
) -> Result<bool> {
    let Some(prev) = previous else {
        return Ok(true);
    };
    if !manifest_files_verified(dir, prev) {
        return Ok(true);
    }
    if prev.tag == incoming_version && prev.archive_sha256.eq_ignore_ascii_case(incoming_archive_sha) {
        return Ok(false);
    }
    if !force && prev.tag != incoming_version {
        bail!(
            "Mevcut shader-replace/ klasörü '{}' sürümüyle doğrulanmış durumda; '{}' paketinin otomatik olarak üzerine yazılması engellendi. Sürüm değiştirmek için Launcher > Sistem > İçe Aktar ile bilinçli olarak yükleyin. (Refusing uncontrolled overwrite of verified '{}' with '{}' in '{}'.)",
            prev.tag,
            incoming_version,
            prev.tag,
            incoming_version,
            root.display()
        );
    }
    Ok(true)
}

fn find_local_shader_bundle(root: &Path) -> Option<PathBuf> {
    let direct_zip = root.join("shader-bundle.zip");
    if direct_zip.is_file() {
        return Some(direct_zip);
    }
    let bundles_dir = root.join("shader-bundles");
    if bundles_dir.is_dir() {
        let mut zips: Vec<PathBuf> = fs::read_dir(&bundles_dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
            .collect();
        zips.sort();
        if let Some(latest) = zips.pop() {
            return Some(latest);
        }
    }
    let direct_manifest = root.join(SHADER_BUNDLE_MANIFEST_NAME);
    if direct_manifest.is_file() {
        return Some(direct_manifest);
    }
    let nested_manifest = bundles_dir.join(SHADER_BUNDLE_MANIFEST_NAME);
    if nested_manifest.is_file() {
        return Some(nested_manifest);
    }
    None
}

fn extract_shader_bundle_dir(
    source_root: &Path,
    manifest_path: &Path,
    dir: &Path,
) -> Result<(ShaderBundleManifest, Vec<(String, String, NamedTempFile)>)> {
    let manifest = read_shader_bundle_manifest(manifest_path)?;
    let source = if source_root.join("shader-replace").is_dir() {
        source_root.join("shader-replace")
    } else {
        source_root.to_path_buf()
    };
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    let mut staged = Vec::with_capacity(manifest.files.len());
    for (name, expected_sha) in &manifest.files {
        let src_file = source.join(name);
        if !src_file.is_file() {
            missing.push(name.clone());
            continue;
        }
        let mut input = File::open(&src_file)
            .with_context(|| format!("Shader dosyası okunamadı: '{}'", src_file.display()))?;
        let mut output = NamedTempFile::new_in(dir)?;
        let bytes = std::io::copy(
            &mut std::io::Read::by_ref(&mut input).take(MAX_MEMBER + 1),
            &mut output,
        )?;
        ensure!(bytes <= MAX_MEMBER, "{name} boyut limitini aşıyor");
        output.seek(SeekFrom::Start(0))?;
        let actual = hash(&mut output, MAX_MEMBER)?;
        if !actual.eq_ignore_ascii_case(expected_sha) {
            mismatched.push(name.clone());
            continue;
        }
        output.as_file().sync_all()?;
        staged.push((name.clone(), actual, output));
    }
    if !missing.is_empty() || !mismatched.is_empty() {
        return Err(format_bundle_verification_error(
            &missing,
            &mismatched,
            &source.display().to_string(),
        ));
    }
    Ok((manifest, staged))
}

fn extract_shader_bundle_or_og_zip(
    mut archive: impl Read + Seek,
    dir: &Path,
    expected_archive_sha: Option<&str>,
) -> Result<(Option<String>, String, Vec<(String, String, NamedTempFile)>)> {
    let actual_archive_sha = hash(&mut archive, MAX_DOWNLOAD)?;
    if let Some(expected) = expected_archive_sha {
        verify(&actual_archive_sha, expected, OG_VODKA_ZIP_ASSET)?;
    }
    archive.seek(SeekFrom::Start(0))?;
    let mut zip = ZipArchive::new(&mut archive).context("Shader paketi (.zip) açılamadı")?;

    let mut manifest_index = None;
    for i in 0..zip.len() {
        let name = zip.by_index(i)?.name().replace('\\', "/");
        if name == SHADER_BUNDLE_MANIFEST_NAME
            || name == format!("shader-replace/{SHADER_BUNDLE_MANIFEST_NAME}")
        {
            manifest_index = Some(i);
            break;
        }
    }

    if let Some(idx) = manifest_index {
        let mut text = String::new();
        zip.by_index(idx)?
            .take(1024 * 1024)
            .read_to_string(&mut text)
            .context("Arşiv içindeki redline-shader-bundle.json okunamadı")?;
        let trimmed = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let manifest: ShaderBundleManifest = serde_json::from_str(trimmed)
            .context("Arşiv içindeki redline-shader-bundle.json geçersiz JSON")?;
        validate_bundle_manifest(&manifest)?;

        let mut lookup_map = HashMap_like();
        for i in 0..zip.len() {
            let entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let norm = entry.name().replace('\\', "/");
            let file_name = norm.strip_prefix("shader-replace/").unwrap_or(&norm);
            if valid_shader_filename(file_name) {
                lookup_map.entry(file_name.to_ascii_lowercase()).or_insert(i);
            }
        }

        let mut missing = Vec::new();
        let mut mismatched = Vec::new();
        let mut staged = Vec::with_capacity(manifest.files.len());
        for (name, expected_sha) in &manifest.files {
            let Some(&entry_idx) = lookup_map.get(&name.to_ascii_lowercase()) else {
                missing.push(name.clone());
                continue;
            };
            let mut entry = zip.by_index(entry_idx)?;
            let mut output = NamedTempFile::new_in(dir)?;
            let bytes = std::io::copy(&mut entry.by_ref().take(MAX_MEMBER + 1), &mut output)?;
            ensure!(bytes <= MAX_MEMBER, "{name} boyut limitini aşıyor");
            output.seek(SeekFrom::Start(0))?;
            let actual = hash(&mut output, MAX_MEMBER)?;
            if !actual.eq_ignore_ascii_case(expected_sha) {
                mismatched.push(name.clone());
                continue;
            }
            output.as_file().sync_all()?;
            staged.push((name.clone(), actual, output));
        }
        if !missing.is_empty() || !mismatched.is_empty() {
            return Err(format_bundle_verification_error(
                &missing,
                &mismatched,
                &manifest.bundle_id,
            ));
        }
        return Ok((Some(manifest.version), actual_archive_sha, staged));
    }

    drop(zip);
    archive.seek(SeekFrom::Start(0))?;
    let (sha, staged) = extract_og_shaders(archive, dir, None)?;
    Ok((None, sha, staged))
}

#[allow(non_snake_case)]
fn HashMap_like() -> std::collections::HashMap<String, usize> {
    std::collections::HashMap::new()
}

fn valid_shader_entry_name(entry_name: &str) -> Option<String> {
    let normalized = entry_name.replace('\\', "/");
    let name = normalized.strip_prefix("shader-replace/")?;
    if !valid_shader_filename(name) {
        return None;
    }
    Some(name.to_owned())
}

fn allowed_shader_url_override(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    !host.is_empty() && !host.contains('@')
}

fn read_sha256_list(path: &Path) -> Option<BTreeMap<String, String>> {
    let contents = fs::read_to_string(path).ok()?;
    let mut files = BTreeMap::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let sha = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            || name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
        {
            return None;
        }
        files.insert(name.to_owned(), sha.to_ascii_lowercase());
    }
    (!files.is_empty()).then_some(files)
}

fn shader_pack_hashes(root: &Path) -> Option<BTreeMap<String, String>> {
    read_sha256_list(&root.join("scripts").join("shader-pack.sha256"))
}

fn dir_matches_hashes(dir: &Path, hashes: &BTreeMap<String, String>) -> bool {
    !hashes.is_empty()
        && hashes.iter().all(|(name, expected)| {
            let file = dir.join(name);
            file.is_file()
                && File::open(file)
                    .ok()
                    .and_then(|f| hash(f, MAX_MEMBER).ok())
                    .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
        })
}

fn is_http_451(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        if let Some(req) = cause.downcast_ref::<reqwest::Error>()
            && req.status().is_some_and(|s| s.as_u16() == 451)
        {
            return true;
        }
        let text = cause.to_string();
        text.contains("(451 ") || text.contains("451 Unavailable For Legal Reasons")
    })
}

fn format_shader_download_error(err: anyhow::Error, tag: &str) -> anyhow::Error {
    if is_http_451(&err) {
        anyhow!(
            "Upstream {tag} shader arşivi yasal nedenle kaldırıldı (HTTP 451). \
             Mevcut yerel shader-replace/ klasörünüzü veya kendi vodka-win64.zip yedeğinizi \
             (LARP_SHADER_ARCHIVE_PATH) kullanarak devam edebilirsiniz. \
             (Upstream {tag} shader pack is unavailable for legal reasons (HTTP 451); \
             continue with your local shader-replace/ folder or backup vodka-win64.zip via LARP_SHADER_ARCHIVE_PATH.)"
        )
    } else {
        err
    }
}

fn install_local_shader_folder(
    root: &Path,
    source_root: &Path,
    dir: &Path,
    tag: String,
    expected_hashes: &BTreeMap<String, String>,
    previous: Option<&ShaderManifest>,
) -> Result<ShaderSyncOutcome> {
    let source = if source_root.join("shader-replace").is_dir() {
        source_root.join("shader-replace")
    } else {
        source_root.to_path_buf()
    };
    ensure!(
        dir_matches_hashes(&source, expected_hashes),
        "Local shader folder '{}' does not match scripts/shader-pack.sha256",
        source.display()
    );
    let mut staged = Vec::with_capacity(expected_hashes.len());
    for (name, expected) in expected_hashes {
        let src_file = source.join(name);
        let mut input = File::open(&src_file)
            .with_context(|| format!("Reading local shader file '{}'", src_file.display()))?;
        let mut output = NamedTempFile::new_in(dir)?;
        let bytes = std::io::copy(
            &mut std::io::Read::by_ref(&mut input).take(MAX_MEMBER + 1),
            &mut output,
        )?;
        ensure!(bytes <= MAX_MEMBER, "{name} exceeds the file size limit");
        output.seek(SeekFrom::Start(0))?;
        let actual = hash(&mut output, MAX_MEMBER)?;
        verify(&actual, expected, name)?;
        output.as_file().sync_all()?;
        staged.push((name.clone(), actual, output));
    }
    install_extracted_shaders(
        root,
        dir,
        tag,
        OG_VODKA_PINNED_ZIP_SHA256.to_owned(),
        staged,
        previous,
    )
}

fn manifest_files_verified(dir: &Path, manifest: &ShaderManifest) -> bool {
    !manifest.files.is_empty()
        && manifest.files.iter().all(|(name, expected)| {
            let file = dir.join(name);
            file.is_file()
                && File::open(file)
                    .ok()
                    .and_then(|f| hash(f, MAX_MEMBER).ok())
                    .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
        })
}

#[cfg_attr(not(test), allow(dead_code))]
fn fetch_og_release(client: &reqwest::blocking::Client) -> Result<(OgRelease, &'static str)> {
    let mut errors = Vec::new();
    for (source, url) in [("GitHub", OG_VODKA_GITHUB_API)] {
        let mut request = client
            .get(url)
            .header("Accept", "application/vnd.github+json");
        if source == "GitHub" {
            request = request.header("X-GitHub-Api-Version", "2022-11-28");
        }
        match request
            .send()
            .and_then(|resp| resp.error_for_status())
            .and_then(|resp| resp.text())
            .map_err(anyhow::Error::from)
            .and_then(|body| serde_json::from_str::<OgRelease>(&body).map_err(anyhow::Error::from))
        {
            Ok(release) if !release.tag_name.trim().is_empty() => return Ok((release, source)),
            Ok(_) => errors.push(format!("{source}: release response had no tag_name")),
            Err(err) => errors.push(format!("{source}: {err}")),
        }
    }
    // The API allows 60 calls an hour without a token (403 "rate limit exceeded" past
    // that). The release page is not counted against it: its redirect names the tag, and
    // the two assets are at fixed download URLs.
    match og_release_from_page(client) {
        Ok(release) => return Ok((release, "GitHub release page")),
        Err(err) => errors.push(format!("GitHub release page: {err}")),
    }
    bail!(
        "Could not check latest upstream shader pack release (skuza-oss/vodka): {}",
        errors.join("; ")
    )
}

/// The latest release's tag from where `releases/latest` redirects, with the shader zip and
/// its checksums at their download URLs.
fn og_release_from_page(client: &reqwest::blocking::Client) -> Result<OgRelease> {
    let resp = client.get(OG_VODKA_LATEST_PAGE).send()?.error_for_status()?;
    let tag = og_tag_from_url(resp.url().as_str())
        .ok_or_else(|| anyhow!("the release page did not lead to a tag ({})", resp.url()))?;
    let asset = |name: &str| OgAsset {
        name: name.to_owned(),
        browser_download_url: format!("{OG_VODKA_DOWNLOADS}/{tag}/{name}"),
    };
    Ok(OgRelease {
        assets: vec![asset(OG_VODKA_ZIP_ASSET), asset(OG_VODKA_SUMS_ASSET)],
        tag_name: tag,
    })
}

/// `…/releases/tag/<tag>` → `<tag>`, for a tag of the characters release tags use.
fn og_tag_from_url(url: &str) -> Option<String> {
    let tag = url.split('?').next()?.strip_prefix(OG_VODKA_TAG_PAGE)?.trim_end_matches('/');
    (!tag.is_empty()
        && tag.len() <= 64
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    .then(|| tag.to_owned())
}

fn extract_og_shaders(
    mut archive: impl Read + Seek,
    dir: &Path,
    expected_archive_sha: Option<&str>,
) -> Result<(String, Vec<(String, String, NamedTempFile)>)> {
    let actual_archive_sha = hash(&mut archive, MAX_DOWNLOAD)?;
    if let Some(expected) = expected_archive_sha {
        verify(&actual_archive_sha, expected, OG_VODKA_ZIP_ASSET)?;
    }
    archive.seek(SeekFrom::Start(0))?;
    let mut zip = ZipArchive::new(archive).context("Opening upstream shader pack release archive")?;
    let mut staged = Vec::new();
    let mut seen = HashSet::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let Some(name) = valid_shader_entry_name(entry.name()) else {
            continue;
        };
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        let mut output = NamedTempFile::new_in(dir)?;
        let bytes = std::io::copy(&mut entry.by_ref().take(MAX_MEMBER + 1), &mut output)?;
        ensure!(bytes <= MAX_MEMBER, "{name} exceeds the file size limit");
        output.seek(SeekFrom::Start(0))?;
        let file_sha = hash(&mut output, MAX_MEMBER)?;
        output.as_file().sync_all()?;
        staged.push((name, file_sha, output));
    }
    ensure!(
        staged
            .iter()
            .any(|(name, _, _)| name.to_ascii_lowercase().ends_with(".dxil")),
        "Upstream shader pack release archive contained no shader-replace/*.dxil files"
    );
    Ok((actual_archive_sha, staged))
}

fn install_extracted_shaders(
    root: &Path,
    dir: &Path,
    tag: String,
    archive_sha256: String,
    staged: Vec<(String, String, NamedTempFile)>,
    previous_manifest: Option<&ShaderManifest>,
) -> Result<ShaderSyncOutcome> {
    let mut new_files = BTreeMap::new();
    let mut keep_lower = HashSet::new();
    for (name, sha, file) in staged {
        let destination = dir.join(&name);
        file.persist(&destination)
            .with_context(|| format!("Installing {}", destination.display()))?;
        keep_lower.insert(name.to_ascii_lowercase());
        new_files.insert(name, sha);
    }

    // Remove retired official shaders from the previous manifest (or compiled-in
    // legacy list when upgrading from a pre-manifest install).
    let mut previous_names: Vec<String> = match previous_manifest {
        Some(prev) => prev.files.keys().cloned().collect(),
        None => lookup("shaders")
            .map(|pkg| pkg.members.iter().map(|m| m.name.to_owned()).collect())
            .unwrap_or_default(),
    };
    previous_names.sort();
    previous_names.dedup();
    let mut removed = 0usize;
    for old_name in previous_names {
        if !keep_lower.contains(&old_name.to_ascii_lowercase()) {
            let path = dir.join(&old_name);
            if path.is_file() && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }

    let count = new_files.len();
    let manifest = ShaderManifest {
        tag: tag.clone(),
        archive_sha256,
        files: new_files,
    };
    write_shader_manifest(root, &manifest)?;
    Ok(ShaderSyncOutcome::Updated {
        previous_tag: previous_manifest.map(|m| m.tag.clone()),
        tag,
        count,
        removed,
    })
}

fn download_stream(
    client: &reqwest::blocking::Client,
    dir: &Path,
    url: &str,
    label: &str,
    on_progress: &mut impl FnMut(&str, u64, Option<u64>),
    check_cancel: impl Fn() -> Result<()>,
) -> Result<NamedTempFile> {
    check_cancel()?;
    let mut response = client
        .get(url)
        .send()
        .with_context(|| format!("Downloading {label}"))?
        .error_for_status()
        .with_context(|| format!("Downloading {label}"))?;
    let total = response.content_length();
    ensure!(
        total.is_none_or(|bytes| bytes <= MAX_DOWNLOAD),
        "{label} exceeds the download size limit"
    );
    let mut file = NamedTempFile::new_in(dir)?;
    let mut buffer = vec![0u8; 128 * 1024];
    let mut bytes = 0;
    let mut last = Instant::now();
    let progress_label = format!("Downloading {label}");
    on_progress(&progress_label, 0, total);
    loop {
        check_cancel()?;
        let read = response.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes += read as u64;
        ensure!(
            bytes <= MAX_DOWNLOAD,
            "{label} exceeds the download size limit"
        );
        file.write_all(&buffer[..read])?;
        if last.elapsed() >= Duration::from_millis(100) {
            on_progress(&progress_label, bytes, total);
            last = Instant::now();
        }
    }
    check_cancel()?;
    on_progress(&progress_label, bytes, total);
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

/// The `nr/` members of `vodka-nr-win64.zip`, verified against `sha256`
/// when it is given, written into `nr` beside the core.
fn extract_nr(mut archive: impl Read + Seek, root: &Path, sha256: Option<&str>) -> Result<usize> {
    if let Some(expected) = sha256 {
        verify(
            &hash(&mut archive, MAX_DOWNLOAD)?,
            expected,
            crate::updater::NR_ASSET_NAME,
        )?;
        archive.seek(SeekFrom::Start(0))?;
    }
    let mut zip = ZipArchive::new(archive).context("Opening the neural rendering archive")?;
    let dir = root.join("nr");
    fs::create_dir_all(&dir)?;
    let mut staged = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let normalized = entry.name().replace('\\', "/");
        let Some(relative) = normalized.strip_prefix("nr/") else {
            continue;
        };
        let mut clean = PathBuf::new();
        for part in Path::new(relative).components() {
            match part {
                std::path::Component::Normal(part) => clean.push(part),
                _ => bail!("Unexpected path in the neural rendering archive: {normalized}"),
            }
        }
        if clean.as_os_str().is_empty() {
            continue;
        }
        let destination = dir.join(&clean);
        let parent = destination.parent().context("Missing folder")?.to_owned();
        fs::create_dir_all(&parent)?;
        let mut output = NamedTempFile::new_in(&parent)?;
        let bytes = std::io::copy(&mut entry.by_ref().take(MAX_MEMBER + 1), &mut output)?;
        ensure!(
            bytes <= MAX_MEMBER,
            "{normalized} exceeds the file size limit"
        );
        output.as_file().sync_all()?;
        staged.push((output, destination));
    }
    ensure!(
        staged
            .iter()
            .any(|(_, path): &(NamedTempFile, PathBuf)| path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(crate::nr::LIBRARY))),
        "The archive has no nr/{}",
        crate::nr::LIBRARY
    );
    let count = staged.len();
    for (file, destination) in staged {
        file.persist(&destination).with_context(|| {
            format!(
                "Installing {} (close the game first)",
                destination.display()
            )
        })?;
    }
    Ok(count)
}

/// Downloads `vodka-nr-win64.zip` of this version's release (else of the
/// newest that has one), checks it against the release's SHA256SUMS.txt and
/// puts its `nr/` folder beside the core.
pub fn install_nr(root: &Path, mut on_progress: impl FnMut(&str, u64, Option<u64>)) -> Result<()> {
    on_progress("Checking Redline's release…", 0, None);
    let (tag, url, sums_url) = crate::updater::nr_package()?;
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .user_agent(format!(
            "Redline-Launcher/{}",
            crate::updater::CURRENT_VERSION
        ))
        .build()?;
    let sums = client
        .get(&sums_url)
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.text())
        .context("Fetching SHA256SUMS.txt")?;
    let expected = parse_checksum(&sums, crate::updater::NR_ASSET_NAME).with_context(|| {
        format!(
            "SHA256SUMS.txt of {tag} does not list {}",
            crate::updater::NR_ASSET_NAME
        )
    })?;
    let label = format!("{} ({tag})", crate::updater::NR_ASSET_NAME);
    let archive = download_stream(&client, root, &url, &label, &mut on_progress, || Ok(()))?;
    on_progress("Verifying archive files", 0, None);
    let _transaction = crate::updater::begin_file_transaction()?;
    on_progress("Installing verified files", 0, None);
    extract_nr(archive, root, Some(&expected))?;
    Ok(())
}

/// Syncs the pinned clean `v0.8.1` shader pack (verified by SHA-256) into
/// `root/shader-replace/`.
/// - Checks local `shader-replace/` first (against `shader-pack-manifest.json`
///   or `scripts/shader-pack.sha256`) so verified local installs never hit the
///   network.
/// - Supports `LARP_SHADER_ARCHIVE_PATH` (local backup zip or folder) and
///   optional `LARP_SHADER_URL` (HTTPS override), all SHA-256 verified.
/// - Never adds `git.gtahub.st` as a default mirror and never pulls unpinned
///   `releases/latest` (v0.9.0 caused 16x16 shadow stripes on AMD RDNA 2).
pub fn sync_latest_shaders(
    root: &Path,
    mut on_progress: impl FnMut(&str, u64, Option<u64>),
    check_cancel: impl Fn() -> Result<()>,
) -> Result<ShaderSyncOutcome> {
    check_cancel()?;
    let tag = OG_VODKA_PINNED_TAG.to_owned();
    let expected_sha = OG_VODKA_PINNED_ZIP_SHA256.to_owned();
    let dir = root.join("shader-replace");
    let previous = read_shader_manifest(root);

    // 1. Local-first: already verified via manifest or scripts/shader-pack.sha256.
    if let Some(ref prev) = previous
        && prev.tag == tag
        && prev.archive_sha256.eq_ignore_ascii_case(&expected_sha)
        && manifest_files_verified(&dir, prev)
    {
        return Ok(ShaderSyncOutcome::UpToDate {
            tag,
            count: prev.files.len(),
        });
    }
    let pack_hashes = shader_pack_hashes(root);
    if let Some(ref hashes) = pack_hashes
        && dir_matches_hashes(&dir, hashes)
    {
        return Ok(ShaderSyncOutcome::UpToDate {
            tag,
            count: hashes.len(),
        });
    }

    // 2. Auto-discovered local Redline shader bundle beside redline.exe,
    //    or explicit LARP_SHADER_ARCHIVE_PATH (zip or folder).
    let explicit_local = std::env::var_os("LARP_SHADER_ARCHIVE_PATH")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let local_source = explicit_local.clone().or_else(|| find_local_shader_bundle(root));
    if let Some(local_path) = local_source {
        let is_explicit = explicit_local.is_some();
        let made = !dir.exists();
        fs::create_dir_all(&dir)?;
        let result = (|| {
            on_progress("Verifying local shader bundle…", 0, None);
            if local_path.is_file()
                && local_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(SHADER_BUNDLE_MANIFEST_NAME))
            {
                let bundle_dir = local_path.parent().unwrap_or(root);
                let (manifest, staged) = extract_shader_bundle_dir(bundle_dir, &local_path, &dir)?;
                let archive_id = format!("bundle:{}", manifest.bundle_id);
                if !check_bundle_overwrite_guard(
                    root,
                    &dir,
                    &manifest.version,
                    &archive_id,
                    previous.as_ref(),
                    false,
                )? {
                    return Ok(ShaderSyncOutcome::UpToDate {
                        tag: manifest.version,
                        count: staged.len(),
                    });
                }
                check_cancel()?;
                on_progress(&format!("Installing shader bundle {}…", manifest.version), 0, None);
                install_extracted_shaders(root, &dir, manifest.version, archive_id, staged, previous.as_ref())
            } else if local_path.is_dir() {
                let manifest_path = local_path.join(SHADER_BUNDLE_MANIFEST_NAME);
                if manifest_path.is_file() {
                    let (manifest, staged) = extract_shader_bundle_dir(&local_path, &manifest_path, &dir)?;
                    let archive_id = format!("bundle:{}", manifest.bundle_id);
                    if !check_bundle_overwrite_guard(
                        root,
                        &dir,
                        &manifest.version,
                        &archive_id,
                        previous.as_ref(),
                        false,
                    )? {
                        return Ok(ShaderSyncOutcome::UpToDate {
                            tag: manifest.version,
                            count: staged.len(),
                        });
                    }
                    check_cancel()?;
                    on_progress(&format!("Installing shader bundle {}…", manifest.version), 0, None);
                    install_extracted_shaders(root, &dir, manifest.version, archive_id, staged, previous.as_ref())
                } else {
                    let hashes = pack_hashes.as_ref().ok_or_else(|| {
                        anyhow!(
                            "Yerel shader klasörü '{}' doğrulanamadı: redline-shader-bundle.json veya scripts/shader-pack.sha256 bulunamadı.",
                            local_path.display()
                        )
                    })?;
                    install_local_shader_folder(root, &local_path, &dir, tag.clone(), hashes, previous.as_ref())
                }
            } else {
                let file = File::open(&local_path).with_context(|| {
                    format!("Shader bundle arşivi açılamadı: '{}'", local_path.display())
                })?;
                let (bundle_tag, archive_sha, staged) =
                    extract_shader_bundle_or_og_zip(file, &dir, if is_explicit { None } else { None })?;
                let resolved_tag = bundle_tag.unwrap_or_else(|| tag.clone());
                if !check_bundle_overwrite_guard(
                    root,
                    &dir,
                    &resolved_tag,
                    &archive_sha,
                    previous.as_ref(),
                    false,
                )? {
                    return Ok(ShaderSyncOutcome::UpToDate {
                        tag: resolved_tag,
                        count: staged.len(),
                    });
                }
                check_cancel()?;
                on_progress(&format!("Installing local shader bundle {resolved_tag}…"), 0, None);
                install_extracted_shaders(root, &dir, resolved_tag, archive_sha, staged, previous.as_ref())
            }
        })();
        if result.is_err() && made {
            let _ = fs::remove_dir(&dir);
        }
        return result;
    }

    // 3. Optional HTTPS override via LARP_SHADER_URL; default temporary Redline bundle URL.
    let url_override = std::env::var("LARP_SHADER_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let using_default_bundle = url_override.is_none();
    let zip_url = url_override
        .clone()
        .unwrap_or_else(|| REDLINE_SHADER_BUNDLE_URL.to_owned());
    on_progress(
        &format!("Checking Redline {tag} shader bundle…"),
        0,
        None,
    );
    ensure!(
        allowed_shader_url_override(&zip_url),
        "Refusing non-HTTPS or malformed shader bundle URL: {zip_url}"
    );

    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .user_agent(format!(
            "Redline-Launcher/{}",
            crate::updater::CURRENT_VERSION
        ))
        .build()?;

    let made = !dir.exists();
    fs::create_dir_all(&dir)?;
    let result = (|| {
        let label = format!("Redline {tag} shader bundle");
        let archive = download_stream(
            &client,
            &dir,
            &zip_url,
            &label,
            &mut on_progress,
            &check_cancel,
        )
        .map_err(|err| format_shader_download_error(err, &tag))?;
        check_cancel()?;
        on_progress(&format!("Verifying Redline {tag} shader bundle…"), 0, None);
        let pinned_sha = using_default_bundle.then_some(REDLINE_SHADER_BUNDLE_SHA256);
        let (bundle_tag, archive_sha, staged) =
            extract_shader_bundle_or_og_zip(archive, &dir, pinned_sha)?;
        let resolved_tag = bundle_tag.unwrap_or_else(|| tag.clone());
        check_cancel()?;
        on_progress(&format!("Installing Redline {resolved_tag} shader bundle…"), 0, None);
        install_extracted_shaders(root, &dir, resolved_tag, archive_sha, staged, previous.as_ref())
    })();
    if result.is_err() && made {
        let _ = fs::remove_dir(&dir);
    }
    result
}

#[cfg(test)]
mod tests_contract;

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MEMBERS: &[Member] = &[
        Member::new("player.dll", "custom", "unmatched"),
        Member::new(
            "missing.dll",
            "stock",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
    ];

    #[test]
    fn transaction_contention_rejects_downloads_and_imports_before_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let _held = crate::updater::begin_file_transaction().unwrap();
        for batch in [
            Some(InstallBatch::new(true)),
            Some(InstallBatch::new(false)),
            None,
        ] {
            let member = &TEST_MEMBERS[1];
            let file = stage(&b"abc"[..], dir, member).unwrap();
            let error = guarded_commit(dir, vec![(member, file)], batch.as_ref()).unwrap_err();
            assert!(error.to_string().contains("in progress"));
            assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
        }
    }

    #[test]
    fn mixed_package_only_stages_missing_members_automatically() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let package = Package {
            id: "fixture",
            title: "fixture",
            detail: "",
            folder: "",
            source: Source::Archive { url: "", pin: None },
            members: TEST_MEMBERS,
        };
        fs::write(dir.join("player.dll"), b"custom").unwrap();
        let current = status(dir, &package);
        assert!(current.status.needs_bulk_install());
        assert!(!current.needs_file(&TEST_MEMBERS[0], true));
        assert!(current.needs_file(&TEST_MEMBERS[0], false));
        assert!(current.needs_file(&TEST_MEMBERS[1], true));

        // The ZIP intentionally omits the player's DLL. Trying to even open
        // that member would fail, before any files could be committed.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("stock", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"abc").unwrap();
        let archive = zip.finish().unwrap();
        let staged = extract(archive, dir, &package, Some(&current.missing)).unwrap();
        assert_eq!(staged.len(), 1);
        commit(dir, staged, Some(&InstallBatch::new(true))).unwrap();
        assert_eq!(fs::read(dir.join("player.dll")).unwrap(), b"custom");
        assert_eq!(fs::read(dir.join("missing.dll")).unwrap(), b"abc");
        let refreshed = status(dir, &package);
        assert!(!refreshed.status.needs_bulk_install());
        assert!(refreshed.status.needs_explicit_install());
    }

    #[test]
    fn a_dll_created_during_transfer_is_only_replaced_by_manual_repair() {
        let temp = tempfile::tempdir().unwrap();
        let member = &TEST_MEMBERS[1];
        let target = temp.path().join(member.name);
        let staged = || vec![(member, stage(&b"abc"[..], temp.path(), member).unwrap())];
        let downloaded = staged();
        fs::write(&target, b"player").unwrap();
        commit(temp.path(), downloaded, Some(&InstallBatch::new(true))).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"player");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        commit(temp.path(), staged(), Some(&InstallBatch::new(false))).unwrap();
        assert_eq!(fs::read(target).unwrap(), b"abc");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_second_member_rolls_back_replacements_and_creations() {
        for (existing, automatic) in [(true, false), (false, false), (false, true), (true, true)] {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path();
            let first = &TEST_MEMBERS[1];
            let second = Member::new("blocked/second.dll", "", first.sha256);
            let target = dir.join(first.name);
            if existing {
                fs::write(&target, b"original").unwrap();
            }
            fs::write(dir.join("blocked"), b"fixture").unwrap();
            let staged = [first, &second]
                .into_iter()
                .map(|member| (member, stage(&b"abc"[..], dir, member).unwrap()))
                .collect();
            let error = commit(dir, staged, Some(&InstallBatch::new(automatic))).unwrap_err();
            assert!(error.to_string().contains("second.dll"), "{error:#}");
            if existing {
                assert_eq!(fs::read(&target).unwrap(), b"original");
            } else {
                assert!(!target.exists());
            }
            assert_eq!(fs::read(dir.join("blocked")).unwrap(), b"fixture");
            assert_eq!(
                fs::read_dir(dir).unwrap().count(),
                1 + usize::from(existing)
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn locked_second_dll_restores_the_original_package() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let first = &TEST_MEMBERS[1];
        let second = Member::new("second.dll", "", first.sha256);
        fs::write(dir.join(first.name), b"first").unwrap();
        fs::write(dir.join(second.name), b"second").unwrap();
        let lock = File::options()
            .read(true)
            .share_mode(0)
            .open(dir.join(second.name))
            .unwrap();
        let staged = [first, &second]
            .into_iter()
            .map(|member| (member, stage(&b"abc"[..], dir, member).unwrap()))
            .collect();
        let error = commit(dir, staged, None).unwrap_err();
        assert!(error.to_string().contains("second.dll"), "{error:#}");
        drop(lock);
        assert_eq!(fs::read(dir.join(first.name)).unwrap(), b"first");
        assert_eq!(fs::read(dir.join(second.name)).unwrap(), b"second");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }

    #[test]
    fn manual_and_automatic_batches_share_one_deadline_across_members() {
        for (automatic, seconds) in [(false, 900), (true, 300)] {
            let start = Instant::now();
            let batch = InstallBatch::new(automatic);
            assert!(batch.deadline >= start + Duration::from_secs(seconds));
            assert!(batch.remaining().unwrap() <= Duration::from_secs(seconds));
            assert_eq!(batch.deadline, batch.clone().deadline);
        }
    }

    #[test]
    fn shared_deadline_and_cancellation_prevent_commit_and_drop_staged_files() {
        let temp = tempfile::tempdir().unwrap();
        let mut batch = InstallBatch::new(true);
        batch.deadline = Instant::now();
        let next = batch.clone();
        assert_eq!(batch.deadline, next.deadline);
        assert!(next.remaining().is_err());
        let canceled = InstallBatch::new(true);
        canceled.clone().cancel();
        for lease in [next, canceled] {
            let file = NamedTempFile::new_in(temp.path()).unwrap();
            assert!(commit(temp.path(), vec![(&TEST_MEMBERS[0], file)], Some(&lease)).is_err());
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn cancel_interrupts_a_stalled_response_and_removes_the_download() {
        use std::net::TcpListener;
        let temp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut buf = [0; 2048];
            let _ = stream.read(&mut buf).unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\n\r\n")
                .unwrap();
            let _ = stream.read(&mut buf);
        });
        let batch = InstallBatch::new(true);
        let client = Client::builder().no_proxy().build().unwrap();
        let result = download(
            |_, _, _| batch.cancel(),
            &client,
            lookup("sdl").unwrap(),
            temp.path(),
            &url,
            "fixture",
            &batch,
        );
        let error = result.unwrap_err();
        assert!(error.is::<InstallCancelled>());
        assert!(error.to_string().contains("canceled"));
        server.join().unwrap();
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[test]
    fn download_errors_show_a_stable_reason_without_network_details() {
        use std::io::{Error, ErrorKind};
        let tls = Error::other(Error::other("invalid peer certificate: UnknownIssuer"));
        assert_eq!(transfer_problem(&tls), "Certificate verification failed.");
        assert_eq!(
            transfer_problem(&Error::other("DNS error for private-host")),
            "DNS lookup failed."
        );
        assert_eq!(
            transfer_problem(&Error::from(ErrorKind::TimedOut)),
            "Connection timed out."
        );
        assert_eq!(
            transfer_problem(&Error::other("transport details")),
            "Network request failed."
        );
    }

    #[test]
    fn sdl_license_matches_get_runtimes_layout() {
        let temp = tempfile::tempdir().unwrap();
        let sdl = lookup("sdl").unwrap();
        let license = sdl
            .members
            .iter()
            .find(|m| m.in_archive == "LICENSE.txt")
            .unwrap();
        assert_eq!(license.name, "sdl3-license.txt");

        fs::write(temp.path().join("SDL3.dll"), b"placeholder").unwrap();
        fs::write(temp.path().join("LICENSE.txt"), b"unrelated").unwrap();
        assert_eq!(status(temp.path(), sdl).missing, ["sdl3-license.txt"]);
        fs::write(temp.path().join("sdl3-license.txt"), b"placeholder").unwrap();
        let installed = status(temp.path(), sdl);
        assert!(installed.missing.is_empty());
        assert!(
            installed
                .mismatched
                .iter()
                .any(|name| name == "sdl3-license.txt")
        );
    }

    #[test]
    fn commit_creates_nested_runtime_directories() {
        let temp = tempfile::tempdir().unwrap();
        let member = Member::new(
            "dlssg_sm86/backend/sample.dll",
            "",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
        let staged = stage(&b"abc"[..], temp.path(), &member).unwrap();
        commit(temp.path(), vec![(&member, staged)], None).unwrap();
        assert_eq!(
            fs::read(temp.path().join(member.name)).unwrap().as_slice(),
            b"abc"
        );
    }

    #[test]
    fn invalid_runtime_file_never_replaces_an_installed_file() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("sample.dll");
        fs::write(&old, "original").unwrap();
        let member = Member::new(
            "sample.dll",
            "",
            "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
        );
        assert!(stage("modified".as_bytes(), temp.path(), &member).is_err());
        assert_eq!(fs::read_to_string(old).unwrap(), "original");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn valid_shader_entry_name_filters_paths_strictly() {
        assert_eq!(
            valid_shader_entry_name("shader-replace/0123456789abcdef.pixel.dxil").as_deref(),
            Some("0123456789abcdef.pixel.dxil")
        );
        assert_eq!(
            valid_shader_entry_name(r"shader-replace\0123456789abcdef.compute.views").as_deref(),
            Some("0123456789abcdef.compute.views")
        );
        assert!(valid_shader_entry_name("vodka.exe").is_none());
        assert!(valid_shader_entry_name("shader-replace/").is_none());
        assert!(valid_shader_entry_name("shader-replace/../vodka.exe").is_none());
        assert!(valid_shader_entry_name("shader-replace/sub/a.dxil").is_none());
        assert!(valid_shader_entry_name("shader-replace/.shader-pack-version").is_none());
    }

    #[test]
    fn allowed_shader_url_accepts_only_trusted_https_hosts() {
        assert!(allowed_shader_url(
            "https://github.com/skuza-oss/vodka/releases/download/v0.7.1/vodka-win64.zip"
        ));
        assert!(allowed_shader_url(
            "https://release-assets.githubusercontent.com/abc/vodka-win64.zip"
        ));
        assert!(!allowed_shader_url(
            "https://mirror.example/skuza/vodka/releases/download/v0.7.1/vodka-win64.zip"
        ));
        assert!(!allowed_shader_url(
            "http://github.com/skuza-oss/vodka/releases/download/v0.7.1/vodka-win64.zip"
        ));
        assert!(!allowed_shader_url(
            "https://github.com@evil.example/vodka-win64.zip"
        ));
        assert!(!allowed_shader_url("https://evil.example/vodka-win64.zip"));
        assert!(allowed_shader_url_override("https://mirror.example/vodka-win64.zip"));
        assert!(!allowed_shader_url_override("http://mirror.example/vodka-win64.zip"));
        assert!(!allowed_shader_url_override("https://user@mirror.example/vodka-win64.zip"));
    }

    #[test]
    fn http_451_shader_error_is_formatted_without_double_downloading() {
        let raw = anyhow!(
            "Downloading pinned upstream v0.8.1 shaders: HTTP status client error (451 Unavailable For Legal Reasons)"
        );
        let msg = format_shader_download_error(raw, "v0.8.1").to_string();
        assert!(!msg.contains("Downloading Downloading"), "{msg}");
        assert!(msg.contains("HTTP 451"), "{msg}");
        assert!(msg.contains("LARP_SHADER_ARCHIVE_PATH"), "{msg}");
        assert!(msg.contains("shader-replace/"), "{msg}");

        let other = anyhow!("Downloading pinned upstream v0.8.1 shaders: connection reset");
        let other_msg = format_shader_download_error(other, "v0.8.1").to_string();
        assert!(!other_msg.contains("Downloading Downloading"), "{other_msg}");
        assert!(other_msg.contains("connection reset"), "{other_msg}");
    }

    #[test]
    fn local_shader_pack_hashes_verify_without_network() {
        let temp = tempfile::tempdir().unwrap();
        let scripts = temp.path().join("scripts");
        let shaders = temp.path().join("shader-replace");
        fs::create_dir_all(&scripts).unwrap();
        fs::create_dir_all(&shaders).unwrap();
        let body = b"dxil-fixture-bytes";
        let digest = hash(std::io::Cursor::new(body), MAX_MEMBER).unwrap();
        fs::write(shaders.join("0001.compute.dxil"), body).unwrap();
        fs::write(
            scripts.join("shader-pack.sha256"),
            format!("{digest}  0001.compute.dxil\n"),
        )
        .unwrap();
        let hashes = shader_pack_hashes(temp.path()).unwrap();
        assert!(dir_matches_hashes(&shaders, &hashes));
        fs::write(shaders.join("0001.compute.dxil"), b"tampered").unwrap();
        assert!(!dir_matches_hashes(&shaders, &hashes));
    }

    fn write_test_bundle_zip(path: &Path, version: &str, files: &[(&str, &[u8])], manifest_files: &[(&str, String)]) {
        use zip::write::SimpleFileOptions;
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        let mut map = BTreeMap::new();
        for (name, sha) in manifest_files {
            map.insert((*name).to_owned(), sha.clone());
        }
        let manifest = ShaderBundleManifest {
            schema_version: SHADER_BUNDLE_SCHEMA_VERSION,
            bundle_id: format!("redline-test-{version}"),
            version: version.to_owned(),
            files: map,
        };
        writer.start_file(SHADER_BUNDLE_MANIFEST_NAME, opts).unwrap();
        writer
            .write_all(serde_json::to_string_pretty(&manifest).unwrap().as_bytes())
            .unwrap();
        for (name, body) in files {
            writer.start_file(format!("shader-replace/{name}"), opts).unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn shader_bundle_zip_auto_installs_detects_and_protects_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let body = b"valid-dxil-bundle-bytes";
        let sha = hash(std::io::Cursor::new(body), MAX_MEMBER).unwrap();

        // Simulate clean Windows 11 directory with a bundled shader-bundle.zip beside redline.exe.
        let bundle_zip = root.join("shader-bundle.zip");
        write_test_bundle_zip(
            &bundle_zip,
            "v1.0.0",
            &[("0001.compute.dxil", body)],
            &[("0001.compute.dxil", sha.clone())],
        );
        assert_eq!(find_local_shader_bundle(root), Some(bundle_zip.clone()));

        let outcome = sync_latest_shaders(root, |_, _, _| {}, || Ok(())).unwrap();
        assert_eq!(
            outcome,
            ShaderSyncOutcome::Updated {
                previous_tag: None,
                tag: "v1.0.0".to_owned(),
                count: 1,
                removed: 0,
            }
        );
        assert!(has_local_shaders(&root.join("shader-replace")));
        assert_eq!(read_shader_manifest(root).unwrap().tag, "v1.0.0");

        // Second run reports UpToDate without rewriting.
        let outcome2 = sync_latest_shaders(root, |_, _, _| {}, || Ok(())).unwrap();
        assert_eq!(
            outcome2,
            ShaderSyncOutcome::UpToDate {
                tag: "v1.0.0".to_owned(),
                count: 1,
            }
        );

        // Uncontrolled overwrite with a different bundle version must be refused.
        let body_v2 = b"different-v2-bytes";
        let sha_v2 = hash(std::io::Cursor::new(body_v2), MAX_MEMBER).unwrap();
        write_test_bundle_zip(
            &bundle_zip,
            "v0.9.9",
            &[("0001.compute.dxil", body_v2)],
            &[("0001.compute.dxil", sha_v2)],
        );
        let err = sync_latest_shaders(root, |_, _, _| {}, || Ok(())).unwrap_err();
        assert!(err.to_string().contains("engellendi"), "{err}");
        // Original verified file remains intact.
        assert_eq!(fs::read(root.join("shader-replace/0001.compute.dxil")).unwrap(), body);
    }

    #[test]
    fn shader_bundle_rejects_missing_and_corrupt_files_clearly() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir_all(&dir).unwrap();
        let bad_zip = temp.path().join("bad-bundle.zip");
        let good_sha = hash(std::io::Cursor::new(b"expected"), MAX_MEMBER).unwrap();
        write_test_bundle_zip(
            &bad_zip,
            "v1.0.0",
            &[("corrupt.compute.dxil", b"tampered")],
            &[
                ("corrupt.compute.dxil", good_sha.clone()),
                ("missing.compute.dxil", good_sha),
            ],
        );
        let err = extract_shader_bundle_or_og_zip(File::open(&bad_zip).unwrap(), &dir, None).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("1 eksik"), "{msg}");
        assert!(msg.contains("missing.compute.dxil"), "{msg}");
        assert!(msg.contains("1 bozuk/SHA-256 uyumsuz"), "{msg}");
        assert!(msg.contains("corrupt.compute.dxil"), "{msg}");
    }

    #[test]
    fn shader_status_verifies_bom_manifest_over_legacy_v061_list() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("shader-replace");
        fs::create_dir_all(&dir).unwrap();
        let body = b"v081-custom-dxil-different-from-v061";
        let sha = hash(std::io::Cursor::new(body), MAX_MEMBER).unwrap();
        fs::write(dir.join("002e93a6cc2aa355.compute.dxil"), body).unwrap();

        let manifest = ShaderManifest {
            tag: "v0.8.1".to_owned(),
            archive_sha256: OG_VODKA_PINNED_ZIP_SHA256.to_owned(),
            files: BTreeMap::from([("002e93a6cc2aa355.compute.dxil".to_owned(), sha)]),
        };
        let bom_json = format!("\u{feff}{}\n", serde_json::to_string_pretty(&manifest).unwrap());
        fs::write(root.join(SHADER_MANIFEST_NAME), bom_json).unwrap();

        let pkg = lookup("shaders").unwrap();
        let st = status(root, pkg);
        assert!(st.status == State::Verified, "mismatched={:?} missing={:?}", st.mismatched, st.missing);
        assert!(st.mismatched.is_empty());
        assert!(st.missing.is_empty());
        assert_eq!(st.title, "Replacement shaders (v0.8.1)");
    }

    #[test]
    fn the_release_page_redirect_names_the_tag() {
        assert_eq!(
            og_tag_from_url("https://github.com/skuza-oss/vodka/releases/tag/v0.8.1").as_deref(),
            Some("v0.8.1")
        );
        assert_eq!(og_tag_from_url("https://github.com/skuza-oss/vodka/releases/tag/v0.8.1/?x=1").as_deref(), Some("v0.8.1"));
        assert_eq!(og_tag_from_url("https://github.com/skuza-oss/vodka/releases"), None);
        assert_eq!(og_tag_from_url("https://github.com/skuza-oss/vodka/releases/tag/../x"), None);
        assert_eq!(og_tag_from_url("https://example.com/skuza-oss/vodka/releases/tag/v1"), None);
    }

    #[test]
    fn og_shader_extract_and_install_updates_manifest_and_prunes_retired_files() {
        use std::io::Cursor;
        use zip::write::SimpleFileOptions;

        let make_zip = |entries: &[(&str, &[u8])]| -> Vec<u8> {
            let mut buf = Cursor::new(Vec::new());
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(*name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
            buf.into_inner()
        };

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("shader-replace");
        fs::create_dir_all(&dir).unwrap();

        let z1 = make_zip(&[
            ("vodka.exe", b"ignored"),
            ("shader-replace/aaaa.pixel.dxil", b"v1-a"),
            ("shader-replace/old.pixel.dxil", b"v1-old"),
        ]);
        let sha1 = hash(Cursor::new(&z1), MAX_DOWNLOAD).unwrap();
        let (actual1, staged1) = extract_og_shaders(Cursor::new(&z1), &dir, Some(&sha1)).unwrap();
        let out1 =
            install_extracted_shaders(root.path(), &dir, "v0.7.0".into(), actual1, staged1, None)
                .unwrap();
        assert_eq!(
            out1,
            ShaderSyncOutcome::Updated {
                previous_tag: None,
                tag: "v0.7.0".into(),
                count: 2,
                removed: 0,
            }
        );
        assert!(dir.join("aaaa.pixel.dxil").is_file());
        assert!(dir.join("old.pixel.dxil").is_file());
        assert!(!dir.join("vodka.exe").exists());
        let st1 = status(root.path(), lookup("shaders").unwrap());
        assert!(st1.status == State::Verified);
        assert!(st1.title.contains("v0.7.0"));

        let prev = read_shader_manifest(root.path()).unwrap();
        let z2 = make_zip(&[
            ("shader-replace/aaaa.pixel.dxil", b"v2-a"),
            ("shader-replace/bbbb.compute.dxil", b"v2-b"),
        ]);
        let sha2 = hash(Cursor::new(&z2), MAX_DOWNLOAD).unwrap();
        let (actual2, staged2) = extract_og_shaders(Cursor::new(&z2), &dir, Some(&sha2)).unwrap();
        let out2 = install_extracted_shaders(
            root.path(),
            &dir,
            "v0.7.1".into(),
            actual2,
            staged2,
            Some(&prev),
        )
        .unwrap();
        assert_eq!(
            out2,
            ShaderSyncOutcome::Updated {
                previous_tag: Some("v0.7.0".into()),
                tag: "v0.7.1".into(),
                count: 2,
                removed: 1,
            }
        );
        assert!(!dir.join("old.pixel.dxil").exists());
        assert_eq!(fs::read(dir.join("aaaa.pixel.dxil")).unwrap(), b"v2-a");
        assert_eq!(fs::read(dir.join("bbbb.compute.dxil")).unwrap(), b"v2-b");
        let st2 = status(root.path(), lookup("shaders").unwrap());
        assert!(st2.status == State::Verified);
        assert!(st2.title.contains("v0.7.1"));
    }

    #[test]
    fn nr_archive_installs_only_its_nr_folder() {
        use std::io::Cursor;
        use zip::write::SimpleFileOptions;
        let make_zip = |entries: &[(&str, &[u8])]| -> Vec<u8> {
            let mut buf = Cursor::new(Vec::new());
            let mut zw = zip::ZipWriter::new(&mut buf);
            for (name, data) in entries {
                zw.start_file(*name, SimpleFileOptions::default()).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
            buf.into_inner()
        };
        let root = tempfile::tempdir().unwrap();
        let good = make_zip(&[
            ("nr/vodka_nr.dll", b"dll"),
            ("nr/dlssnr_extract_model.exe", b"exe"),
            ("nr/licenses/a.txt", b"l"),
            ("vodka.exe", b"ignored"),
        ]);
        let sha = hash(Cursor::new(&good), MAX_DOWNLOAD).unwrap();
        assert!(extract_nr(Cursor::new(&good), root.path(), Some(&"0".repeat(64))).is_err());
        assert_eq!(
            extract_nr(Cursor::new(&good), root.path(), Some(&sha)).unwrap(),
            3
        );
        assert!(root.path().join("nr/vodka_nr.dll").is_file());
        assert!(root.path().join("nr/licenses/a.txt").is_file());
        assert!(!root.path().join("vodka.exe").exists());
        let status = status(root.path(), lookup("nr").unwrap());
        // A file that is not the library's PE build reads as another version.
        assert_eq!(status.mismatched, ["vodka_nr.dll"]);
        assert!(status.missing.is_empty());
        let evil = make_zip(&[("nr/../vodka.exe", b"x"), ("nr/vodka_nr.dll", b"dll")]);
        assert!(extract_nr(Cursor::new(&evil), root.path(), None).is_err());
        let empty = make_zip(&[("nr/readme.txt", b"x")]);
        assert!(extract_nr(Cursor::new(&empty), root.path(), None).is_err());
    }
}
