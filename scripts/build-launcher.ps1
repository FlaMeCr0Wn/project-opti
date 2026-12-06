# opti-vicity: builds the launcher (one exe with larp's engine in it), release profile.
#   scripts\build-launcher.ps1            target\release\opti-vicity.exe
#   scripts\build-launcher.ps1 -Share     target\share\release: no path of this PC in the exe
#   scripts\build-launcher.ps1 -Package -AmdTree <checkout of branch base-larp-amd>
#                                         -Share, plus what a release carries, in target\package:
#     opti-vicity.exe     the launcher's release, tagged v<version>-<commit> (raise
#                         apps/opti-vicity/Cargo.toml's version first: installed launchers update to it)
#     engine-nvidia.zip   this exe's engine's compiled shaders (NVIDIA and the other cards but AMD)
#     engine-amd.zip      larp's engine for AMD cards (its AMD branch: opti-vicity-amd.exe and its
#                         own shaders), built from -AmdTree; left out without -AmdTree
#   The two zips go on one release (-FilesTag, default engine-<date>); their tag, size and SHA-256
#   are written to apps\opti-vicity\engine-nvidia.txt and engine-amd.txt, and the launcher is
#   built again so the exe carries them.
# The launcher downloads on the first Play: Direct3D 12 from Microsoft's NuGet and the zip for the
# card from this repository's release; DLSS/FSR from NVIDIA's and AMD's GitHub by its buttons.
param([switch]$Share, [switch]$Package, [string]$FilesTag, [string]$AmdTree)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ($Package) { $Share = $true }
$out = 'target'

# The panic locations of crates name the user's folder (%USERPROFILE%\.cargo\registry): mapped to ~,
# and the checkout to `.`. opti_share: larp-core's policy leaves out the folder it was compiled in.
function Remap($tree) { "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$tree=. --cfg opti_share" }
if ($Share) { $out = 'target\share' }

# Builds `package` in `tree` (cargo writes its progress to stderr: with "Stop", PowerShell 5.1
# takes that for an error when the output is redirected).
function Build($tree, $package) {
    $ErrorActionPreference = 'Continue'
    if ($Share) { $env:RUSTFLAGS = Remap $tree }
    Push-Location $tree
    try { cargo build --locked --release -p $package --target-dir $out } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "cargo build of $package failed" }
}

# The shaders compiled afresh, so a zip holds no file of an older build: apps\larp\build.rs writes
# them to <tree>\target\shader-replace whatever the target folder, and runs again when it is gone.
function Fresh($tree) {
    $dir = Join-Path $tree 'target\shader-replace'
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    $dir
}
function HasShaders($dir) { [bool](Get-ChildItem $dir -Recurse -Filter *.dxil -ErrorAction SilentlyContinue | Select-Object -First 1) }

# Zips `from`'s contents (Windows' tar.exe: the folder's contents at the zip's root, subfolders kept)
# and writes `txt` with the release tag, size and SHA-256.
function Pack($from, $zip, $txt, $what) {
    & "$env:SystemRoot\System32\tar.exe" -a -c -f $zip -C $from .
    if ($LASTEXITCODE -ne 0) { throw 'tar failed' }
    $size = (Get-Item $zip).Length
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $lines = @(
        # (In parentheses: PowerShell's comma binds tighter than +.)
        ("# $what (" + (Split-Path $zip -Leaf) + " on this repo's release)."),
        "# Written by scripts\build-launcher.ps1 -Package; empty: none published.",
        "tag=$FilesTag",
        "size=$size",
        "sha256=$hash"
    )
    [IO.File]::WriteAllText($txt, ($lines -join "`n") + "`n")
    Write-Host ("  {0,-19} -> release $FilesTag ({1} MB)" -f (Split-Path $zip -Leaf), [math]::Round($size / 1MB, 1))
}

if ($Package) { $shaders = Fresh $root }
Build $root 'opti-vicity'
$exe = Join-Path $root "$out\release\opti-vicity.exe"
if (-not $Package) { Write-Host "Built: $exe"; return }

if (-not (HasShaders $shaders)) { throw "no compiled shaders in $shaders" }
if (-not $FilesTag) { $FilesTag = 'engine-' + (Get-Date -Format 'yyyy-MM-dd') }
$pkg = Join-Path $root 'target\package'
if (Test-Path $pkg) { Remove-Item -Recurse -Force $pkg }
New-Item -ItemType Directory $pkg | Out-Null
Write-Host "Package in ${pkg}:"
Pack $shaders (Join-Path $pkg 'engine-nvidia.zip') (Join-Path $root 'apps\opti-vicity\engine-nvidia.txt') "The engine's compiled shaders the launcher downloads on NVIDIA and other cards"

$amdTxt = Join-Path $root 'apps\opti-vicity\engine-amd.txt'
if ($AmdTree) {
    $amd = (Resolve-Path $AmdTree).Path
    $amdShaders = Fresh $amd
    # larp's own exe (apps\larp's main.rs): the engine alone, which the launcher runs on AMD cards.
    Build $amd 'larp'
    if (-not (HasShaders $amdShaders)) { throw "no compiled shaders in $amdShaders" }
    $stage = Join-Path $pkg 'engine-amd'
    New-Item -ItemType Directory $stage | Out-Null
    Copy-Item (Join-Path $amd "$out\release\larp.exe") (Join-Path $stage 'opti-vicity-amd.exe')
    Copy-Item $amdShaders (Join-Path $stage 'shader-replace') -Recurse
    Pack $stage (Join-Path $pkg 'engine-amd.zip') $amdTxt "larp's engine for AMD cards the launcher downloads on an AMD card"
    Remove-Item -Recurse -Force $stage
} else {
    Write-Host "  (no -AmdTree: no engine-amd.zip; AMD cards run this exe's engine)"
    $lines = @(
        "# larp's engine for AMD cards the launcher downloads on an AMD card (engine-amd.zip on this repo's release).",
        "# Written by scripts\build-launcher.ps1 -Package -AmdTree <base-larp-amd checkout>; empty: none published.",
        "tag=", "size=", "sha256="
    )
    [IO.File]::WriteAllText($amdTxt, ($lines -join "`n") + "`n")
}

# Again, so the exe carries the new tags, sizes and hashes.
Build $root 'opti-vicity'
Copy-Item $exe $pkg
$version = (Select-String -Path (Join-Path $root 'apps/opti-vicity/Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$commit = (git -C $root rev-parse --short HEAD)
Write-Host "  opti-vicity.exe     -> release v$version-$commit (commit the two .txt files first, then build -Share again for the label)"
