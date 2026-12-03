# jaxe launcher (NVIDIA): pick the game folder, a few plain settings, PLAY. Settings kept in jaxe.ini beside this file.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$Root = $PSScriptRoot
$Ini = Join-Path $Root 'jaxe.ini'

# The game's executable comes from the folder's own MicrosoftGame.Config, so any title folder works.
function Get-GameExe($dir) {
    $cfg = if ($dir) { Join-Path $dir 'MicrosoftGame.Config' } else { $null }
    if (-not $cfg -or -not (Test-Path -LiteralPath $cfg)) { return $null }
    $exe = [regex]::Match((Get-Content -LiteralPath $cfg -Raw), '<Executable\s+Name="([^"]+)"').Groups[1].Value
    if ($exe -and (Test-Path -LiteralPath (Join-Path $dir $exe))) { Join-Path $dir $exe } else { $null }
}

$s = [ordered]@{ GameDir = ''; WorldDetail = 'Performance'; Picture = '720p to 1080p DLSS (fastest)'; FrameGen = 'On'; Window = 'Borderless'; Precompile = 'On' }
if (Test-Path $Ini) { Get-Content $Ini | Where-Object { $_ -match '^(\w+)=(.*)$' } | ForEach-Object { $s[$Matches[1]] = $Matches[2] } }
if (-not $s.GameDir) { foreach ($d in @((Split-Path $Root), $Root)) { if (Get-GameExe $d) { $s.GameDir = $d; break } } }

$Green = [Drawing.Color]::FromArgb(118, 185, 0); $Dark = [Drawing.Color]::FromArgb(20, 22, 20)
$Panel = [Drawing.Color]::FromArgb(36, 40, 36); $Muted = [Drawing.Color]::FromArgb(150, 156, 150)
$f = New-Object Windows.Forms.Form -Property @{ Text = 'jaxe'; Size = '520,470'; StartPosition = 'CenterScreen'; FormBorderStyle = 'FixedSingle'; MaximizeBox = $false; BackColor = $Dark; ForeColor = 'White'; Font = New-Object Drawing.Font('Segoe UI', 10) }
$f.Controls.Add((New-Object Windows.Forms.Label -Property @{ Text = 'jaxe'; Font = New-Object Drawing.Font('Segoe UI Semibold', 22); ForeColor = $Green; Location = '20,12'; AutoSize = $true }))
$f.Controls.Add((New-Object Windows.Forms.Label -Property @{ Text = 'Xbox Series compatibility layer - NVIDIA build'; ForeColor = $Muted; Location = '22,58'; AutoSize = $true }))
$tips = New-Object Windows.Forms.ToolTip -Property @{ AutoPopDelay = 30000; InitialDelay = 300 }
$boxes = @{}; $y = 92
function Add-Row($label, $key, $items, $tip) {
    $l = New-Object Windows.Forms.Label -Property @{ Text = "$label (?)"; Location = "22,$($script:y + 3)"; Size = '150,24' }
    $c = New-Object Windows.Forms.ComboBox -Property @{ DropDownStyle = 'DropDownList'; Location = "180,$script:y"; Size = '300,26'; BackColor = $Panel; ForeColor = 'White'; FlatStyle = 'Flat' }
    $c.Items.AddRange($items); $c.SelectedItem = $s[$key]; if ($c.SelectedIndex -lt 0) { $c.SelectedIndex = 0 }
    $tips.SetToolTip($l, $tip); $tips.SetToolTip($c, $tip)
    $f.Controls.AddRange(@($l, $c)); $script:boxes[$key] = $c; $script:y += 36
}
Add-Row 'World detail' 'WorldDetail' @('Performance', 'Balanced', 'High') "How far away buildings, trees and ground keep full detail.`nPerformance: detail drops sooner, more fps (recommended).`nHigh: full detail everywhere, slowest."
Add-Row 'Picture' 'Picture' @('720p to 1080p DLSS (fastest)', '1080p DLSS 0.7 (sharper)', '1080p DLAA (sharpest, slower)') "How DLSS makes the 1080p picture.`nFastest: renders 720p. Sharper: renders 756p, about as fast. Sharpest: full 1080p, much slower."
Add-Row 'Frame generation' 'FrameGen' @('On', 'Off') "On: DLSS frame generation shows twice the frames (RTX 40 / 50).`nIt does not make the game itself faster."
Add-Row 'Window' 'Window' @('Borderless', 'Windowed') 'Borderless covers the whole screen; Alt+Enter switches while playing.'
Add-Row 'Compile shaders first' 'Precompile' @('On', 'Off') "Prepares the shaders before the game starts, so play does not stutter.`nThe first time can take a long while; after that it takes seconds."

