//! Which of FSR 4's models AMD's upscaler library runs (`LARP_FSR4_MODEL`),
//! an experiment, off (`auto`) unless set.
//!
//! `amd_fidelityfx_upscaler_dx12.dll` 4.1.2 carries four FSR 4 models, each
//! its own provider of the upscaler effect: FP8 (RX 9000), INT8 (RX 7000),
//! an INT8 model made for RX 6000, and a smaller INT8 model ("Lite") made
//! for integrated GPUs. The runtime asks each, in that order, whether it runs
//! on the device (`ffxProvider::IsSupported`, third slot of its vtable) and
//! takes the first that says yes. On older libraries (such as the shipped
//! FidelityFX SDK 2.4.0), nothing is patched and the runtime keeps its own
//! pick safely.
//!
//! Ported from `ka1qux/clancy-larp` v2.0.1
//! (`crates/clancy-gpu/src/fsr4model.rs`, GPL-3.0-or-later) and adapted for
//! Redline (`LARP_FSR4_MODEL`).

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed};

/// AMD GPU generation relevant to FSR 4 model selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AmdGen {
    Rdna2,
    Rdna3,
    Rdna4,
}

impl AmdGen {
    pub(crate) fn name(self) -> &'static str {
        match self {
            AmdGen::Rdna2 => "RDNA 2 (RX 6000)",
            AmdGen::Rdna3 => "RDNA 3 (RX 7000)",
            AmdGen::Rdna4 => "RDNA 4 (RX 9000)",
        }
    }

    pub(crate) fn host() -> Option<Self> {
        if larp_shader::emit::host_is_rdna4() {
            Some(AmdGen::Rdna4)
        } else if crate::host::host_is_rdna3() {
            Some(AmdGen::Rdna3)
        } else if larp_shader::emit::host_is_rdna2() {
            Some(AmdGen::Rdna2)
        } else {
            None
        }
    }
}

/// FSR 4's models in AMD's upscaler library, in the order its runtime asks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    Fp8,
    Int8,
    Int8Rdna2,
    Lite,
}

impl Model {
    const ALL: [Model; 4] = [Model::Fp8, Model::Int8, Model::Int8Rdna2, Model::Lite];

