# ASTRAL Linux 1.2.5 · Source and build inputs

For an exact rebuild, download the [complete source kit](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v1.2.5/ASTRAL-Linux-1.2.5-source-kit.tar.gz) and [checksums](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v1.2.5/SHA256SUMS). Check the source archive with sha256sum, extract it and enter ASTRAL-Linux-1.2.5. The browsable Linux Git tree keeps large upstream archives and native binaries in the kit. GitHub’s automatic source archives omit those inputs.

The complete source kit contains the launcher source, tests, a complete frozen set of runtime inputs, two engine source snapshots, the PengVIn signed reference evidence and both trainer implementations. The launcher lives in `launch.py` and `astral/`. The original user interface is in `astral/window.py` and `astral/style.py`.

Review the sources and the supplied hashes before running any code. Use a private unprivileged account on Linux. The baseline used here was Ubuntu 24.04.5 on x86-64-v3, Python 3.12.3, GTK 3.24, GNU g++ 13.3.0, binutils 2.42, Rust 1.100.1, OpenSSL 3 and dpkg 1.22.6. See [First steps](FIRST-STEPS.md) for desktop requirements.

## Verify and package the exact inputs

From the directory containing this document, run these commands. The output directory must be new. Set aside approximately 2 GiB for packaging and validation. Keep the source and output outside game folders.

```sh
sha256sum -c CONTENTS.sha256
./ASTRAL.sh --self-test
python3 -B tools/verify_pengvin.py upstream
out=$(mktemp -d)
python3 -B tools/package.py --deb "$out/release"
(cd "$out/release" && sha256sum -c SHA256SUMS)
```

The portable tar and Debian package contain only the 66 application files plus Debian metadata, a desktop entry and license. The Debian package contains no maintainer scripts. The fixed package timestamp is 1797859200. Building diagnostic `files.json` and `unsigned-request.json` files cannot sign or publish a release.

| Linux package | Expected SHA-256 |
| --- | --- |
| ASTRAL-Linux-1.2.5-x86_64.tar.gz | `92db9705b3e0a4242c7e4f327d87501db949dd777a99c896612fd35a296e3bf4` |
| astral-launcher-linux_1.2.5-1_amd64.deb | `48e49b37b82dd648008272ec0133744470e7d923477802c1f98ceb4d1325f666` |

## Component origins

