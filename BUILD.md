# Building ASTRAL 1.1.2 from source

The ASTRAL engine is under engine. The ASTRAL launcher is under launcher/source.
Keep launcher/crates and launcher/shaders beside it. The Rust backend, localization
tests and shader manifest generator depend on those exact paths. The historical
launcher under engine/launcher belongs to the upstream tooling.

## Requirements

Use a short local extraction path and a fresh Windows x64 PowerShell developer
shell with MSVC C++ build tools, the Windows SDK, rc.exe and x64 DirectX Shader
Compiler (dxc.exe and its matching compiler and validator libraries). Install
rustup, Rust 1.98.1 for x86_64-pc-windows-msvc per engine/rust-toolchain.toml,
Node 24, pnpm 11 and WebView2. The first build needs network access or populated
Cargo and pnpm caches. The two builds use separate target directories and locked
dependencies. Vendored C/C++ sources and licenses are under engine/third-party
and engine/crates/larp-gpu/d3d12ma. The small bcpack-tables.bin file contains
the format constants compiled into the decoder.

Run these commands from the extracted kit root. Stop at the first failed
command. Each block starts in a fresh developer shell. Adjust the DXC path in
the supplied example if the compiler is outside PATH.

## Engine and replacement shaders

~~~powershell
. .\external-dependencies.example.ps1
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target-engine'
$env:RUSTFLAGS = '-C target-cpu=x86-64-v3'
Set-Location engine
cargo test --locked --lib -p larp-hle -p larp-gpu -j 3
cargo build --locked --release -p larp -j 3
~~~

Keep target-engine\release\vodka.exe and its adjacent shader-replace folder
together. The build script also creates engine\target\shader-replace as a
compiler work area. The executable uses the upstream filename for compatibility.
The release CPU target needs x86-64-v3 including AVX2.

## ASTRAL launcher

~~~powershell
. .\external-dependencies.example.ps1
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target-launcher'
Set-Location launcher\source
pnpm.cmd install --frozen-lockfile
pnpm.cmd run test
pnpm.cmd run build
Set-Location src-tauri
cargo test --release --locked -j 3 -- --test-threads=3
cargo build --release --locked -j 3
~~~

The launcher executable is target-launcher\release\larp-launcher.exe. The tests
use temporary fixtures. Leave ASTRAL_TEST_APP unset for a clean build.

## Trying the build

Use a new writable directory outside the source kit on a local NTFS volume.
Copy the launcher there as app\ASTRAL.exe and the engine as runtime\vodka.exe
with runtime\shader-replace. In this fresh app directory create an empty file
named portable-start with no extension. On first run ASTRAL creates the build
registry, settings, caches and separate starting profiles. Shared saves use
directory junctions on the same volume. An existing installation already has
its own registry and settings.

Compiling requires no game files. Playing requires a compatible, user-supplied
Xbox Series title and the runtime dependencies described in engine/README.md,
including the D3D12 Agility SDK. Install the optional upscaler, controller and
frame-generation components separately as needed. The stock LarpCity and VODKA
builds are separate downloads. This kit contains no game data or prebuilt
runtime, no personal installation registry and no saved progress.

## Release notes

ASTRAL 1.1.2, modified 13 December 2026. This independent VODKA fork adds
a shared build library, the ASTRAL F10 panel, portable profiles, local
hardware estimates and a physical-core slider for the shader preparation job.
The shell and engine are unsigned. A release build can remap Cargo source
paths with --remap-path-prefix. This is not a bit-for-bit build recipe.

For the curated shader list, copy only the entries in SHADERS.txt from
the built shader-replace directory. The public Windows archive uses the
corresponding 164 VODKA 0.7.0 shader assets. Shader compiler versions can
change the output bytes. The engine sources include the shader inputs.
See CREDITS.md, THIRD-PARTY-NOTICES.txt and LICENSE for attribution and terms.
