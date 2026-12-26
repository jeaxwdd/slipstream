# Builds the app, then packs its installer into the setup window. Result: dist\Slipstream_Setup_<version>.exe
$ErrorActionPreference = 'Stop'
# Keeps the names of folders on this PC out of the finished programs.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$HOME\.cargo=cargo$([char]0x1f)--remap-path-prefix=$PSScriptRoot=slipstream$([char]0x1f)--remap-path-prefix=$HOME=home"
Set-Location $PSScriptRoot\src-tauri
# Updates are only accepted with this signature. The key stays out of the project; without it nobody can publish one.
$env:TAURI_SIGNING_PRIVATE_KEY = "$HOME\.tauri\slipstream.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
(Get-Item build.rs).LastWriteTime = Get-Date # the page files are packed again
npx --yes '@tauri-apps/cli@2' build
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Set-Location ..\setup
(Get-Item build.rs).LastWriteTime = Get-Date
cargo build --release --features tauri/custom-protocol
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$version = (Get-Content ..\src-tauri\tauri.conf.json -Raw -Encoding utf8 | ConvertFrom-Json).version
New-Item -ItemType Directory -Force ..\dist | Out-Null
Copy-Item target\release\slipstream-setup.exe "..\dist\Slipstream_Setup_$version.exe"
Get-Item ..\dist\*.exe
