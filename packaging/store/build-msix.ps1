# =============================================================================
# NRL Pulse (Pure-Rust GPUI) - Microsoft Store (MSIX) Packaging Script
# Usage (from repository root):
#   powershell -ExecutionPolicy Bypass -File packaging/store/build-msix.ps1
#
# Parameters:
#   -IdentityName          Store Package/Identity/Name (Partner Center reserved)
#   -Publisher             Certificate subject (e.g. "CN=ABCD1234-...")
#   -PublisherDisplayName  Store publisher display name
#   -Version               4-part MSIX version (defaults to nrl-gpui/Cargo.toml + ".0")
#   -ExePath               Optional prebuilt executable path
#   -Cert                  Optional .pfx signing certificate path
#   -CertPassword          Optional .pfx password
#   -SkipBuild             Skip cargo build and use -ExePath or existing release binary
# =============================================================================
param(
  [string]$IdentityName         = $env:MSIX_IDENTITY_NAME,
  [string]$Publisher            = $env:MSIX_PUBLISHER,
  [string]$PublisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME,
  [string]$Version              = "",
  [string]$ExePath              = "",
  [string]$Cert                 = $env:MSIX_CERT,
  [string]$CertPassword         = $env:MSIX_CERT_PASSWORD,
  [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$root        = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$rustRoot    = Join-Path $root "rust-desktop"
$cargoToml   = Join-Path $rustRoot "nrl-gpui\Cargo.toml"
$iconsDir    = Join-Path $root "packaging\icons"
$manifestTpl = Join-Path $root "packaging\store\AppxManifest.xml"
$stage       = Join-Path $rustRoot "target\msix-stage"
$outDir      = Join-Path $rustRoot "target\msix"

# ---- Locate Windows SDK makeappx / signtool ----
$sdkBin = "C:\Program Files (x86)\Windows Kits\10\bin"
function Find-Tool($name) {
  $c = Get-Command $name -ErrorAction SilentlyContinue
  if ($c) { return $c.Source }
  $cands = Get-ChildItem "$sdkBin\*\x64\$name" -ErrorAction SilentlyContinue |
           Sort-Object FullName -Descending | Select-Object -First 1
  if ($cands) { return $cands.FullName }
  throw "Cannot find $name. Please install Windows 10/11 SDK."
}
$makeappx = Find-Tool "makeappx.exe"
$signtool = $null
if ($Cert) { $signtool = Find-Tool "signtool.exe" }

Write-Host "[msix] makeappx: $makeappx" -ForegroundColor Cyan

# ---- Version (4-part required by MSIX) ----
if (-not $Version) {
  $tomlText = Get-Content $cargoToml -Raw
  if ($tomlText -match '(?m)^version\s*=\s*"([^"]+)"') {
    $v = $Matches[1]
  } else {
    throw "Could not parse version from $cargoToml"
  }
  if ($v.Split('.').Count -lt 4) { $v = "$v.0" }
  $Version = $v
}

# ---- Identity / Publisher defaults ----
if (-not $IdentityName) {
  $IdentityName = "BH4RPN.NRL-PULSE"
  Write-Host "[msix] Using default IdentityName '$IdentityName'."
}
if (-not $Publisher) {
  $Publisher = "CN=DB872BF1-A64C-4C3E-8AB3-DC5ABBB0DAC7"
  Write-Host "[msix] Using default Publisher '$Publisher'."
}
if (-not $PublisherDisplayName) {
  $PublisherDisplayName = "BH4RPN"
  Write-Host "[msix] Using default PublisherDisplayName '$PublisherDisplayName'."
}

# ---- Build (optional; store feature disables built-in auto-updater) ----
if (-not $SkipBuild) {
  Write-Host "[msix] Building nrl-gpui release (--features store)..." -ForegroundColor Cyan
  $env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
  Push-Location $rustRoot
  cargo build --release -p nrl-gpui --target x86_64-pc-windows-msvc --features store
  $code = $LASTEXITCODE
  Pop-Location
  if ($code -ne 0) { throw "cargo build failed (exit $code)" }
}

if (-not $ExePath) {
  $cand1 = Join-Path $rustRoot "target\x86_64-pc-windows-msvc\release\nrl-gpui.exe"
  $cand2 = Join-Path $rustRoot "target\release\nrl-gpui.exe"
  if (Test-Path $cand1) { $ExePath = $cand1 }
  elseif (Test-Path $cand2) { $ExePath = $cand2 }
  else { throw "Missing nrl-gpui.exe. Provide -ExePath or omit -SkipBuild." }
}
if (-not (Test-Path $ExePath)) { throw "ExePath not found: $ExePath" }

# ---- Stage MSIX payload ----
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage | Out-Null
New-Item -ItemType Directory -Path (Join-Path $stage "Assets") | Out-Null

Copy-Item $ExePath (Join-Path $stage "nrl-pulse.exe") -Force
$exeDir = Split-Path -Parent $ExePath
Get-ChildItem $exeDir -Filter "*.dll" -ErrorAction SilentlyContinue | ForEach-Object {
  Copy-Item $_.FullName $stage -Force
}

$icons = @(
  "Square44x44Logo.png",
  "Square150x150Logo.png",
  "Square310x310Logo.png",
  "StoreLogo.png",
  "Wide310x150Logo.png"
)
foreach ($name in $icons) {
  Copy-Item (Join-Path $iconsDir $name) (Join-Path $stage "Assets\$name") -Force
}

$manifest = Get-Content $manifestTpl -Raw -Encoding UTF8
$manifest = $manifest.Replace("__IDENTITY_NAME__", $IdentityName)
$manifest = $manifest.Replace("__PUBLISHER__", $Publisher)
$manifest = $manifest.Replace("__PUBLISHER_DISPLAY_NAME__", $PublisherDisplayName)
$manifest = $manifest.Replace("__VERSION__", $Version)
Set-Content -Path (Join-Path $stage "AppxManifest.xml") -Value $manifest -Encoding UTF8

# ---- Pack MSIX ----
New-Item -ItemType Directory -Path $outDir -Force | Out-Null
$msixPath = Join-Path $outDir "NRL-Pulse_$($Version)_x64.msix"
if (Test-Path $msixPath) { Remove-Item $msixPath -Force }
& $makeappx pack /d $stage /p $msixPath /o
if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed" }
Write-Host "[msix] Created: $msixPath" -ForegroundColor Green

# ---- Optional signing ----
if ($Cert -and $signtool) {
  if (Test-Path $Cert) {
    $sargs = @("sign", "/fd", "SHA256", "/f", $Cert, "/tr", "http://timestamp.digicert.com", "/td", "SHA256")
    if ($CertPassword) { $sargs += @("/p", $CertPassword) }
    $sargs += $msixPath
    & $signtool @sargs
    if ($LASTEXITCODE -ne 0) { throw "signtool signing failed" }
    Write-Host "[msix] Signed successfully." -ForegroundColor Green
  } else {
    Write-Warning "Certificate not found, skipping signing: $Cert"
  }
} else {
  Write-Warning "[msix] Unsigned MSIX. Partner Center will sign it on upload, or pass -Cert to sign locally."
}

Write-Host ""
Write-Host "============================================" -ForegroundColor Yellow
Write-Host " Identity Name : $IdentityName"
Write-Host " Publisher     : $Publisher"
Write-Host " PublisherDisp : $PublisherDisplayName"
Write-Host " Version       : $Version"
Write-Host " Output        : $msixPath"
Write-Host "============================================" -ForegroundColor Yellow
