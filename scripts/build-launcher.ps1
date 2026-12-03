# opti-vicity: builds the launcher (one exe with jaxe's engine in it), the diag profile.
#   scripts\build-launcher.ps1                              no DLSS upscaling, target\diag
#   scripts\build-launcher.ps1 -DlssSdk <DLSS SDK>          with DLSS upscaling (NVIDIA's loader library linked in;
#                                                           jaxe's Get-NVIDIA-DLSS.cmd fetches the SDK into its
#                                                           nvidia-sdk\DLSS), target\diag
#   scripts\build-launcher.ps1 -Share [-DlssSdk <DLSS SDK>] the build to pass on, target\share: no path of this PC
#                                                           in the exe
# As jaxe's releases do, the exe may go out with DLSS linked in; NVIDIA's DLLs (nvngx_dlss.dll, Streamline)
# never go with it: each player fetches them with the launcher's button, from NVIDIA's own GitHub.
param([string]$DlssSdk, [switch]$Share)
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$features = @()
if ($DlssSdk) {
    if (-not (Test-Path (Join-Path $DlssSdk 'lib\Windows_x86_64\x64\nvsdk_ngx_d.lib'))) { throw "no DLSS SDK at $DlssSdk" }
    $env:JAXE_DLSS_SDK = (Resolve-Path $DlssSdk).Path
    $features = @('--features', 'dlss')
    Write-Host 'With DLSS upscaling.'
}
$out = 'target'
if ($Share) {
    # The panic locations of crates name the user's folder (%USERPROFILE%\.cargo\registry): mapped to ~.
    # Its own target folder, so the build in target\diag is not rebuilt each time the flags change.
    $env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$root=."
    $out = 'target\share'
}
Push-Location $root
try { cargo build --locked --profile diag -p opti-vicity --target-dir $out @features } finally { Pop-Location }
if ($LASTEXITCODE -eq 0) { Write-Host "Built: $(Join-Path $root "$out\diag\opti-vicity.exe")" }
