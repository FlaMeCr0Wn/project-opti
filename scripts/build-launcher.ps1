# opti-vicity: builds the launcher (one exe with jaxe's engine in it), the diag profile.
#   scripts\build-launcher.ps1                         the build to pass on: no DLSS upscaling
#   scripts\build-launcher.ps1 -DlssSdk <DLSS SDK>     with DLSS upscaling, for your own use only: it links NVIDIA's
#                                                      loader library (jaxe's Get-NVIDIA-DLSS.cmd fetches the SDK
#                                                      into its nvidia-sdk\DLSS). Never release this one.
param([string]$DlssSdk)
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$features = @()
if ($DlssSdk) {
    if (-not (Test-Path (Join-Path $DlssSdk 'lib\Windows_x86_64\x64\nvsdk_ngx_d.lib'))) { throw "no DLSS SDK at $DlssSdk" }
    $env:JAXE_DLSS_SDK = (Resolve-Path $DlssSdk).Path
    $features = @('--features', 'dlss')
    Write-Host 'With DLSS upscaling: for your own use, never release this exe.'
}
Push-Location $root
try { cargo build --locked --profile diag -p opti-vicity @features } finally { Pop-Location }
if ($LASTEXITCODE -eq 0) { Write-Host "Built: $(Join-Path $root 'target\diag\opti-vicity.exe')" }