    /// The name in `LARP_FSR4_MODEL` and in the log.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Model::Fp8 => "fp8",
            Model::Int8 => "int8",
            Model::Int8Rdna2 => "int8-rdna2",
            Model::Lite => "lite",
        }
    }

    /// The run-time type name of the model's provider class in the library.
    fn type_name(self) -> &'static [u8] {
        match self {
            Model::Fp8 => b".?AVffxProvider_FSR4@@",
            Model::Int8 => b".?AVffxProvider_FSR4_Int8@@",
            Model::Int8Rdna2 => b".?AVffxProvider_FSR4_Int8_Navi2@@",
            Model::Lite => b".?AVffxProvider_FSR4Lite_Int8@@",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What `LARP_FSR4_MODEL` asks for: `Ok(None)` for the runtime's own pick
/// (unset, blank or `auto`), `Err` for an unknown word. FP8 is not offered:
/// it runs only where the runtime takes it by itself.
pub(crate) fn parse(value: Option<&str>) -> Result<Option<Model>, String> {
    let Some(value) = value.map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match value.as_str() {
        "0" | "auto" | "default" => Ok(None),
        "1" | "int8" => Ok(Some(Model::Int8)),
        "2" | "int8-rdna2" | "int8_rdna2" | "rdna2" => Ok(Some(Model::Int8Rdna2)),
        "3" | "lite" | "int8-lite" | "int8_lite" => Ok(Some(Model::Lite)),
        _ => Err(value),
    }
}

/// Whether a model can be asked for on this host: AMD's runtime on RX 6000,
/// RX 7000, or RX 9000.
pub(crate) fn applies(amd: bool, generation: Option<AmdGen>) -> bool {
    amd && matches!(generation, Some(AmdGen::Rdna2 | AmdGen::Rdna3 | AmdGen::Rdna4))
}

/// Whether the library's own no to `model` on a card of `generation` is kept.
pub(crate) fn keeps_amd_no(model: Model, generation: Option<AmdGen>) -> bool {
    match model {
        Model::Fp8 => true,
        Model::Int8 => generation == Some(AmdGen::Rdna2),
        Model::Int8Rdna2 | Model::Lite => false,
    }
}

/// The answer given for `provider`'s support check with `chosen` asked for.
/// `None` means the chosen model's own no is kept, so the choice is disarmed
/// and the runtime's own answer is returned.
pub(crate) fn steer(provider: Model, chosen: Model, amd_says: bool, keep_amd_no: bool) -> Option<bool> {
    if provider != chosen {
        return Some(false);
    }
    (amd_says || !keep_amd_no).then_some(true)
}

/// Whether a context creation that failed with an explicit model override
/// should retry once with the runtime's own pick.
pub(crate) fn retry_with_own_pick(made: bool, model_asked: bool) -> bool {
    !made && model_asked
}

/// Whether a library of this file version (`major.minor.patch`) has the four
/// providers in the known layout (4.1.2).
pub(crate) fn version_known(major: u16, minor: u16, patch: u16) -> bool {
    (major, minor, patch) == (4, 1, 2)
}

/// Finds a type descriptor's RVA by its MSVC RTTI name.
pub(crate) fn type_descriptor(data: &[u8], data_rva: u32, name: &[u8]) -> Option<u32> {
    let mut found = None;
    let mut from = 0;
    while let Some(at) = find(&data[from..], name).map(|p| p + from) {
        from = at + 1;
        if at < 16 || data.get(at + name.len()) != Some(&0) {
            continue;
        }
        let rva = data_rva.checked_add(u32::try_from(at - 16).ok()?)?;
        if rva % 8 != 0 {
            continue;
        }
        if found.replace(rva).is_some() {
            return None;
        }
    }
    found
}

/// Finds the unique complete object locator RVA for `descriptor`.
pub(crate) fn object_locator(data: &[u8], data_rva: u32, descriptor: u32) -> Option<u32> {
    let mut found = None;
    for at in (0..data.len().saturating_sub(23)).step_by(4) {
        if u32_at(data, at + 12) != Some(descriptor)
            || u32_at(data, at) != Some(1)
            || u32_at(data, at + 4) != Some(0)
        {
            continue;
        }
        let rva = data_rva.checked_add(u32::try_from(at).ok()?)?;
        if u32_at(data, at + 20) != Some(rva) {
            continue;
        }
        if found.replace(rva).is_some() {
            return None;
        }
    }
    found
}

/// Finds the unique vtable RVA whose `[-1]` slot points to `locator`.
pub(crate) fn table(data: &[u8], data_rva: u32, base: u64, locator: u32) -> Option<u32> {
    let want = base.checked_add(u64::from(locator))?;
    let mut found = None;
    let start = (8 - data_rva as usize % 8) % 8;
    for at in (start..data.len().saturating_sub(7)).step_by(8) {
        if u64_at(data, at) != Some(want) {
            continue;
        }
        let rva = data_rva.checked_add(u32::try_from(at + 8).ok()?)?;
        if found.replace(rva).is_some() {
            return None;
        }
    }
    found
}

/// The first model whose support check answered yes.
pub(crate) fn taken(answers: [Option<bool>; 4]) -> Option<Model> {
    Model::ALL.into_iter().find(|m| answers[m.index()] == Some(true))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let (&first, rest) = needle.split_first()?;
    let mut at = 0;
    while at + needle.len() <= hay.len() {
        let next = hay[at..=hay.len() - needle.len()].iter().position(|&b| b == first)? + at;
        if &hay[next + 1..next + needle.len()] == rest {
            return Some(next);
        }
        at = next + 1;
    }
    None
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

static CHOSEN: AtomicU8 = AtomicU8::new(0);
static KEEP_AMD_NO: AtomicBool = AtomicBool::new(false);
static REQUESTED: AtomicBool = AtomicBool::new(false);
static ROW: AtomicU8 = AtomicU8::new(0);
static ORIGINAL: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static TABLES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static LAST: [AtomicU8; 4] = [const { AtomicU8::new(0) }; 4];
static ASKED: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static PATCHED: AtomicBool = AtomicBool::new(false);
static FALLBACK_REASON: OnceLock<String> = OnceLock::new();

type IsSupported = unsafe extern "C" fn(provider: *const c_void, device: *mut c_void) -> bool;

unsafe extern "C" fn is_supported<const M: usize>(provider: *const c_void, device: *mut c_void) -> bool {
    let original = ORIGINAL[M].load(Relaxed);
    let amd_says = if original == 0 {
        false
    } else {
        // SAFETY: the library's original vtable slot captured before replacement.
        unsafe { std::mem::transmute::<usize, IsSupported>(original)(provider, device) }
    };
    let answer = match CHOSEN.load(Relaxed) {
        0 => amd_says,
        chosen => match steer(
            Model::ALL[M],
            Model::ALL[usize::from(chosen - 1)],
            amd_says,
            KEEP_AMD_NO.load(Relaxed),
        ) {
            Some(answer) => answer,
            None => {
                let _ = CHOSEN.compare_exchange(chosen, 0, Relaxed, Relaxed);
                amd_says
            }
        },
    };
    LAST[M].store(1 | u8::from(amd_says) << 1 | u8::from(answer) << 2, Relaxed);
    ASKED[M].fetch_add(1, Relaxed);
    answer
}

const HOOKS: [IsSupported; 4] = [
    is_supported::<0>,
    is_supported::<1>,
    is_supported::<2>,
    is_supported::<3>,
];

const LIBRARY: &str = "amd_fidelityfx_upscaler_dx12.dll";

/// The model currently installed, if any.
pub(crate) fn chosen() -> Option<Model> {
    match CHOSEN.load(Relaxed) {
        0 => None,
        m => Some(Model::ALL[usize::from(m - 1)]),
    }
}

fn arm(model: Model, keep_amd_no: bool) {
    KEEP_AMD_NO.store(keep_amd_no, Relaxed);
    CHOSEN.store(model.index() as u8 + 1, Relaxed);
}

/// Gives up the override for the rest of the run so the runtime uses its own pick.
pub(crate) fn disarm() {
    CHOSEN.store(0, Relaxed);
}

/// Sets the model requested by F10 / `settings.ini` (`fsr4_model`):
/// `0` / `None` = auto, `1` = `int8`, `2` = `int8-rdna2`, `3` = `lite`.
/// `LARP_FSR4_MODEL`, when set, takes precedence.
pub fn ask(value: Option<u32>) {
    let next = value.map_or(0, |v| v.min(3) as u8);
    ROW.store(next, Relaxed);
    if PATCHED.load(Relaxed) && std::env::var_os("LARP_FSR4_MODEL").is_none_or(|v| v.is_empty()) {
        match from_row(next) {
            Some(model) => {
                REQUESTED.store(true, Relaxed);
                arm(model, keeps_amd_no(model, AmdGen::host()));
            }
            None => disarm(),
        }
    }
}

pub(crate) fn from_row(value: u8) -> Option<Model> {
    match value {
        1 => Some(Model::Int8),
        2 => Some(Model::Int8Rdna2),
        3 => Some(Model::Lite),
        _ => None,
    }
}

/// Resolves the requested model from `LARP_FSR4_MODEL` (if non-empty) or the
/// settings row value.
pub(crate) fn wanted(variable: Option<&str>, row: u8) -> (Result<Option<Model>, String>, &'static str) {
    match variable.filter(|v| !v.trim().is_empty()) {
        Some(v) => (parse(Some(v)), "LARP_FSR4_MODEL"),
        None => (Ok(from_row(row)), "the settings' fsr4_model"),
    }
}

/// Human-readable status line for the F10 menu.
pub fn status() -> String {
    let asked = match wanted(std::env::var("LARP_FSR4_MODEL").ok().as_deref(), ROW.load(Relaxed)).0 {
        Ok(Some(m)) => m.name(),
        Ok(None) => "auto",
        Err(_) => "auto (invalid env)",
    };
    if let Some(reason) = FALLBACK_REASON.get() {
        format!("Asked: {asked}; fallback to runtime default ({reason}).")
    } else if let Some(active) = chosen() {
        format!("Asked: {asked}; override armed: {} (taken when FSR 4 context is created).", active.name())
    } else {
        format!("Asked: {asked}; runtime default (experimental, needs FSR 4.1.2 DLL).")
    }
}

enum NotApplied {
    Version(String),
    Other(String),
}

impl From<String> for NotApplied {
    fn from(why: String) -> Self {
        NotApplied::Other(why)
    }
}

impl From<&str> for NotApplied {
    fn from(why: &str) -> Self {
        NotApplied::Other(why.to_owned())
    }
}

/// Reads `LARP_FSR4_MODEL` / `fsr4_model` and patches AMD's loaded upscaler DLL
/// once if it is a known `4.1.2` build on RX 6000/7000/9000. On any other DLL
/// (including shipped SDK 2.4.0), records the fallback reason and leaves the
/// runtime untouched.
pub(crate) fn install() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let (wanted, by) = wanted(
            std::env::var("LARP_FSR4_MODEL").ok().as_deref(),
            ROW.load(Relaxed),
        );
        let asked = match wanted {
            Ok(Some(model)) => {
                REQUESTED.store(true, Relaxed);
                tracing::info!(asked = model.name(), by, "FSR 4 model: asked for");
                model
            }
            Ok(None) => return,
            Err(word) => {
                tracing::warn!(
                    value = %word,
                    "FSR 4 model: LARP_FSR4_MODEL is not auto, int8, int8-rdna2 or lite; runtime default kept"
                );
                return;
            }
        };
        let amd = larp_shader::emit::host_is_amd();
        let generation = AmdGen::host();
        if !applies(amd, generation) {
            let msg = format!(
                "not on AMD RX 6000/7000/9000 (amd={amd}, card={})",
                generation.map_or("unknown", AmdGen::name)
            );
            let _ = FALLBACK_REASON.set(msg.clone());
            tracing::warn!(asked = asked.name(), "FSR 4 model: not applied ({msg}); runtime default kept");
            return;
        }
        match patch(asked) {
            Ok(line) => {
                PATCHED.store(true, Relaxed);
                let keep_amd_no = keeps_amd_no(asked, generation);
                arm(asked, keep_amd_no);
                tracing::info!(
                    asked = asked.name(),
                    card = generation.map_or("?", AmdGen::name),
                    keep_amd_no,
                    "FSR 4 model: {line}"
                );
            }
            Err(NotApplied::Version(why)) => {
                let _ = FALLBACK_REASON.set(why.clone());
                tracing::info!(
                    asked = asked.name(),
                    "FSR 4 model: ignored ({why}); runtime default kept"
                );
            }
            Err(NotApplied::Other(why)) => {
                let _ = FALLBACK_REASON.set(why.clone());
                tracing::warn!(
                    asked = asked.name(),
                    "FSR 4 model: not applied ({why}); runtime default kept"
                );
            }
        }
    });
}

