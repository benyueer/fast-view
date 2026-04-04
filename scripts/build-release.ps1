param (
    [string]$ProjectRoot = (Resolve-Path "$PSScriptRoot/.."),
    [switch]$SkipZip
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Write-Step([string]$Message) {
    Write-Host "[fast-view] $Message" -ForegroundColor Cyan
}

$CargoToml = Join-Path $ProjectRoot "Cargo.toml"
if (!(Test-Path $CargoToml)) {
    throw "Cargo.toml not found at $CargoToml"
}

$versionLine = (Select-String -Path $CargoToml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1)
if (!$versionLine) {
    throw "Unable to determine version from Cargo.toml"
}
$version = $versionLine.Matches[0].Groups[1].Value
$distRoot = Join-Path $ProjectRoot "dist"
$releaseDir = Join-Path $distRoot "fast-view-v$version"
$zipPath = "$releaseDir.zip"

Write-Step "Building release (version $version)..."
pushd $ProjectRoot
try {
    cargo build --release
}
finally {
    popd
}

if (Test-Path $releaseDir) {
    Write-Step "Clearing existing $releaseDir"
    Remove-Item -Recurse -Force $releaseDir
}
if (Test-Path $zipPath) {
    Write-Step "Removing existing archive $zipPath"
    Remove-Item -Force $zipPath
}

New-Item -ItemType Directory -Path $releaseDir | Out-Null

$exeSource = Join-Path $ProjectRoot "target/release/fast-view.exe"
if (!(Test-Path $exeSource)) {
    throw "Release binary not found at $exeSource"
}
Copy-Item $exeSource -Destination $releaseDir

"README.md","LICENSE", "assets/icon/fast-view.ico" | ForEach-Object {
    $src = Join-Path $ProjectRoot $_
    if (Test-Path $src) {
        $destDir = Split-Path (Join-Path $releaseDir $_)
        if (!(Test-Path $destDir)) { New-Item -ItemType Directory -Path $destDir -Force | Out-Null }
        Copy-Item $src -Destination (Join-Path $releaseDir $_)
    }
}

if (-not $SkipZip) {
    Write-Step "Creating archive $zipPath"
    Compress-Archive -Path "$releaseDir/*" -DestinationPath $zipPath
}

Write-Step "Release artifacts ready at $releaseDir"
if (-not $SkipZip) {
    Write-Step "Archive ready at $zipPath"
}
