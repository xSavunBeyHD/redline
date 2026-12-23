<#
.SYNOPSIS
Creates a verified Redline shader bundle zip (containing redline-shader-bundle.json
and shader-replace/*) from an existing local shader-replace directory.
.PARAMETER SourceDir
Path to the local shader-replace directory. Defaults to G:\victory_ports\redline\shader-replace.
.PARAMETER OutZip
Destination zip path. Defaults to .\shader-bundle.zip.
.PARAMETER Version
Shader pack version tag stored in redline-shader-bundle.json. Defaults to v0.8.1.
.PARAMETER BundleId
Bundle identifier stored in redline-shader-bundle.json. Defaults to redline-shaders-<Version>.
#>
[CmdletBinding()]
param(
    [string]$SourceDir = 'G:\victory_ports\redline\shader-replace',
    [string]$OutZip = (Join-Path (Get-Location) 'shader-bundle.zip'),
    [string]$Version = 'v0.8.1',
    [string]$BundleId = ''
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

if (-not (Test-Path -LiteralPath $SourceDir -PathType Container)) {
    throw "Source shader directory not found: '$SourceDir'."
}
if (-not $BundleId) {
    $BundleId = "redline-shaders-$Version"
}

$files = @(Get-ChildItem -LiteralPath $SourceDir -File | Sort-Object Name)
if ($files.Count -eq 0) {
    throw "No files found in '$SourceDir'."
}
$hasDxil = $false
foreach ($f in $files) {
    if ($f.Name -eq '.shader-pack-version') {
        throw "Refusing to bundle '$SourceDir': foreign .shader-pack-version marker found."
    }
    if ($f.Name.StartsWith('.') -or $f.Name.Contains('/') -or $f.Name.Contains('\') -or $f.Name.Contains('..') -or $f.Name -notmatch '^[0-9A-Za-z._-]+$') {
        throw "Unexpected or unsafe filename in '$SourceDir': '$($f.Name)'."
    }
    if ($f.Extension -ieq '.dxil') { $hasDxil = $true }
}
if (-not $hasDxil) {
    throw "No .dxil files found in '$SourceDir'."
}

$OutZip = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutZip)
$outParent = Split-Path -Parent $OutZip
if ($outParent) {
    New-Item -ItemType Directory -Force -Path $outParent | Out-Null
}
if (Test-Path -LiteralPath $OutZip) {
    Remove-Item -LiteralPath $OutZip -Force
}

$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path
$stage = Join-Path $tempRoot ('redline-make-bundle-' + [guid]::NewGuid().ToString('N'))
try {
    $srStage = Join-Path $stage 'shader-replace'
    New-Item -ItemType Directory -Force -Path $srStage | Out-Null

    $hashes = [ordered]@{}
    foreach ($f in $files) {
        $hashes[$f.Name] = (Get-FileHash -Algorithm SHA256 -LiteralPath $f.FullName).Hash.ToLowerInvariant()
        Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $srStage $f.Name) -Force
    }

    $manifest = [ordered]@{
        schemaVersion = 1
        bundleId = $BundleId
        version = $Version
        files = $hashes
    }
    $json = ($manifest | ConvertTo-Json -Depth 4) + "`n"
    [IO.File]::WriteAllText((Join-Path $stage 'redline-shader-bundle.json'), $json, (New-Object Text.UTF8Encoding($false)))

    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $OutZip, [IO.Compression.CompressionLevel]::Optimal, $false)
} finally {
    if (Test-Path -LiteralPath $stage) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

$info = Get-Item -LiteralPath $OutZip
$zipSha = (Get-FileHash -Algorithm SHA256 -LiteralPath $OutZip).Hash.ToLowerInvariant()
Write-Host "Created : $OutZip ($($info.Length) bytes, $($files.Count) files)"
Write-Host "Version : $Version ($BundleId)"
Write-Host "SHA-256 : $zipSha"
Write-Host "Use     : Copy next to redline.exe as shader-bundle.zip, OR host over HTTPS and set LARP_SHADER_URL=<https-url>"
