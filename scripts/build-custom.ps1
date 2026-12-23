<#
.SYNOPSIS
Builds Redline (redline.exe) from the current vodka-rdna checkout and deploys it
to an isolated runtime directory (default: G:\victory_ports\redline) along with
play-redline.ps1, without renaming upstream Rust crates/binaries.
#>
[CmdletBinding()]
param(
    [string]$OutDir = 'G:\victory_ports\redline',
    [string]$ExeName = 'redline.exe',
    [string]$LauncherExeName = 'redline-launcher.exe',
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [switch]$SkipBuild,
    [switch]$BuildLauncher,
    [switch]$LauncherOnly,
    [switch]$PgoGenerate,
    [string]$PgoDataDir = '',
    [switch]$PgoMerge,
    [switch]$PgoMergeOnly,
    [string]$PgoProfile = '',
    [switch]$PgoFatLto
)

$ErrorActionPreference = 'Stop'

function Find-Dxc {
    if ($env:DXC) {
        $command = Get-Command -Name $env:DXC -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if (-not $command) { throw "DXC points to '$env:DXC', which could not be found." }
        return $command.Source
    }

    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    foreach ($root in @($kits, 'C:\VulkanSDK')) {
        $relativeDxc = if ($root -eq $kits) { 'x64\dxc.exe' } else { 'Bin\dxc.exe' }
        $versions = Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
            Where-Object Name -Match '^\d+\.\d+(\.\d+){0,2}$' |
            Sort-Object { [version]$_.Name } -Descending
        foreach ($version in $versions) {
            $candidate = Join-Path $version.FullName $relativeDxc
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
        }
    }

    $command = Get-Command -Name dxc.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($command) { return $command.Source }
    throw 'DXC could not be found. Install the Windows or Vulkan SDK, or set DXC to dxc.exe.'
}

function Find-LlvmProfdata {
    if ($env:LLVM_PROFDATA) {
        $command = Get-Command -Name $env:LLVM_PROFDATA -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if (-not $command) { throw "LLVM_PROFDATA points to '$env:LLVM_PROFDATA', which could not be found." }
        return $command.Source
    }

    $command = Get-Command -Name llvm-profdata.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($command) { return $command.Source }

    $sysroot = (& rustc --print sysroot 2>$null).Trim()
    $hostLine = (& rustc -vV 2>$null | Select-String '^host:').Line
    if ($sysroot -and $hostLine) {
        $hostTriple = $hostLine.Split(':')[1].Trim()
        $candidate = Join-Path $sysroot "lib\rustlib\$hostTriple\bin\llvm-profdata.exe"
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }

    foreach ($candidate in @(
        'C:\Program Files\LLVM\bin\llvm-profdata.exe',
        'C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\Llvm\x64\bin\llvm-profdata.exe',
        'C:\Program Files\Microsoft Visual Studio\2022\BuildTools\VC\Tools\Llvm\x64\bin\llvm-profdata.exe'
    )) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }

    throw 'llvm-profdata.exe could not be found. Run: rustup component add llvm-tools (or install LLVM / set LLVM_PROFDATA).'
}

function Invoke-PgoMerge([string]$RawDir, [string]$OutProfile) {
    $profdata = Find-LlvmProfdata
    if (-not (Test-Path -LiteralPath $RawDir -PathType Container)) {
        throw "PGO raw data directory '$RawDir' does not exist. Run the -PgoGenerate build first and exit the game cleanly."
    }
    $rawFiles = @(Get-ChildItem -LiteralPath $RawDir -Filter '*.profraw' -File -ErrorAction SilentlyContinue)
    if ($rawFiles.Count -eq 0) {
        throw "No .profraw files found in '$RawDir'. Play 3-5 minutes with the -PgoGenerate build and close the game cleanly."
    }
    $profileParent = Split-Path -Parent $OutProfile
    if ($profileParent) {
        New-Item -ItemType Directory -Force -Path $profileParent | Out-Null
    }
    Write-Host "Using llvm-profdata: $profdata"
    Write-Host "Merging $($rawFiles.Count) .profraw file(s) from '$RawDir' -> '$OutProfile'"
    $rawPaths = @($rawFiles | ForEach-Object { $_.FullName })
    & $profdata merge -o $OutProfile @rawPaths
    if ($LASTEXITCODE -ne 0) { throw "llvm-profdata merge failed with exit code $LASTEXITCODE." }
    $info = Get-Item -LiteralPath $OutProfile
    Write-Host "Merged PGO profile: $OutProfile ($($info.Length) bytes)"
}

