# OPEN DOOM (Windows):  irm https://raw.githubusercontent.com/SupremeGoated/OpenDoom-v.1/main/doom/install.ps1 | iex
$ErrorActionPreference = "Stop"
# Requires repo pushed to GitHub and doom-build.yml publishing the "doom-latest" release.
$repo = "SupremeGoated/OpenDoom-v.1"
$dir  = Join-Path $env:LOCALAPPDATA "OpenDOOM\app"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$zip = Join-Path $env:TEMP "doom-windows-portable.zip"
Write-Host "Downloading OPEN DOOM (with engine)..."
Invoke-WebRequest "https://github.com/$repo/releases/download/doom-latest/doom-windows-portable.zip" -OutFile $zip
Expand-Archive $zip -DestinationPath $dir -Force
Remove-Item $zip
$gui = Join-Path $dir "doom-gui.exe"
# App shortcuts (Start Menu + Desktop) open the application
foreach ($folder in @([Environment]::GetFolderPath("Programs"), [Environment]::GetFolderPath("Desktop"))) {
  $s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $folder "OPEN DOOM.lnk"))
  $s.TargetPath = $gui; $s.WorkingDirectory = $dir; $s.Save()
}
# 'doom' in PowerShell / cmd runs the CLI
$p = [Environment]::GetEnvironmentVariable("Path","User")
if ($p -notlike "*$dir*") { [Environment]::SetEnvironmentVariable("Path", "$p;$dir", "User") }
Write-Host "Done. Open a NEW terminal and type: doom   (CLI)   |   doom gui   (app)"
Start-Process $gui
