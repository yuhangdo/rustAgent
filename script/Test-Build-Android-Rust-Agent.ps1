$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$scriptPath = Join-Path $repoRoot "scripts\build-android-rust-agent.ps1"
$source = Get-Content -Raw $scriptPath
$cargoToml = Get-Content -Raw (Join-Path $repoRoot "native\claude-code-rust\Cargo.toml")

if ($source -notmatch '"build"') {
    throw "Android Rust build script must use cargo build so Cargo plans cdylib dependencies correctly."
}

if ($source -match '"rustc"') {
    throw "Android Rust build script must not add cdylib through cargo rustc."
}

if ($source -notmatch '\$cargoArgs \+= "--release"') {
    throw "Android Rust build script does not add Cargo's --release flag."
}

if ($cargoToml -notmatch 'crate-type\s*=\s*\[[^\]]*"rlib"[^\]]*"cdylib"[^\]]*\]') {
    throw "Rust library manifest must declare both rlib and cdylib crate types."
}

Write-Host "Android Rust cdylib build contract is valid."