fn patch(asked: Model) -> Result<String, NotApplied> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let wide: Vec<u16> = LIBRARY.encode_utf16().chain(Some(0)).collect();
    // SAFETY: NUL-terminated library name; does not add a refcount.
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) } as usize;
    if module == 0 {
        return Err(format!("{LIBRARY} is not loaded").into());
    }
    let path = module_path(module);
    let (major, minor, patch_no, build) =
        file_version(&path).ok_or_else(|| format!("{path}: no file version"))?;
    if !version_known(major, minor, patch_no) {
        return Err(NotApplied::Version(format!(
            "DLL is {major}.{minor}.{patch_no}.{build}; needs 4.1.2"
        )));
    }
    let image = Image::of(module).ok_or("PE headers could not be read")?;
    let mut tables = [0usize; 4];
    for model in Model::ALL {
        let rva = image
            .table_of(model.type_name())
            .ok_or_else(|| format!("{path}: the {} provider was not found", model.name()))?;
        let address = module + rva as usize;
        for slot in 0..4 {
            // SAFETY: readable section entry validated by `table_of`.
            let target = unsafe { (address as *const usize).add(slot).read() };
            if !target.checked_sub(module).is_some_and(|rva| image.in_code(rva)) {
                return Err(format!("{path}: the {} provider's slot {slot} is not code", model.name()).into());
            }
        }
        tables[model.index()] = address;
    }
    for model in Model::ALL {
        let slot = (tables[model.index()] as *mut usize).wrapping_add(2);
        // SAFETY: third vtable slot (`IsSupported`) validated above.
        let original = unsafe { slot.read() };
        ORIGINAL[model.index()].store(original, Relaxed);
        TABLES[model.index()].store(tables[model.index()], Relaxed);
        if let Err(why) = write_slot(slot, HOOKS[model.index()] as usize) {
            return Err(format!(
                "the {} provider's support check could not be replaced: {why}",
                model.name()
            )
            .into());
        }
    }
    Ok(format!(
        "{} armed on {path} ({major}.{minor}.{patch_no}.{build})",
        asked.name()
    ))
}