- [VODKA 0.8.1](https://github.com/skuza-oss/vodka/releases/tag/v0.8.1) for Linux uses the original `vodka-linux-x86_64.tar.gz`. Digest `d0257c337cb826c4de482ebf53587add5b371c05710fbf974bf7ad2a38286e48`. The executable digest is `f48d913f99a127c7f398f8f8f375a77fc6ed1d9192754c05b188052cdefda0a5`. See `upstream/vodka-src.tar.gz` for the matching source tag at `da4549a766325faecbd58d7c0b830b1614d2b44b`. Upstream Linux instructions and notices are within these archives. The stock launcher is skipped when deploying the runtime. This kit uses the upstream executable as received. Its binary was not rebuilt here.
- [PengVIn on Radicle](https://radicle.network/nodes/oak.radicle.garden/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b) 0.3.0 main at `bd66bedcb0c35edd55cee7e90a3a0a9e207dce47`. `upstream/pengvin-src.tar` is a Git archive from the signed main reference. See the two public Git bundles in `upstream/`. The verifier checks the owner-specified repository identifier, original identity signature, single maintainer delegate, 129 signed reference records with parent links, the signed head and all 2,238 files. This authenticates the selected upstream snapshot. ASTRAL's builds remain independent and unsigned. See [Radicle’s protocol guide](https://radicle.dev/guides/protocol).
- The [Windows ASTRAL 1.2.1 release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.2.1) provides the artwork and story trainer. The Windows trainer source and SDK were copied from its source ZIP, SHA-256 `3f1416a4fdcb8dca489bbf1f75f13489b8205e17b974d03bc6f78f23ac6361cd`. `trainer-windows/Build.ps1` contains the x64 Visual Studio build recipe. ViceHook 0.28.1 is an external runtime. Its attribution and licensing are in `payload/trainer/notices`. The Linux trainer adapter under `trainer-linux` uses the public C header for native ABI 1.4.

## Rebuilding the bundled PengVIn driver

Normal installations use the included driver. These steps are only for reproducing the x86-64-v3 build. Use the source kit on the baseline system with the development packages in the optional section of [First steps](FIRST-STEPS.md). The build used Ubuntu's XCB Keysyms 0.4.0 static library (SHA-256 `d62d1b7682caa3bf570a7d42fb4c413b77c96a346c8172cfd44240adacdbcb43`), Meson 1.13.0, Mako 1.4.3, MarkupSafe 3.0.4, packaging 26.4 and PyYAML 6.0.5. Activate the matching Python environment first. Choose a fresh build path with no spaces.

```sh
build=$(mktemp -d)
JOBS=6 bash tools/build_radv.sh upstream "$build/radv"
diff -r payload/radv "$build/radv/out"
```

The script checks the source hashes, applies PengVIn’s original patch, uses local libdrm 2.4.133 and Wayland protocols 1.49 archives and builds without downloading subprojects. It does not install a system driver. The library SHA-256 is `33dacd8829fce4c626776c0fb7a529e1df6ce1bac40e7fb474659785e9d138b6`. See [driver notices](notices/radv/README.md) for licenses and source links. The Mesa snapshot in this kit was created from a Mesa Git checkout using the following command.

```sh
git archive --format=tar --prefix=mesa-26.3.1/ fec8830e9c94b1d67f3d8469467d5529fb2978cd | gzip -n -5 > mesa-26.3.1.tar.gz
```

## Native trainer

```sh
work=$(mktemp -d)
bash trainer-linux/build.sh "$work/native"
bash trainer-linux/check.sh "$work/native"
cmp "$work/native/libastral.so" payload/pengvin/Astral/libastral.so
```

The locally reproduced trainer digest is `9acbb00bc904654b5638f515f6448734c9b9d4cdb31a19e3c122af66858c7103`. The tests simulate a player and input. A host-provided output surface is required to display the menu. The native edition leaves unsupported Windows-only commands unavailable.

## Rebuilding the native engine

Use a new dedicated environment with rustup, Git, build-essential, pkg-config, glslang-tools and CMake. The source contains a pinned toolchain. For a network-free build, first populate the Cargo cache for the unmodified lockfile. The reference workspace was `/home/qa/pengvin` with `HOME=/home/qa`. The upstream source explicitly embeds the Cargo manifest directory in its game-data path policy. Moving the source directory can change the binary. A second clean target at the same source path matched the supplied executable.

```sh
root=$PWD
mkdir "$HOME/pengvin"
tar -xf upstream/pengvin-src.tar -C "$HOME/pengvin"
cd "$HOME/pengvin"
printf '%s' 'bd66bedcb0c35edd55cee7e90a3a0a9e207dce47' > .snapshot
export CC=gcc CXX=g++
export CARGO_TARGET_DIR="$HOME/build"
export CARGO_PROFILE_RELEASE_STRIP=debuginfo
export RUSTFLAGS="-C target-cpu=x86-64-v3 --remap-path-prefix=$HOME=/builder -C linker=gcc"
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo build --locked --offline --release --no-default-features -p pengvin -j 6
sha256sum "$CARGO_TARGET_DIR/release/pengvin"
cmp "$CARGO_TARGET_DIR/release/pengvin" "$root/payload/pengvin/pengvin"
cd "$root"
```

Expected native CLI hash `887d0788a1f2d6d44050e82e0c01f55b91173620213ed443110639736cc65d5e`. The default driver is included with this Linux launcher. Optional CPU-specific builds stay on the destination PC.

## QA without game data

Install Xvfb and xauth for UI checks. Run these in a temporary profile using only trusted fixtures. A release output from the first section is required for the update check.

```sh
python3 -B -m unittest discover -s tests -v
python3 -B tests/save_layouts.py upstream/vodka-src.tar.gz upstream/pengvin-src.tar
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/screens.py "$out/screens"
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/switches.py
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/activity_ui.py "$out/activity"
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/story_ui.py "$out/stories"
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/discovery_ui.py
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/full_update.py "$out/release"
python3 -B tools/check_host.py upstream
```

The Saves tests use disposable player and story records. For optional offline checks with an existing private QA runtime, see `python3 -B tests/story_runners.py --help`. Supply only a dedicated, disposable test prefix. The checks use the shipped VODKA script and PengVIn dry run. They do not test gameplay, rendering or actual slot reloads.

The Discord tests use a disposable Unix socket and a local child process. No connection to a real Discord session is required. The activity UI check uses an empty client list and a temporary profile. It captures a compact day preview and a night preview with sharing enabled.

The host check needs the Rust dependencies in your local Cargo cache. It adds only two test modules to a temporary loader copy. The simulation uses static answers for game queries. The update check uses an ephemeral key, simulated older client and local metadata transport. No authentic feed or private release key is provided. The actual app checks the original public key. Never substitute test inputs for a real release decision.

These tests establish packaging, rendering command and data-layout behavior. Validate real game launches, rendering, controls, exact-slot saving and reloading, normal suspend and restart on physical hardware before making compatibility or performance claims.

## Optional story mod checks

The normal offline test suite covers the engine allowlist, publisher URLs, native mod policy, disabled defaults, changed files, rejected paths and separate preferences. Run the following from the complete source kit under a regular user to exercise the GTK controls and the published downloads.

```sh
xvfb-run -a -s '-screen 0 1550x990x24' python3 -B tests/catalog_ui.py
python3 -B tests/catalog_downloads.py --download
```

The second command downloads both Homestead packages and Random Weather from their publishers to a temporary profile. It stages the packages and checks data retention, independent switches and corruption handling without executing the libraries. The optional test fixture in `tests/catalog_host.rs` exercises discovery and native entry points when appended to the pinned PengVIn loader's mods module in a disposable checkout. That test runs third-party code. Use a disposable environment with no game or personal files. The fixture needs `ASTRAL_TEST_FOLDER` set to the verified session directory and `ASTRAL_TEST_KEYS` set to the expected comma-separated package IDs. Offline host tests do not exercise live gameplay.
