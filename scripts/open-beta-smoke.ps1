param(
    [string]$ReleaseEvidencePath = ""
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

Write-Host "Re-load • Database open-beta local smoke"
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo test --all-targets --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo clippy --all-targets --locked -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$binary = Join-Path $repo "target\release\re-load-database.exe"
if (-not (Test-Path $binary)) {
    $binary = Join-Path $repo "target/release/re-load-database"
}
if (-not (Test-Path $binary)) {
    throw "Release binary was not found"
}

& $binary --help
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $binary --version
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "Local smoke gates passed."
Write-Host "Interactive database/API lifecycle, filesystem crash and platform evidence remain separate."

if ($ReleaseEvidencePath) {
    @(
        "Open beta smoke run",
        "UTC: $([DateTime]::UtcNow.ToString('o'))",
        "OS: $([System.Environment]::OSVersion.VersionString)",
        "Architecture: $([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)",
        "Command: cargo fmt/test/clippy/build and binary help/version",
        "Result: passed"
    ) | Set-Content -Encoding utf8 $ReleaseEvidencePath
}
