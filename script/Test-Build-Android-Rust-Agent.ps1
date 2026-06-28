$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$scriptPath = Join-Path $repoRoot "scripts\build-android-rust-agent.ps1"
$source = Get-Content -Raw $scriptPath

$releaseAppend = $source.IndexOf('$cargoArgs += "--release"')
$rustcSeparator = $source.IndexOf('"--",')

if ($releaseAppend -lt 0) {
    throw "Android Rust build script does not add Cargo's --release flag."
}

if ($rustcSeparator -lt 0) {
    throw "Android Rust build script does not include the cargo rustc separator."
}

if ($releaseAppend -gt $rustcSeparator) {
    throw "Cargo's --release flag must be added before the cargo rustc -- separator."
}

Write-Host "Android Rust cargo argument ordering is valid."
