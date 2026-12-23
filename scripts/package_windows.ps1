# Builds the Windows release into dist-windows\:
#   Vesper-windows-x64-setup.exe    what people download, installs for one user
#   Vesper-windows-x64-update.exe   what the self-updater downloads: the bare program
# Needs Inno Setup 6.
param([string]$Profile = "release", [string]$Out = "dist-windows")
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.*?)"').Groups[1].Value
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$folder = if ($Profile -eq "dev") { "debug" } else { $Profile }

cargo build --locked --bin bible-app --profile $Profile
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$iscc = @(
  (Get-Command iscc -ErrorAction SilentlyContinue).Source,
  "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 is not installed (choco install innosetup)" }

if (Test-Path $Out) { Remove-Item $Out -Recurse -Force }
$Out = (New-Item -ItemType Directory $Out).FullName
$exe = (Resolve-Path "$target\$folder\bible-app.exe").Path
Copy-Item $exe "$Out\Vesper-windows-x64-update.exe"
& $iscc /Qp "/DVersion=$version" "/DExe=$exe" "/DOutDir=$Out" packaging\windows\vesper.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }

"Vesper $version"
Get-ChildItem $Out | Format-Table Name, Length