$f.Controls.Add((New-Object Windows.Forms.Label -Property @{ Text = 'Game folder'; Location = "22,$($y + 3)"; Size = '150,24' }))
$gt = New-Object Windows.Forms.TextBox -Property @{ Text = $s.GameDir; Location = "180,$y"; Size = '230,26'; BackColor = $Panel; ForeColor = 'White'; BorderStyle = 'FixedSingle' }
$gb = New-Object Windows.Forms.Button -Property @{ Text = 'Browse'; Location = "415,$($y - 1)"; Size = '65,28'; FlatStyle = 'Flat'; BackColor = $Panel }
$gb.Add_Click({ $d = New-Object Windows.Forms.FolderBrowserDialog; if ($d.ShowDialog() -eq 'OK') { $gt.Text = $d.SelectedPath } })
$f.Controls.AddRange(@($gt, $gb)); $y += 50

$play = New-Object Windows.Forms.Button -Property @{ Text = 'PLAY'; Location = "22,$y"; Size = '458,48'; FlatStyle = 'Flat'; BackColor = $Green; ForeColor = 'Black'; Font = New-Object Drawing.Font('Segoe UI Semibold', 14) }
$play.FlatAppearance.BorderSize = 0
$play.Add_Click({
    foreach ($k in $boxes.Keys) { $s[$k] = [string]$boxes[$k].SelectedItem }
    $s.GameDir = $gt.Text.Trim()
    $exe = Get-GameExe $s.GameDir
    if (-not $exe) { [void][Windows.Forms.MessageBox]::Show('Pick the game folder (the one with MicrosoftGame.Config and the game''s .exe).', 'jaxe'); return }
    $s.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" } | Set-Content $Ini -Encoding UTF8
    # NVIDIA's DLSS and frame generation files are not in the package (NVIDIA's licence): fetched once from NVIDIA.
    if (-not (Test-Path (Join-Path $Root 'nvidia-sdk\Streamline\bin\x64\sl.interposer.dll'))) {
        $q = [Windows.Forms.MessageBox]::Show("NVIDIA's DLSS files are not here yet (about 70 MB, from NVIDIA's GitHub).`nWithout them the picture is stretched and there is no frame generation.`n`nFetch them now?", 'jaxe', 'YesNo')
        if ($q -eq 'Yes') { Start-Process cmd -ArgumentList '/c', "`"$Root\Get-NVIDIA-DLSS.cmd`"" -Wait }
    }
    # The F1 menu's file: frame cap 40 the first time (the game itself runs at 40, JAXE_TITLE_FPS below).
    $menuFile = Join-Path $Root 'jaxe-settings.txt'
    if (-not (Test-Path $menuFile)) {
        Set-Content -Path $menuFile -Encoding ascii -Value @('# Saved by the F1 menu; play-nvidia.ps1 applies it over its own settings (an empty value: unset).', 'JAXE_FPS_CAP=40')
    }
    # The same start as the upstream launcher's: Series S profile, DLSS, frame generation 2x, the game at 40 frames a
    # second, every shader pipeline prepared, the exe itself (not the Smooth Motion copy).
    $env:JAXE_GAME_DIR = $s.GameDir
    $env:JAXE_LOD_SCALE = switch ($s.WorldDetail) { 'High' { '1.0' } 'Balanced' { '0.75' } default { '0.5' } }
    $env:JAXE_WARM_ALL = '1'
    $env:JAXE_TITLE_FPS = '40'
    Remove-Item Env:JAXE_RENDER_SCALE, Env:JAXE_DLSS_QUALITY -ErrorAction SilentlyContinue
    if ($s.Picture -like '1080p DLSS 0.7*') { $env:JAXE_RENDER_SCALE = '0.7' }
    elseif ($s.Picture -like '1080p DLAA*') { $env:JAXE_RENDER_SCALE = '1'; $env:JAXE_DLSS_QUALITY = '5' }
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$Root\scripts\play-nvidia.ps1`"", '-Exe', "`"$exe`"", '-Build', 'diag', '-NoSmoothMotion')
    if ($s.FrameGen -eq 'On') { $a += '-FrameGen', '2' } else { $a += '-NoFrameGen' }
    if ($s.Window -eq 'Borderless') { $a += '-Fullscreen' }
    if ($s.Precompile -eq 'Off') { $a += '-NoPrecompile' }
    Start-Process powershell -ArgumentList $a -WorkingDirectory $Root
    $f.Close()
})
$f.Controls.Add($play)
[void]$f.ShowDialog()