fn write_slot(slot: *mut usize, value: usize) -> Result<(), String> {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    let mut old = 0u32;
    // SAFETY: single vtable slot in the mapped DLL image.
    if unsafe { VirtualProtect(slot.cast(), size_of::<usize>(), PAGE_READWRITE, &mut old) } == 0 {
        return Err("VirtualProtect refused".to_owned());
    }
    // SAFETY: aligned writable pointer.
    unsafe { (*slot.cast::<AtomicUsize>()).store(value, Relaxed) };
    let mut back = 0u32;
    // SAFETY: restore original protection.
    if unsafe { VirtualProtect(slot.cast(), size_of::<usize>(), old, &mut back) } == 0 {
        tracing::warn!(
            slot = format_args!("{:#x}", slot as usize),
            protection = format_args!("{old:#x}"),
            "FSR 4 model: failed to restore vtable page protection"
        );
    }
    Ok(())
}

pub(crate) fn asked_so_far() -> [u32; 4] {
    std::array::from_fn(|i| ASKED[i].load(Relaxed))
}

fn answers_since(before: [u32; 4]) -> [Option<bool>; 4] {
    std::array::from_fn(|i| {
        let last = LAST[i].load(Relaxed);
        (ASKED[i].load(Relaxed) != before[i] && last & 1 != 0).then_some(last & 4 != 0)
    })
}

