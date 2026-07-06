$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$rustRoot = Join-Path $repoRoot "native\claude-code-rust"
$metadata = cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $rustRoot "Cargo.toml") | ConvertFrom-Json

$core = @(
    "agent-protocol", "agent-config", "agent-gateway", "agent-context", "agent-policy",
    "agent-tool-kernel", "agent-memory", "agent-tools", "agent-mcp", "agent-runtime", "agent-subagent",
    "agent-session", "agent-extensions"
)
$packages = @{}
foreach ($package in $metadata.packages) { $packages[$package.name] = $package }
foreach ($name in $core) {
    if (-not $packages.ContainsKey($name)) { throw "Missing core crate: $name" }
    $dependencyNames = @($packages[$name].dependencies | ForEach-Object { $_.name })
    if ($dependencyNames -contains "anyhow") { throw "$name must not depend on anyhow" }
    if ($name -notin @("agent-gateway", "agent-mcp") -and $dependencyNames -contains "reqwest") {
        throw "reqwest leaked into $name"
    }
    foreach ($entryDependency in @("axum", "jni", "eframe", "egui", "web-sys")) {
        if ($dependencyNames -contains $entryDependency) { throw "$entryDependency leaked into $name" }
    }
}

$forbiddenEdges = @(
    @("agent-runtime", "agent-session"),
    @("agent-runtime", "agent-subagent"),
    @("agent-tool-kernel", "agent-subagent"),
    @("agent-context", "agent-gateway"),
    @("agent-context", "agent-memory"),
    @("agent-runtime", "agent-memory")
)
foreach ($edge in $forbiddenEdges) {
    $dependencies = @($packages[$edge[0]].dependencies | ForEach-Object { $_.name })
    if ($dependencies -contains $edge[1]) { throw "Forbidden dependency: $($edge[0]) -> $($edge[1])" }
}

Get-ChildItem (Join-Path $rustRoot "crates") -Recurse -Filter *.rs | ForEach-Object {
    $lineCount = (Get-Content $_.FullName).Count
    if ($lineCount -gt 800) { throw "$($_.FullName) has $lineCount lines; maximum is 800" }
}

Write-Host "Rust architecture checks passed for $($core.Count) core crates."
