# ASTRAL Launcher 1.1.4

**One Windows launcher for ASTRAL, VODKA and LARP.** Use a shared copy of your story saves, switch between builds, and limit how many CPU cores work on shaders while you use your PC.

**Windows x64.** Both executables are unsigned. Check the ZIP’s SHA-256 before you run the launcher. You’ll need your own game files.

[Setup guide](SETUP.txt) · [Build from source](BUILD.md) · [Review scope](VERIFICATION.txt) · [Packaging script](tools/package_candidate.py) · [Archived 1.1.2 site](website/1.1.2/README.md)

## Clean installation required

**Coming from 1.1.2?** Keep your old installation and back up your saves separately. Download the new Windows ZIP manually. Extract it into a new, empty NTFS folder, run **Install essentials** and import only saves. Follow these steps for earlier test builds too.

The 1.1.2 updater may report a missing ZIP. Its package name has been retired to prevent old libraries from carrying over. Leave DLLs, settings, the build registry and the old runtime in the original folder.

## What changed

- If the game cannot find `appdata0.rpf`, Home now shows **Choose Folder**. Select the folder containing `game_scarlett_master.exe` and the original `.rpf` archives together. Verify your source files if the archive is present but unreadable.
- Local hardware estimates recognize the Radeon RX 9070 XT. The rating is an estimate and Radeon support remains experimental.
- ASTRAL checks a fixed website announcement once at startup and confirms any newer version against the official GitHub release. Downloads require approval. No GitHub account or repository entry is needed. See the [release workflow](website/RELEASE.md).
- PC Setup validates the inherited drive before the optional elevated pagefile action. The fixed command asks Windows for the system directory.
- Build updates transfer only complete, pinned runtime packages. Start in a new folder so a previous updater cannot carry unverified files forward.
- Both launcher locks use serde_json 1.0.157. The ASTRAL VISE check reads a typed set of manifest fields.
- Saved games lists up to ten automatic shared-session backups with a combined 2 GiB limit across builds. It shows total backup usage separately. Initial profiles, import backups and legacy folders remain separate. Shader preparation and driver profile jobs never rotate these copies.

## Review before running

| What to inspect | Where to look |
| --- | --- |
| Launcher interface and build selector | [Home and settings](launcher/source/src/main.ts) · [Updates and saves](launcher/source/src/library.ts) |
| What gets downloaded, verified and installed | [Release metadata and ZIP checks](launcher/source/src-tauri/src/releases.rs) · [Build installation](launcher/source/src-tauri/src/channels.rs) · [Runtime downloads](launcher/source/src-tauri/src/runtimes.rs) |
| Save import, backups and shared profiles | [Import](launcher/source/src-tauri/src/save_import.rs) · [Sharing](launcher/source/src-tauri/src/shared_saves.rs) |
| Local hardware estimates | [Device detection](launcher/source/src-tauri/src/hardware.rs) · [Rating rules](launcher/source/src/readiness.ts) |
| Starting a game and limiting shader CPU use | [Process management](launcher/source/src-tauri/src/process.rs) · [Physical core limit](launcher/source/src-tauri/src/shader_limit.rs) |
| Runtime and F10 settings menu | [Engine crates](engine/crates) · [Menu drawing](engine/crates/larp-hle/src/settings/menu/look.rs) · [Shader list](SHADERS.txt) |
| Tests and known limits | [Frontend tests](launcher/source/tests) · [Rust code and tests](launcher/source/src-tauri/src) · [Release checks](VERIFICATION.txt) |

The ASTRAL launcher lives in [launcher/source](launcher/source). The older launcher in the engine tree belongs to the upstream project. Some shader files are too large for GitHub's text preview. Use **Raw** or the source ZIP to read those locally.

## Verify the download

Download `SHA256SUMS.txt` from the same release page as your ZIP. The website names the Windows file `ASTRAL-1.1.4-Windows.zip`. GitHub names it `astral-portable-v2-win64.zip`. The two files have the same SHA-256.

Run `Get-FileHash .\ASTRAL-1.1.4-Windows.zip -Algorithm SHA256` in PowerShell, using the filename you downloaded. Compare the full hash to the corresponding entry. Stop if it differs. Each ZIP lists its files in `CONTENTS.sha256`. The Windows ZIP includes `BUILD-INFO.json` with the source revision, source manifest digest and executable hashes.

These checks detect file differences. They cannot authenticate the publisher. The engine and native mods run with your account’s permissions. Use a disposable Windows environment and synthetic saves for testing.

## First launch

1. Extract the Windows ZIP into a new writable NTFS folder. Keep `app` and `runtime` together. Open `app\ASTRAL.exe`.
2. Choose the folder containing your game EXE and its .rpf archives together on any drive. Select **Install essentials** for D3D12 Agility and SDL3. No game files or saves are included.
3. To bring your progress across, make a backup first. Select **Import saves** and check both paths. Import replaces the full destination save folder, including its autosave. ASTRAL backs up the previous copy and leaves your source in place.
4. Open **Updates & saves → Build updates** to review optional VODKA and LARP releases. You can disable **Check for updates at startup** and use **Check now** at any time.

See the [setup guide](SETUP.txt) for system requirements, separate saves and shader preparation.

## Credits and license

ASTRAL is an independent fork of [VODKA 0.7.0](https://github.com/skuza-oss/vodka/releases/tag/v0.7.0) with an F10 menu adapted from LarpCity. See the [GPL license](LICENSE), [credits](CREDITS.md) and [third-party notices](THIRD-PARTY-NOTICES.txt).