pub(crate) fn report(asked: Model, before: [u32; 4]) -> String {
    let answers = answers_since(before);
    let chosen_model = taken(answers).map_or("runtime default / non-FSR4", Model::name);
    let checks = Model::ALL
        .iter()
        .map(|m| {
            let last = LAST[m.index()].load(Relaxed);
            let amd = if last & 1 == 0 {
                "-"
            } else if last & 2 != 0 {
                "yes"
            } else {
                "no"
            };
            let ours = match answers[m.index()] {
                None => "not asked",
                Some(true) => "yes",
                Some(false) => "no",
            };
            format!("{} (AMD {amd}, given {ours})", m.name())
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("asked {}, took {chosen_model}; support checks: {checks}", asked.name())
}

fn readable(protect: u32) -> bool {
    use windows_sys::Win32::System::Memory::{
        PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
        PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
    };
    protect & PAGE_GUARD == 0
        && matches!(
            protect & 0xFF,
            PAGE_READONLY
                | PAGE_READWRITE
                | PAGE_WRITECOPY
                | PAGE_EXECUTE_READ
                | PAGE_EXECUTE_READWRITE
                | PAGE_EXECUTE_WRITECOPY
        )
}

struct Image {
    base: usize,
    sections: Vec<(u32, u32, bool)>,
}

impl Image {
    fn of(base: usize) -> Option<Image> {
        // SAFETY: loaded module headers are readable while mapped.
        unsafe {
            let header = base as *const u8;
            if header.cast::<u16>().read_unaligned() != 0x5A4D {
                return None;
            }
            let nt = header.add(header.add(0x3C).cast::<u32>().read_unaligned() as usize);
            if nt.cast::<u32>().read_unaligned() != 0x4550 {
                return None;
            }
            let count = nt.add(6).cast::<u16>().read_unaligned() as usize;
            let optional_size = nt.add(20).cast::<u16>().read_unaligned() as usize;
            let table = nt.add(24 + optional_size);
            let sections = (0..count)
                .map(|i| {
                    let s = table.add(i * 40);
                    let size = s.add(8).cast::<u32>().read_unaligned();
                    let rva = s.add(12).cast::<u32>().read_unaligned();
                    let flags = s.add(36).cast::<u32>().read_unaligned();
                    (rva, size, flags & 0x2000_0000 != 0)
                })
                .collect();
            Some(Image { base, sections })
        }
    }

    fn in_code(&self, rva: usize) -> bool {
        self.sections
            .iter()
            .any(|&(start, size, exec)| exec && rva >= start as usize && rva < start as usize + size as usize)
    }

    fn data(&self) -> impl Iterator<Item = (u32, &[u8])> + '_ {
        self.sections.iter().filter(|s| !s.2 && s.1 > 0).filter_map(|&(rva, size, _)| {
            let start = self.base + rva as usize;
            let mut at = start;
            while at < start + size as usize {
                let next = region_end(at)?;
                at = next;
            }
            // SAFETY: every page in the section was verified committed and readable.
            Some((rva, unsafe {
                std::slice::from_raw_parts(start as *const u8, size as usize)
            }))
        })
    }

    fn table_of(&self, name: &[u8]) -> Option<u32> {
        let sections: Vec<(u32, &[u8])> = self.data().collect();
        let descriptor = unique(sections.iter().map(|&(rva, bytes)| type_descriptor(bytes, rva, name)))?;
        let locator = unique(sections.iter().map(|&(rva, bytes)| object_locator(bytes, rva, descriptor)))?;
        unique(sections.iter().map(|&(rva, bytes)| table(bytes, rva, self.base as u64, locator)))
    }
}

fn unique(found: impl Iterator<Item = Option<u32>>) -> Option<u32> {
    let mut found = found.flatten();
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn region_end(address: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: queries this process's address space into stack storage.
    if unsafe { VirtualQuery(address as *const c_void, &mut info, size_of_val(&info)) } == 0 {
        return None;
    }
    (info.State == MEM_COMMIT && readable(info.Protect))
        .then(|| (info.BaseAddress as usize).saturating_add(info.RegionSize))
}

fn module_path(module: usize) -> String {
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buffer = vec![0u16; 1024];
    // SAFETY: loaded module handle and valid buffer.
    let n = unsafe { GetModuleFileNameW(module as _, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    String::from_utf16_lossy(&buffer[..n.min(buffer.len())])
}

fn file_version(path: &str) -> Option<(u16, u16, u16, u16)> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    // SAFETY: NUL-terminated path.
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: buffer allocated to `size`.
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let mut info: *mut c_void = std::ptr::null_mut();
    let mut len = 0u32;
    let root = [u16::from(b'\\'), 0];
    // SAFETY: `info` points into `data`.
    if unsafe { VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) } == 0
        || info.is_null()
        || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }
    // SAFETY: length checked above.
    let fixed = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    Some((
        (fixed.dwFileVersionMS >> 16) as u16,
        (fixed.dwFileVersionMS & 0xFFFF) as u16,
        (fixed.dwFileVersionLS >> 16) as u16,
        (fixed.dwFileVersionLS & 0xFFFF) as u16,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_known_names_and_numbers() {
        assert_eq!(parse(None), Ok(None));
        assert_eq!(parse(Some("")), Ok(None));
        assert_eq!(parse(Some("auto")), Ok(None));
        assert_eq!(parse(Some("default")), Ok(None));
        assert_eq!(parse(Some("0")), Ok(None));
        assert_eq!(parse(Some("int8")), Ok(Some(Model::Int8)));
        assert_eq!(parse(Some("1")), Ok(Some(Model::Int8)));
        assert_eq!(parse(Some("int8-rdna2")), Ok(Some(Model::Int8Rdna2)));
        assert_eq!(parse(Some("rdna2")), Ok(Some(Model::Int8Rdna2)));
        assert_eq!(parse(Some("2")), Ok(Some(Model::Int8Rdna2)));
        assert_eq!(parse(Some("lite")), Ok(Some(Model::Lite)));
        assert_eq!(parse(Some("int8-lite")), Ok(Some(Model::Lite)));
        assert_eq!(parse(Some("3")), Ok(Some(Model::Lite)));
        assert_eq!(parse(Some("fp8")), Err("fp8".to_owned()));
        assert_eq!(parse(Some("bogus")), Err("bogus".to_owned()));
    }

    #[test]
    fn wanted_prefers_env_over_settings_row() {
        assert_eq!(wanted(Some("lite"), 1), (Ok(Some(Model::Lite)), "LARP_FSR4_MODEL"));
        assert_eq!(wanted(Some("auto"), 3), (Ok(None), "LARP_FSR4_MODEL"));
        assert_eq!(wanted(Some("  "), 2), (Ok(Some(Model::Int8Rdna2)), "the settings' fsr4_model"));
        assert_eq!(wanted(None, 0), (Ok(None), "the settings' fsr4_model"));
    }

    #[test]
    fn only_4_1_2_is_patched() {
        assert!(version_known(4, 1, 2));
        assert!(!version_known(2, 4, 0));
        assert!(!version_known(4, 1, 1));
        assert!(!version_known(4, 1, 3));
        assert!(!version_known(4, 2, 0));
    }

    #[test]
    fn steer_and_retry_behave_safely() {
        assert_eq!(steer(Model::Lite, Model::Lite, false, false), Some(true));
        assert_eq!(steer(Model::Int8, Model::Lite, true, false), Some(false));
        assert_eq!(steer(Model::Int8, Model::Int8, false, true), None);
        assert!(retry_with_own_pick(false, true));
        assert!(!retry_with_own_pick(true, true));
        assert!(!retry_with_own_pick(false, false));
    }

    #[test]
    fn rtti_vtable_lookup_finds_unique_table() {
        let base = 0x1_8000_0000u64;
        let name = Model::Lite.type_name();
        let data_rva = 0x4000u32;
        let mut data = vec![0u8; 0x100];
        let desc_at = 0x40;
        data[desc_at + 16..desc_at + 16 + name.len()].copy_from_slice(name);
        let descriptor = data_rva + desc_at as u32;
        let rdata_rva = 0x2000u32;
        let mut rdata = vec![0u8; 0x100];
        let loc_at = 0x20;
        let locator = rdata_rva + loc_at as u32;
        for (off, v) in [(0, 1u32), (4, 0), (8, 0), (12, descriptor), (16, 0x2100), (20, locator)] {
            rdata[loc_at + off..loc_at + off + 4].copy_from_slice(&v.to_le_bytes());
        }
        rdata[0x78..0x80].copy_from_slice(&(base + u64::from(locator)).to_le_bytes());
        assert_eq!(type_descriptor(&data, data_rva, name), Some(0x4040));
        assert_eq!(object_locator(&rdata, rdata_rva, descriptor), Some(0x2020));
        assert_eq!(table(&rdata, rdata_rva, base, locator), Some(0x2080));
        assert_eq!(type_descriptor(&data, data_rva, Model::Fp8.type_name()), None);
    }
}
