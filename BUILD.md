# Build ASTRAL 1.2.4 for Windows x64

The release uses the ASTRAL launcher in **launcher/source** and the runtime in **engine**. The launcher nested under engine is upstream reference material. Build from the tagged checkout or verified source ZIP. Use a new working folder on local NTFS, separate from your game and previous installation.

## Build environment

The Windows build used Rust and Cargo 1.98.1 for x86_64-pc-windows-msvc, MSVC x64 linker 14.44.35230.0, Windows SDK 10.0.26100.0, resource compiler 10.0.26100.9457, DXC 1.9.2609.5, Node 24.22.3 and pnpm 11.25.0. Install Git and Python 3.11 or later for packaging. Open an x64 developer PowerShell with the C++ build tools, SDK, DXC, Rust and Node tools on PATH. The engine uses x86-64-v3. Do not override the bundled codec sources.

Use the exact Cargo and pnpm lockfiles. The commands assume prepopulated caches. For a first build, populate the dependencies with a locked Cargo fetch for each workspace and a frozen pnpm install in launcher/source before running offline. Check the resulting inputs and keep generated output outside the tracked file set.

## Build commands

Start at the source root. Use a short output path with adequate free space.

~~~powershell
$ErrorActionPreference = 'Stop'
$root = (Get-Location).Path
$work = Join-Path (Split-Path $root) 'build-work'
if (Test-Path -LiteralPath $work) { throw 'Choose a new build folder' }
New-Item -ItemType Directory -Path $work | Out-Null
. .\external-dependencies.example.ps1
if (!$env:CARGO_HOME) { $env:CARGO_HOME = "$env:USERPROFILE\.cargo" }
$env:RC = (Get-Command rc.exe).Source
$env:DXC = (Get-Command dxc.exe).Source
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $env:CARGO_PROFILE_RELEASE_LTO = $null
$env:CARGO_ENCODED_RUSTFLAGS = $null
$flags = "--remap-path-prefix=$root=/astral --remap-path-prefix=$env:USERPROFILE=/build --remap-path-prefix=$env:CARGO_HOME=/cargo -C link-arg=/PDBALTPATH:%_PDB% -C link-arg=/Brepro"

$env:VODKA_BUILD_ID = 'ASTRAL-1.2.3'
Set-Location -LiteralPath "$root\engine"
$env:CARGO_TARGET_DIR = "$work\engine"
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3 $flags"
cargo build --locked --offline --release -p larp
if ($LASTEXITCODE) { throw 'Engine build failed' }
Get-FileHash -LiteralPath "$work\engine\release\vodka.exe" -Algorithm SHA256

$env:VODKA_BUILD_ID = 'ASTRAL-1.2.4'
Set-Location -LiteralPath "$root\launcher\source"
$env:RUSTFLAGS = $flags
$env:CARGO_TARGET_DIR = "$work\app"
pnpm install --frozen-lockfile --offline --package-import-method=copy
if ($LASTEXITCODE) { throw 'Launcher dependencies failed' }
pnpm test
if ($LASTEXITCODE) { throw 'Frontend tests failed' }
pnpm build
if ($LASTEXITCODE) { throw 'Frontend build failed' }
Set-Location -LiteralPath .\src-tauri
cargo build --locked --offline --release
if ($LASTEXITCODE) { throw 'Launcher build failed' }
Get-FileHash -LiteralPath "$work\app\release\larp-launcher.exe" -Algorithm SHA256
cargo test --locked --offline --release -- --test-threads=3
if ($LASTEXITCODE) { throw 'Launcher tests failed' }
Set-Location -LiteralPath $root
python -B tools/test_release.py -v
~~~

For engine unit tests use the engine flags and a fresh target directory. From engine, run the following command. The development tests used a release profile with optimization and LTO disabled, debug information off and 16 code generation units to speed up the test executable builds. Keep those overrides out of the shipped binaries.

~~~powershell
cargo test --locked --offline --release --lib -p larp-gpu -p larp-hle -p larp-overlay -p larp-formats -- --test-threads=3
~~~

