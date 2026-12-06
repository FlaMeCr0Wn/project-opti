# opti-vicity: builds the launcher (one exe with larp's engine in it), release profile.
#   scripts\build-launcher.ps1            target\release\opti-vicity.exe
#   scripts\build-launcher.ps1 -Share     target\share\release: no path of this PC in the exe
#   scripts\build-launcher.ps1 -Package   -Share, plus what a release carries, in target\package:
#                                           opti-vicity.exe       the launcher's release, tagged v<version>-<commit>
#                                                                 (raise apps/opti-vicity/Cargo.toml's version
#                                                                 first: installed launchers update to it)
#                                           shader-replace.zip    the engine's compiled shaders, for a
#                                                                 release of its own (tag below)
#                                         and writes apps\opti-vicity\shader-replace.txt (tag, size,
#                                         SHA-256) so the launcher downloads that zip; then it builds
#                                         again so the exe carries the new values.
#   -ShaderTag <tag>                      the tag of that shader release (default shaders-<date>)
# The launcher downloads the rest on the first Play: Direct3D 12 from Microsoft's NuGet and the
# shaders from this repository's release; DLSS/FSR from NVIDIA's and AMD's GitHub by its buttons.
param([switch]$Share, [switch]$Package, [string]$ShaderTag)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ($Package) { $Share = $true }
$out = 'target'
if ($Share) {
    # The panic locations of crates name the user's folder (%USERPROFILE%\.cargo\registry): mapped to ~.
    $env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$root=."
    $out = 'target\share'
}

function Build {
    # cargo writes its progress to stderr: with "Stop", PowerShell 5.1 takes that for an error when
    # the output is redirected.
    $ErrorActionPreference = 'Continue'
    Push-Location $root
    try { cargo build --locked --release -p opti-vicity --target-dir $out } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}

if ($Package) {
    # The shaders compiled afresh, so the zip holds no file of an older build: apps\larp\build.rs
    # writes them to target\shader-replace whatever the target folder, and runs again when that
    # folder is gone.
    $shaders = Join-Path $root 'target\shader-replace'
    if (Test-Path $shaders) { Remove-Item -Recurse -Force $shaders }
}
Build
$exe = Join-Path $root "$out\release\opti-vicity.exe"
if (-not $Package) { Write-Host "Built: $exe"; return }

$shaders = Join-Path $root 'target\shader-replace'
if (-not (Get-ChildItem $shaders -Recurse -Filter *.dxil | Select-Object -First 1)) { throw "no compiled shaders in $shaders" }
$pkg = Join-Path $root 'target\package'
if (Test-Path $pkg) { Remove-Item -Recurse -Force $pkg }
New-Item -ItemType Directory $pkg | Out-Null
$zip = Join-Path $pkg 'shader-replace.zip'
# Windows' tar.exe writes the zip with the folder's contents at its root (subfolders kept).
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip -C $shaders .
if ($LASTEXITCODE -ne 0) { throw 'tar failed' }
if (-not $ShaderTag) { $ShaderTag = 'shaders-' + (Get-Date -Format 'yyyy-MM-dd') }
$size = (Get-Item $zip).Length
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
$txt = Join-Path $root 'apps\opti-vicity\shader-replace.txt'
$lines = @(
    "# The engine's compiled shaders the launcher downloads (shader-replace.zip on this repo's release).",
    "# Written by scripts\build-launcher.ps1 -Package; empty until that release is published.",
    "tag=$ShaderTag",
    "size=$size",
    "sha256=$hash"
)
[IO.File]::WriteAllText($txt, ($lines -join "`n") + "`n")
# Again, so the exe carries the new tag, size and hash.
Build
Copy-Item $exe $pkg
Write-Host "Package in ${pkg}:"
$version = (Select-String -Path (Join-Path $root 'apps/opti-vicity/Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$commit = (git -C $root rev-parse --short HEAD)
Write-Host "  opti-vicity.exe     -> the launcher's release, tagged v$version-$commit"
Write-Host "  shader-replace.zip  -> a release tagged $ShaderTag ($([math]::Round($size / 1MB, 1)) MB)"