function Invoke-Build([string]$Dir, [hashtable]$Env, [scriptblock]$Command) {
    $previous = @{}
    foreach ($name in $Env.Keys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $Env[$name], 'Process')
    }
    Push-Location -LiteralPath $Dir
    $ErrorActionPreference = 'Continue'
    try {
        & $Command
        if ($LASTEXITCODE -ne 0) { throw "Build step in '$Dir' failed with exit code $LASTEXITCODE." }
    } finally {
        Pop-Location
        foreach ($name in $previous.Keys) {
            [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
        }
    }
}

$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
if (-not $TargetDir) { $TargetDir = Join-Path $repo 'target' }
$TargetDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)

# Guard against accidentally writing into sibling ports/runtime installs.
$forbidden = @('vodka-rdna-custom', 'vodka-0.7.7', 'Nextena')
$outLeaf = Split-Path -Leaf $OutDir
if ($forbidden -contains $outLeaf) {
    throw "Refusing to deploy into protected folder '$OutDir'."
}

$targetTriple = 'x86_64-pc-windows-msvc'
$builtExe = Join-Path $TargetDir "$targetTriple\release\vodka.exe"

if (-not $PgoDataDir) { $PgoDataDir = Join-Path $OutDir 'pgo-data' }
$PgoDataDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PgoDataDir)
if ($PgoMergeOnly) { $PgoMerge = $true }
$usePgo = [bool]$PgoProfile -or ($PgoMerge -and -not $PgoMergeOnly)
if ($PgoGenerate -and $usePgo) {
    throw 'Cannot combine -PgoGenerate with -PgoProfile or -PgoMerge.'
}
if ($PgoGenerate -and $PgoMergeOnly) {
    throw 'Cannot combine -PgoGenerate with -PgoMergeOnly.'
}
if ($PgoMerge -and -not $PgoProfile) {
    $PgoProfile = Join-Path $PgoDataDir 'redline.profdata'
}
if ($PgoProfile) {
    $PgoProfile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PgoProfile)
}
if ($PgoMerge) {
    Invoke-PgoMerge -RawDir $PgoDataDir -OutProfile $PgoProfile
    if ($PgoMergeOnly) { exit 0 }
}

$rustFlags = '-C target-cpu=x86-64-v3'
$pgoMode = 'off'
$ltoMode = 'fat'
$cguCount = '1'
if ($PgoGenerate) {
    New-Item -ItemType Directory -Force -Path $PgoDataDir | Out-Null
    $pgoGenPath = $PgoDataDir.Replace('\', '/')
    $rustFlags = "-C target-cpu=x86-64-v3 -C profile-generate=$pgoGenPath -C llvm-args=-vp-counters-per-site=4 --cfg pgo_generate"
    $pgoMode = "generate ($PgoDataDir)"
} elseif ($usePgo) {
    if (-not (Test-Path -LiteralPath $PgoProfile -PathType Leaf)) {
        throw "PGO profile not found at '$PgoProfile'. Pass -PgoMerge or run -PgoMergeOnly first."
    }
    $pgoUsePath = $PgoProfile.Replace('\', '/')
    $rustFlags = "-C target-cpu=x86-64-v3 -C profile-use=$pgoUsePath -C llvm-args=-pgo-warn-missing-function"
    if (-not $PgoFatLto) {
        $ltoMode = 'thin'
        $cguCount = '16'
    }
    $pgoMode = "use ($PgoProfile, lto=$ltoMode, cgu=$cguCount)"
}

$destExe = Join-Path $OutDir $ExeName
$commit = (& git -C $repo rev-parse HEAD 2>$null)
$buildId = $null
if ($LauncherOnly -and (Test-Path -LiteralPath $destExe -PathType Leaf)) {
    $existingText = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($destExe))
    if ($existingText -match 'REDLINE-BUILD-ID:([0-9a-zA-Z\-]+);') {
        $buildId = $Matches[1]
        Write-Host "Reusing deployed core Build ID: $buildId"
    }
}
if (-not $buildId) {
    if ($commit -match '^[0-9a-f]{40}$') {
        $buildId = $commit.Substring(0, 12) + '-' + (Get-Date).ToUniversalTime().ToString('yyyyMMddHHmmss')
    } else {
        $buildId = 'dev'
    }
}

if (-not $SkipBuild -and -not $LauncherOnly) {
    $dxc = Find-Dxc
    & $dxc -help | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "DXC failed to start at '$dxc'." }
    Write-Host "Using DXC: $dxc"
    Write-Host "Building larp (x86-64-v3, lto=$ltoMode, cgu=$cguCount, pgo=$pgoMode), build ID: $buildId"

    Invoke-Build $repo @{
        DXC = $dxc
        RUSTFLAGS = $rustFlags
        CARGO_ENCODED_RUSTFLAGS = $null
        CARGO_TARGET_DIR = $TargetDir
        CARGO_PROFILE_RELEASE_LTO = $ltoMode
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $cguCount
        REDLINE_BUILD_ID = $buildId
        VODKA_BUILD_ID = $buildId
    } { cargo build --release --locked -p larp --target $targetTriple }
}

