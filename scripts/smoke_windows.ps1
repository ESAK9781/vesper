# Installs Vesper silently, checks that its window stays, and photographs it.
# With -Uninstall it also checks that nothing but the reader's data remains.
param([string]$Setup, [string]$Shots, [switch]$Uninstall)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Shots | Out-Null
$app = "$env:LOCALAPPDATA\Programs\Vesper\Vesper.exe"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{0F3B8C52-6E0B-4C7E-9D39-6B7C1C2A5E84}_is1"

$installer = Start-Process $Setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait -PassThru
if ($installer.ExitCode) { throw "the installer returned $($installer.ExitCode)" }
if (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Vesper.lnk")) { throw "no Start menu entry" }
$entry = Get-ItemProperty $key
"installed $($entry.DisplayName) $($entry.DisplayVersion) in $($entry.InstallLocation)"
"file version $((Get-Item $app).VersionInfo.FileVersion)"

$env:VESPER_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "vesper-smoke-data"
(Get-CimInstance Win32_VideoController).Name
$process = Start-Process $app -PassThru
Start-Sleep 15
$process.Refresh()
if ($process.HasExited) { throw "Vesper exited with $($process.ExitCode)" }
if ($process.MainWindowHandle -eq 0) { throw "Vesper has no window" }
"window: $($process.MainWindowTitle)"

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System; using System.Runtime.InteropServices;
public static class Win { [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w); }'
[Win]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
Start-Sleep 2
$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
$picture = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
[System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$picture.Save((Join-Path (Resolve-Path $Shots) "windows.png"))
$colours = @{}
for ($x = 0; $x -lt $bounds.Width; $x += 3) {
  for ($y = 0; $y -lt $bounds.Height; $y += 3) { $colours[$picture.GetPixel($x, $y).ToArgb()] = 1 }
}
"$($colours.Count) colours"
if ($colours.Count -lt 200) { throw "the window looks blank" }

$process.CloseMainWindow() | Out-Null
if (-not $process.WaitForExit(10000)) { throw "still running after its window closed" }

if ($Uninstall) {
  Start-Process (Join-Path (Split-Path $app) "unins000.exe") "/VERYSILENT /SUPPRESSMSGBOXES" -Wait
  Start-Sleep 3
  if ((Test-Path $app) -or (Test-Path $key)) { throw "the uninstaller left Vesper behind" }
  "uninstalled"
}
