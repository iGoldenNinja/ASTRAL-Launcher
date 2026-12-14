# Building ASTRAL 1.1.5 from source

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

Run these commands from the source tree root. Stop at the first failed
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
with runtime\shader-replace. Never reuse an app or runtime folder from
an older build. Create the portable marker in the new app folder with
the exact ASCII bytes below, without a newline.

~~~powershell
[IO.File]::WriteAllBytes((Join-Path $PWD 'app\portable-start'), [Text.Encoding]::ASCII.GetBytes('astral-portable-v2'))
~~~

On first run ASTRAL creates the installation marker, build
registry, settings, caches and separate starting profiles. Shared saves use
directory junctions on the same volume. An existing installation already has
its own registry and settings.

Compiling requires no game files. Playing requires a compatible, user-supplied
Xbox Series title and the runtime dependencies described in engine/README.md,
including the D3D12 Agility SDK. Install the optional upscaler, controller and
frame-generation components separately as needed. The stock LarpCity and VODKA
builds are separate downloads. This kit contains no game data or prebuilt
runtime, no personal installation registry and no saved progress.

## Build record

The engine is the ASTRAL fork of VODKA 0.7.0. Its compatibility CLI prints
the upstream crate version. The embedded stamp must read
`VODKA-BUILD-ID:ASTRAL-1.1.5;`. Check the launcher product version in the PE
resource. Do not run a previous launcher to stage this build.

The publisher used a Windows MSVC x64 shell with Rust and Cargo 1.98.1, MSVC
19.44.35230, Windows SDK 10.0.26100.0, DXC 1.9.2609.5, Node 24.22.3, pnpm
11.25.0, Python 3.14.2, and populated local caches. Both Cargo builds used
`--locked --offline`. Frontend dependencies used `--frozen-lockfile --offline`.
The launcher production steps were `tsc --noEmit` and `vite build`. The engine
used the default workspace release profile (fat LTO). The launcher used its
own release profile. No title files were involved.

Both executables are unchanged from the final 1.1.5 test build. The only
subsequent source changes were to README.md, BUILD.md, SETUP.txt and
VERIFICATION.txt. The engine build root was `G:\ASTRAL-RC115\build`,
with the engine tree at `engine` and the output directory `target-engine`.
The launcher used `G:\ASTRAL-RC115\build`, with source under `launcher\source`
and output under `target-launcher`. These paths are for independent reproduction
on a separate machine only. Keep the build directories separate from the
offline Git kit. The compiler can embed path strings even with path remapping.

For a repeat comparison, use separate clean directories and separate Cargo
targets. In each PowerShell block, after sourcing the environment script,
set the remapping flags below before entering the project. For the engine,
prepend `-C target-cpu=x86-64-v3 ` to these flags instead of overwriting them.
Use paths without spaces in the remapping flags.

~~~powershell
$env:RUSTFLAGS = "--remap-path-prefix=$PWD=/astral --remap-path-prefix=$env:USERPROFILE=/build --remap-path-prefix=$env:CARGO_HOME=/cargo -C link-arg=/PDBALTPATH:%_PDB% -C link-arg=/Brepro"
~~~

Compare complete SHA-256 hashes before analyzing any differences. Source
paths, native compiler settings and embedded linker metadata can affect
output. A local rebuild alone cannot supply independent signed provenance.
Never claim binary equivalence from a normalized comparison alone.
Reviewers with the complete offline kit can use the following command
from the kit directory. Set `--git` to the checkout of the recorded commit
and supply paths to both independent build outputs. Keep the complete
output and toolchain details. For public ZIPs see the steps below.

~~~powershell
python -B .\review\tools\verify_candidate.py . --git .\review --rebuilt-launcher G:\ASTRAL-RC115\build\target-launcher\release\larp-launcher.exe --rebuilt-engine G:\ASTRAL-RC115\build\target-engine\release\vodka.exe
~~~

## Offline packaging and verification

The source ZIP contains every tracked file of the release and is sufficient
for compilation. Packaging also needs a clean Git checkout. Keep all build
outputs outside that checkout. The packaging tool writes an offline Git
bundle for local verification. The public downloads include the Windows
and source ZIPs. Use the public tag for the Git history.

The pinned Windows 1.1.2 input is the [old release asset](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/v1.1.2/astral-win64.zip).
Its SHA-256 must be `06f2e4dbbc426c2723153a84f2c086bb83669d4aa6a4aef00dcc40b531a59b8f`.
Do not execute or install it. The packaging script reads only the 164
replacement shaders named in SHADERS.txt and eight icon, font license and
runtime notice files. This preserves the curated assets across a launcher
security update. Recompiling shaders with a different DXC may change bytes.
The two executable inputs must come from your own fresh build.

In a new directory, put the original ZIP at `1.1.2.zip` and your clean
build outputs under `work`. Clone the tag and create the local branch the
packager expects. Use an empty output directory. The packaging command
below creates the unsigned distribution layout locally without uploading.

~~~powershell
git clone -c core.autocrlf=false --branch v1.1.5 https://github.com/iGoldenNinja/ASTRAL-Launcher.git .\review
git -C .\review switch -c security/1.1.5-rc
git -C .\review diff --stat c89af4a5c30030294c2886107168cb9bf589dc81 HEAD
python -B .\review\tools\package_candidate.py .\1.1.2.zip .\work\target-engine\release\vodka.exe .\work\target-launcher\release\larp-launcher.exe .\rebuilt --public-ready
python -B .\review\tools\verify_candidate.py .\rebuilt --git .\review
~~~

The verifier expects a complete local kit including the generated Git
bundle and its checksum. It checks file manifests, cross-archive records,
dependency locks and Git blobs without starting the application. For the
public ZIPs compare their hashes with the corresponding release checksums.
Check the source revision in `BUILD-INFO.json` against the tag. Compare the
two independently rebuilt executable hashes with the actual published
executables as well as their recorded hashes.

## Update delivery

See [the release guide](website/RELEASE.md) for the offline preview and gated
GitHub and website publication steps. The website announces only stable
versions. Earlier clients without this feature require one manual upgrade.
Compare changes since 1.1.2 against the public baseline
`c89af4a5c30030294c2886107168cb9bf589dc81`.

## Additional checks

From launcher/source/src-tauri in the build tree, set `ASTRAL_RELEASE_TEST`
to the absolute path of the Windows ZIP. Run `cargo test --locked --release
check_local_release_package_when_provided`. The test extracts the package to
a temporary directory, initializes the three profiles and checks a second
open. Unset the variable afterwards. Leave `ASTRAL_TEST_APP` unset.

The optional command `cargo test --locked --release roundtrip -- --ignored
--nocapture` downloads stock releases from GitHub and essentials from
Microsoft and SDL. It exercises staging and switching using temporary data.
It does not execute any downloaded native library. The remaining legacy
updater tests are outside the active ASTRAL channel flow. Keep the UI,
network trace, UAC and save recovery checks in a disposable Windows system.

See CREDITS.md, THIRD-PARTY-NOTICES.txt and LICENSE for attribution and terms.
