$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
cargo build -p geode-web --target wasm32-unknown-unknown --profile wasm
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if (Test-Path web\dist) { Remove-Item -Recurse -Force web\dist }
New-Item -ItemType Directory -Force web\dist\pkg | Out-Null
Copy-Item -Recurse -Force web\static\* web\dist\
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
wasm-bindgen --target web --no-typescript --out-dir web\dist\pkg "$targetDir\wasm32-unknown-unknown\wasm\geode_web.wasm"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "web/dist ready"
