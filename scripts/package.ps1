# Build a release binary on Windows and copy it to dist\visual-thinking-<version>-windows-x86_64.exe
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x86_64" }
cargo build --release
New-Item -ItemType Directory -Force -Path dist | Out-Null
$out = "dist\visual-thinking-$version-windows-$arch.exe"
Copy-Item "target\release\visual-thinking.exe" $out -Force
Write-Host "-> $out"
