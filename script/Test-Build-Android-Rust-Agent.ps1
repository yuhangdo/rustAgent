$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$scriptPath = Join-Path $repoRoot "scripts\build-android-rust-agent.ps1"
$source = Get-Content -Raw $scriptPath
$cargoToml = Get-Content -Raw (Join-Path $repoRoot "native\claude-code-rust\Cargo.toml")
$wrapperManifestPath = Join-Path $repoRoot "native\claude-code-rust\ffi\mobile-bridge-cdylib\Cargo.toml"

if ($source -notmatch '"build"') {
    throw "Android Rust build script must use cargo build so Cargo plans cdylib dependencies correctly."
}

if ($source -match '"rustc"') {
    throw "Android Rust build script must not add cdylib through cargo rustc."
}

if ($source -notmatch '\$cargoArgs \+= "--release"') {
    throw "Android Rust build script does not add Cargo's --release flag."
}

if ($cargoToml -notmatch 'crate-type\s*=\s*\[\s*"rlib"\s*\]') {
    throw "Main Rust library must remain rlib-only for desktop builds."
}

if (-not (Test-Path $wrapperManifestPath)) {
    throw "Android mobile bridge cdylib wrapper manifest is missing."
}

$wrapperManifest = Get-Content -Raw $wrapperManifestPath
if ($wrapperManifest -notmatch 'crate-type\s*=\s*\[\s*"cdylib"\s*\]') {
    throw "Android mobile bridge wrapper must declare cdylib crate type."
}

if ($source -notmatch '--manifest-path') {
    throw "Android Rust build script must target the cdylib wrapper manifest."
}

Write-Host "Android Rust cdylib build contract is valid."
