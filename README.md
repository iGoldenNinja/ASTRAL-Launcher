# ASTRAL Launcher

**One Windows launcher for ASTRAL, VODKA and LARP.** Use a shared copy of your story saves, switch between builds, and limit how many CPU cores work on shaders while you use your PC.

[Download for Windows](https://astral-launcher-win.pages.dev/) · [Release 1.1.2](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.1.2) · [Setup guide](SETUP.txt) · [Build from source](BUILD.md)

## Review before installing

The [v1.1.2 source tree](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/v1.1.2) contains the files from the published source kit. You can read them here without installing anything. The repository also includes this guide, Git settings, setup and test notes, and a copy of the Windows package manifest.

| What to inspect | Where to look |
| --- | --- |
| Every file shipped in the Windows ZIP, with SHA-256 | [Windows file list](WINDOWS-CONTENTS.sha256) |
| Source kit contents and SHA-256 | [Source file list](CONTENTS.sha256) |
| Launcher interface and build selector | [Home and settings](launcher/source/src/main.ts) · [Updates and saves](launcher/source/src/library.ts) |
| What gets downloaded, verified and installed | [Release metadata and ZIP checks](launcher/source/src-tauri/src/releases.rs) · [Build installation](launcher/source/src-tauri/src/channels.rs) · [Runtime downloads](launcher/source/src-tauri/src/runtimes.rs) |
| Save import, backups and shared profiles | [Import](launcher/source/src-tauri/src/save_import.rs) · [Sharing](launcher/source/src-tauri/src/shared_saves.rs) |
| Local hardware estimates | [Device detection](launcher/source/src-tauri/src/hardware.rs) · [Rating rules](launcher/source/src/readiness.ts) |
| Starting a game and limiting shader CPU use | [Process management](launcher/source/src-tauri/src/process.rs) · [Physical core limit](launcher/source/src-tauri/src/shader_limit.rs) |
| Runtime and F10 settings menu | [Engine crates](engine/crates) · [Menu drawing](engine/crates/larp-hle/src/settings/menu/look.rs) · [Shader list](SHADERS.txt) |
| Tests and known limits | [Frontend tests](launcher/source/tests) · [Rust code and tests](launcher/source/src-tauri/src) · [Release checks](VERIFICATION.txt) |

The ASTRAL launcher lives in [launcher/source](launcher/source). The older launcher in the engine tree belongs to the upstream project. Some shader files are too large for GitHub's text preview. Use **Raw** or the source ZIP to read those locally.

## Check the Windows download

The [GitHub release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.1.2) calls the Windows package `astral-win64.zip` so the updater can find it. The [website](https://astral-launcher-win.pages.dev/) calls the same file `ASTRAL-1.1.2-Windows.zip`. Both have this SHA-256 digest.

```text
06f2e4dbbc426c2723153a84f2c086bb83669d4aa6a4aef00dcc40b531a59b8f
```

Run the command for your downloaded file in PowerShell.

```powershell
Get-FileHash .\astral-win64.zip -Algorithm SHA256
# Or, for the website download
Get-FileHash .\ASTRAL-1.1.2-Windows.zip -Algorithm SHA256
```

Stop if the hash differs. The executables are unsigned. A matching hash confirms the download matches the published file. Read the [test scope and limitations](VERIFICATION.txt) before running it. The attached `ASTRAL-1.1.2-source.zip` is the original source kit. GitHub also generates its own source archives from the repository, which include the extra documentation and have different hashes.

## First launch

1. Extract the Windows ZIP into a new writable NTFS folder. Keep `app` and `runtime` together. Open `app\ASTRAL.exe`.
2. Choose your own compatible game folder on any drive. Select **Install essentials** for D3D12 Agility and SDL3. No game files or saves are included.
3. To bring your progress across, make a backup first. Select **Import saves** and check both paths. Import replaces the full destination save folder, including its autosave. ASTRAL backs up the previous copy and leaves your source in place.
4. Open **Updates & saves → Build updates** to review optional VODKA and LARP releases. For future ASTRAL updates, enter `iGoldenNinja/ASTRAL-Launcher` under **ASTRAL on GitHub** and choose **Save source**. Version 1.1.2 starts with that field blank. Downloads require approval.

See the [setup guide](SETUP.txt) for system requirements, separate saves and shader preparation.

## Credits and license

ASTRAL is an independent fork of [VODKA 0.7.0](https://github.com/skuza-oss/vodka/releases/tag/v0.7.0) with an F10 menu adapted from LarpCity. See the [GPL license](LICENSE), [credits](CREDITS.md) and [third-party notices](THIRD-PARTY-NOTICES.txt).