The runtime is based on [VODKA 0.8.0](https://git.gtahub.st/github/skuza-oss--vodka/releases/tag/v0.8.0). The launcher uses build ID ASTRAL-1.2.4. This launcher update reuses the unmodified ASTRAL-1.2.3 game executable. Packaging renames larp-launcher.exe to app/ASTRAL.exe. The executable files are unsigned. The source guard in engine/crates/larp-core/src/policy.rs uses the compile-time CARGO_MANIFEST_DIR. This path protects a source tree from accidental game data placement. A different root may change the runtime bytes. Other tools and environment differences can affect reproducibility too.

## Rebuild the optional story trainer

The launcher checks the exact engine digest in launcher/source/src-tauri/src/trainer.rs before attaching the trainer. A different engine build will keep the trainer unavailable. For an independently tested derivative only, record your own verified engine digest in the ASTRAL constant before compiling your launcher. Keep the checks in place. An edited checkout cannot reproduce the official release.

Download the [ViceHook 0.28.1 Windows x64 archive](https://github.com/0x000NULL/vicehook/releases/tag/v0.28.1). Verify the ZIP SHA-256 is `1f680106b9502a3d7cdaec89749875ab07e2cb22f9b08ca73a4272abf6870834` before extracting into `$work\vicehook`. Use bin/ViceHook.dll from this release. The source tree includes the SDK headers, import library, trainer code, generated images and notices. Use the x64 developer shell from above and .NET Framework 4.x for the artwork.

~~~powershell
& .\trainer\Build.ps1 -Output "$work\trainer-build" -RunTests -Art
if ($LASTEXITCODE) { throw 'Trainer checks failed' }
Get-FileHash "$work\trainer-build\Astral.asi", "$work\vicehook\bin\ViceHook.dll"
~~~

Check the two hashes and the generated art against [trainer/files.json](trainer/files.json). The runtime package uses the artwork in trainer/payload. Packaging verifies the exact trainer inventory and rejects changed files. The raw trainer defaults to the right when run outside the launcher. ASTRAL seeds a fresh first session on the left and keeps subsequent user preferences.

## Exact packaging inputs

For exact packaging, use runtime/vodka.exe from the [1.2.3 Windows ZIP](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/v1.2.3/astral-portable-v2-win64.zip) after checking the archive SHA-256 `a23f0dca8e0411c07d63c9bd488943960da60b5aadc7bf4b01002c04caf41266` and executable SHA-256 `bc86a7e007495b8ce3c27825a373f6b41bcd4716df639b3a0ee500d5ef2d0ca5`. The source under `engine` is unchanged. If your local engine build differs, keep it separate for comparison and pass the verified original to the packager.

The script checks these ZIP hashes before reading individual files. Do not run any executable from the reference packages.

| Input | Files reused | SHA-256 |
| --- | --- | --- |
| [ASTRAL 1.1.5 Windows ZIP](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/v1.1.5/astral-portable-v2-win64.zip) | Application icon and three licenses | dfdba87d7359a64aaa31cea7f2cdd9cbc6df6db9418d59f263a905d9a78103d9 |
| [VODKA 0.8.0 Windows ZIP](https://git.gtahub.st/attachments/10711173-4863-49d4-81e8-0477b8805eac) | 183 replacement shader files and six licenses or notices | a5aff08c3e97dff451f5f7031378986ee25431abc7934e6fcfe13f7d9730c907 |

Keep the full [shader inventory](SHADERS.txt) together including the NVIDIA override. The 86 metadata files matched local compilation. The 97 DXIL binaries differed. The Windows package uses the original upstream shader bytes used during field tests. The build process may generate other shader files under engine/target or in the Cargo target directory. Those outputs are outside the package.

The launcher uses BLAKE3 to check VSH5 key-bound bodies and VICBLOB1 payloads before creating NTFS hard links. The runtime rechecks the files and handles device compatibility. Only enable new version pairs in shared_shaders.rs after verifying both file formats, cache keys and temporary-file replacement on both sides. Never link a cache from an engine that modifies a shared file in place.

Use a clean Git checkout with automatic line-ending conversion disabled. The packaging verifier needs the local security/1.2.4-rc branch pointing at the release commit. A source ZIP alone lacks Git history. Use a fresh checkout of the release tag to reconstruct the offline Git bundle. Save the two reference ZIPs under their original names in the build-work folder above.

~~~powershell
git switch -c security/1.2.4-rc v1.2.4
python -B tools/package_candidate.py "$work\astral-portable-v2-win64.zip" "$work\vodka-win64.zip" "$work\engine\release\vodka.exe" "$work\app\release\larp-launcher.exe" "$work\kit" --public-ready --trainer-asi "$work\trainer-build\Astral.asi" --vicehook-dll "$work\vicehook\bin\ViceHook.dll"
if ($LASTEXITCODE) { throw 'Packaging failed' }
python -B tools/verify_candidate.py "$work\kit" --git .
if ($LASTEXITCODE) { throw 'Verification failed' }
python -B tools/release.py "$work\kit" "$work\preview"
~~~

All three commands run locally. Nothing is uploaded. The bundle is only for offline verification. Each ZIP contains its own CONTENTS.sha256. BUILD-INFO.json binds the source manifest and the two executable digests. Compare every downloaded file with the hash list for that specific release.

## Test an actual Windows ZIP

In the launcher test environment, set ASTRAL_RELEASE_TEST to the absolute Windows ZIP path. Run cargo test --release --locked --offline check_local_release_package_when_provided. This exercises extraction, rejection of a stale library, first run and reopening using a disposable directory. Clear the variable afterwards. Use only disposable saves for further tests.

See [release delivery](website/RELEASE.md) for the owner decision, optional external review, GitHub release, website and stable feed checks. [Verification limits](VERIFICATION.txt) lists the remaining hardware and save checks.

## Verifying optional downloads

Run the following from the launcher Rust project after the normal tests. The two tests contact GTA HUB and LARP City and use disposable folders. They verify, unpack and inspect the archives without running the game or plugins.

```powershell
cargo test --release --locked --offline -- --ignored upstream_kit_roundtrip live_verified_download_and_stage
```

No Homestead package is included in either ASTRAL archive. Review its public project and terms before using it.

For an offline Homestead receipt and staging check, set `ASTRAL_HOMESTEAD_QA` to a disposable folder containing the original `Homestead-0.3.0.zip`, the publisher’s tag metadata as `release.json`, `mod.txt` and `pengvin.txt` with their corresponding `.minisig` files. Run `cargo test --release --locked --offline publisher_archive_round_trip -- --ignored`. Keep those third-party fixtures out of the launcher and source distribution.

Run `cargo test --release --locked --offline website_matches_github_release -- --ignored` for a live, read-only check of the current Windows release. Cargo uses local dependencies while the test itself contacts the public release endpoints.