New-Item -ItemType Directory -Force -Path $OutDir, (Join-Path $OutDir 'scripts'), (Join-Path $OutDir 'licenses') | Out-Null

if (-not $LauncherOnly) {
    if (-not (Test-Path -LiteralPath $builtExe -PathType Leaf)) {
        throw "Built executable missing at '$builtExe'."
    }
    Copy-Item -LiteralPath $builtExe -Destination $destExe -Force

    if ($buildId -ne 'dev') {
        $exeText = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($destExe))
        if ($exeText -notmatch [regex]::Escape("REDLINE-BUILD-ID:$buildId;")) {
            throw "Deployed executable '$destExe' does not contain expected stamp 'REDLINE-BUILD-ID:$buildId;'."
        }
    }
}

# GPL-3.0 license, third-party notices, and runtime download helper.
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $OutDir 'LICENSE') -Force
Copy-Item -LiteralPath (Join-Path $repo 'scripts\get-runtimes.ps1') -Destination (Join-Path $OutDir 'scripts\get-runtimes.ps1') -Force
Copy-Item -LiteralPath (Join-Path $repo 'scripts\shader-pack.sha256') -Destination (Join-Path $OutDir 'scripts\shader-pack.sha256') -Force
Copy-Item -LiteralPath (Join-Path $repo 'crates\larp-gpu\d3d12ma\LICENSE.txt') -Destination (Join-Path $OutDir 'licenses\D3D12MA-LICENSE.txt') -Force
Copy-Item -LiteralPath (Join-Path $repo 'crates\larp-gpu\d3d12ma\NOTICES.txt') -Destination (Join-Path $OutDir 'licenses\D3D12MA-NOTICES.txt') -Force
Copy-Item -LiteralPath (Join-Path $repo 'crates\larp-ultrawide\CREDITS.txt') -Destination (Join-Path $OutDir 'licenses\VI-Ultrawide-CREDITS.txt') -Force

# Isolated launcher script (does not share AppData/data/cache with vodka-rdna-custom).
$playScript = @'
<#
.SYNOPSIS
Starts the game with Redline (redline.exe) using isolated data and cache folders.
.PARAMETER Game
Game folder (containing MicrosoftGame.config) or game executable. Remembered in play-redline.txt.
.PARAMETER Console
series-s (default, recommended for 8 GB VRAM) or series-x.
.PARAMETER Resolution
Output size, default 1920x1080 (e.g. 1280x720, 1920x1080, 2560x1440).
.PARAMETER FrameRate
Optional frame rate cap (default 60).
.PARAMETER StreamBudget
Streaming category budget in MiB (default 2000 for 8 GB VRAM; 0 uses auto).
.PARAMETER CardBudget
Optional VRAM card budget cap in MiB (passed via --card-budget).
.PARAMETER WithXeSS
Also download Intel XeSS runtime if missing.
.PARAMETER Diagnose
Enable D3D12 DRED auto breadcrumbs/page faults and save output to logs\redline-<timestamp>.log.
.PARAMETER SkipRuntimeCheck
Skip checking/downloading shaders, D3D12 Agility SDK, and FSR runtimes.
#>
[CmdletBinding()]
param(
    [string]$Game,
    [ValidateSet('series-x', 'series-s')] [string]$Console = 'series-s',
    [string]$Resolution = '1920x1080',
    [ValidateRange(20, 240)] [int]$FrameRate = 60,
    [int]$StreamBudget = 2000,
    [int]$CardBudget = 0,
    [switch]$WithXeSS,
    [switch]$Diagnose,
    [switch]$SkipRuntimeCheck
)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$exe = Join-Path $here 'redline.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "redline.exe is not beside this script ($here)." }

$note = Join-Path $here 'play-redline.txt'
if (-not $Game -and (Test-Path -LiteralPath $note -PathType Leaf)) { $Game = (Get-Content -LiteralPath $note -TotalCount 1).Trim() }
if (-not $Game) { $Game = (Read-Host 'The folder of your copy of the game').Trim('"', ' ') }
if (Test-Path -LiteralPath $Game -PathType Container) {
    $manifest = Join-Path $Game 'MicrosoftGame.config'
    if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { throw "No MicrosoftGame.config in '$Game'. Give the game's folder." }
    $named = [regex]::Match((Get-Content -LiteralPath $manifest -Raw), '<Executable\s[^>]*?Name\s*=\s*["'']([^"''/\\:]+\.exe)["'']', 'IgnoreCase')
    if (-not $named.Success) { throw "MicrosoftGame.config in '$Game' names no executable." }
    $Game = Join-Path $Game $named.Groups[1].Value
}
if (-not (Test-Path -LiteralPath $Game -PathType Leaf)) { throw "No game at '$Game'." }
Set-Content -LiteralPath $note -Value $Game -Encoding utf8

if (-not $SkipRuntimeCheck) {
    $getRuntimes = Join-Path $here 'scripts\get-runtimes.ps1'
    try {
        & $getRuntimes -Destination $here -Components Shaders
    } catch {
        $shaderDir = Join-Path $here 'shader-replace'
        if ((Test-Path -LiteralPath $shaderDir -PathType Container) -and (Get-ChildItem -LiteralPath $shaderDir -Filter '*.dxil' -File -ErrorAction SilentlyContinue | Select-Object -First 1)) {
            Write-Warning "Could not check latest OG VODKA shaders ($($_.Exception.Message)); continuing with local shader-replace/."
        } else {
            throw
        }
    }

    $need = @()
    if (-not (Test-Path -LiteralPath (Join-Path $here 'D3D12\D3D12Core.dll'))) { $need += 'D3D12' }
    if (-not (Test-Path -LiteralPath (Join-Path $here 'fsr\amd_fidelityfx_loader_dx12.dll'))) { $need += 'FSR' }
    if ($WithXeSS -and -not (Test-Path -LiteralPath (Join-Path $here 'xess\libxess.dll'))) { $need += 'XeSS' }
    if ($need) {
        Write-Host "Downloading $($need -join ', ')..."
        & $getRuntimes -Destination $here -Components $need
    }
}

$dataDir = if ($env:LARP_DATA_DIR) { $env:LARP_DATA_DIR } else { Join-Path $here 'data' }
$cacheDir = if ($env:LARP_CACHE_DIR) { $env:LARP_CACHE_DIR } else { Join-Path $here 'cache' }
$fsrDir = Join-Path $here 'fsr'
$xessDir = Join-Path $here 'xess'

$names = 'LARP_DATA_DIR', 'LARP_CACHE_DIR', 'LARP_FSR_PATH', 'LARP_XESS_PATH', 'LARP_RESOLUTION', 'LARP_FRAME_RATE', 'LARP_D3D12_DRED'
$saved = @{}
foreach ($k in $names) { $saved[$k] = [Environment]::GetEnvironmentVariable($k, 'Process') }
try {
    $env:LARP_DATA_DIR = $dataDir
    $env:LARP_CACHE_DIR = $cacheDir
    if (-not $env:LARP_FSR_PATH) { $env:LARP_FSR_PATH = $fsrDir }
    if (-not $env:LARP_XESS_PATH -and (Test-Path -LiteralPath (Join-Path $xessDir 'libxess.dll'))) { $env:LARP_XESS_PATH = $xessDir }
    if ($Resolution) { $env:LARP_RESOLUTION = $Resolution }
    if ($PSBoundParameters.ContainsKey('FrameRate') -or -not $env:LARP_FRAME_RATE) { $env:LARP_FRAME_RATE = "$FrameRate" }
    if ($Diagnose -and -not $env:LARP_D3D12_DRED) { $env:LARP_D3D12_DRED = 'auto' }

    New-Item -ItemType Directory -Force -Path $env:LARP_DATA_DIR, $env:LARP_CACHE_DIR | Out-Null

    $argsList = @('run', $Game, '--execute', '--console', $Console)
    if ($StreamBudget -gt 0) { $argsList += @('--stream-budget', "$StreamBudget") }
    if ($CardBudget -gt 0) { $argsList += @('--card-budget', "$CardBudget") }

    Write-Host "Redline mode : $Console @ $Resolution (cap ${FrameRate} FPS, stream budget: $StreamBudget MiB)"
    Write-Host "Redline data : $env:LARP_DATA_DIR"
    Write-Host "Redline cache: $env:LARP_CACHE_DIR"
    if ($Diagnose) {
        $logsDir = Join-Path $here 'logs'
        New-Item -ItemType Directory -Force -Path $logsDir | Out-Null
        $logFile = Join-Path $logsDir ('redline-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.log')
        Write-Host "Redline diag : DRED=$env:LARP_D3D12_DRED, log=$logFile"
        $ErrorActionPreference = 'Continue'
        & $exe @argsList 2>&1 | ForEach-Object { $_.ToString() } | Tee-Object -FilePath $logFile
        $code = $LASTEXITCODE
    } else {
        & $exe @argsList
        $code = $LASTEXITCODE
    }
} finally {
    foreach ($k in $names) { [Environment]::SetEnvironmentVariable($k, $saved[$k], 'Process') }
}
exit $code
'@

Set-Content -LiteralPath (Join-Path $OutDir 'play-redline.ps1') -Value $playScript -Encoding utf8

$info = Get-Item -LiteralPath $destExe
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $destExe).Hash.ToLowerInvariant()
Write-Host "Deployed: $destExe ($($info.Length) bytes)"
Write-Host "SHA-256 : $hash"
Write-Host "Build ID: $buildId"
Write-Host "PGO Mode: $pgoMode"
Write-Host "Launcher: $(Join-Path $OutDir 'play-redline.ps1')"
if ($PgoGenerate) {
    Write-Host "Next    : Play 3-5 min with play-redline.ps1 and exit cleanly to write .profraw into '$PgoDataDir'."
    Write-Host "          Then run: scripts\build-custom.ps1 -PgoMerge"
}

if ($BuildLauncher -or $LauncherOnly) {
    $launcherDir = Join-Path $repo 'launcher'
    if (-not (Test-Path -LiteralPath (Join-Path $launcherDir 'node_modules') -PathType Container)) {
        Write-Host "Installing launcher frontend dependencies (pnpm)..."
        Invoke-Build $launcherDir @{} { pnpm install --frozen-lockfile }
    }
    Write-Host "Building Redline Launcher frontend (vite)..."
    Invoke-Build $launcherDir @{} { pnpm build }

    $launcherTarget = Join-Path $launcherDir 'src-tauri\target'
    Write-Host "Building Redline Launcher binary ($LauncherExeName), build ID: $buildId"
    Invoke-Build (Join-Path $launcherDir 'src-tauri') @{
        VODKA_BUILD_ID = $buildId
        VODKA_SOURCE_COMMIT = if ($commit) { $commit } else { 'dev' }
        CARGO_TARGET_DIR = $launcherTarget
    } { cargo build --release --locked --target $targetTriple --features tauri/custom-protocol }

    $builtLauncher = Join-Path $launcherTarget "$targetTriple\release\larp-launcher.exe"
    if (-not (Test-Path -LiteralPath $builtLauncher -PathType Leaf)) {
        throw "Built launcher binary missing at '$builtLauncher'."
    }
    $destLauncher = Join-Path $OutDir $LauncherExeName
    Copy-Item -LiteralPath $builtLauncher -Destination $destLauncher -Force
    if ($buildId -ne 'dev') {
        $lText = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($destLauncher))
        if ($lText -notmatch [regex]::Escape("REDLINE-BUILD-ID:$buildId;")) {
            throw "Deployed launcher '$destLauncher' does not contain expected stamp 'REDLINE-BUILD-ID:$buildId;'."
        }
    }
    $lInfo = Get-Item -LiteralPath $destLauncher
    $lHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $destLauncher).Hash.ToLowerInvariant()
    Write-Host "Deployed: $destLauncher ($($lInfo.Length) bytes)"
    Write-Host "SHA-256 : $lHash"
    Write-Host "Build ID: $buildId (paired with $ExeName)"
}
