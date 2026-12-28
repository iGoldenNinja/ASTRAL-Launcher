# ASTRAL Launcher 1.2.5

**One Windows launcher for ASTRAL, VODKA and LARP.** Use a shared copy of your story saves, switch between builds, and limit how many CPU cores work on shaders while you use your PC.

**Windows x64.** Both executables are unsigned. Check the ZIP’s SHA-256 before you run the launcher. You’ll need your own game files.

[Setup guide](SETUP.txt) · [Build from source](BUILD.md) · [Review scope](VERIFICATION.txt) · [Packaging script](tools/package_candidate.py) · [Archived 1.1.2 site](website/1.1.2/README.md)

## Upgrading from an earlier version

**Using public 1.1.4, 1.1.5, 1.2.0 through 1.2.4?** Back up your saves separately and close the game. Open **Updates & saves → Builds & mods → Check now**. Review ASTRAL 1.2.5, choose **Download & install** and reopen the launcher. You can decline the update. For an earlier version, see [Release history and rollback](https://astral-launcher-win.pages.dev/history).

**Coming from 1.1.2?** Keep your old installation and back up your saves separately. Download the new Windows ZIP manually. Extract it into a new, empty NTFS folder, run **Install essentials** and import only saves. Follow these steps for earlier test builds too.

The 1.1.2 updater may report a missing ZIP. Its package name has been retired to prevent old libraries from carrying over. Leave DLLs, settings, the build registry and the old runtime in the original folder.

## Updating Homestead

Choose **Updates & saves → Builds & mods → Check now** or enable **Check for updates at startup**. Auto updates only appear for ASTRAL supported mods. The launcher checks installed Homestead packages against the publisher’s signed release list. Mods you copy in yourself stay outside the update checks.

Under **Mods**, review the offered version and choose **Download** to approve it. The progress bar shows percentage and data transferred. Wait for verification, back up your saves and select **Enable** on the **Mods** tab when you want to use the new version. The previous archive stays on disk.

ASTRAL launcher updates use the website’s Cloudflare R2 download after checking the release against GitHub. If the website is temporarily unavailable before download starts, GitHub can supply the same approved package. Homestead continues to download directly from its publisher.

## What changed in 1.2.5

- Prepare Shaders remembers large local NTFS archives that were fully scanned and contained no shaders. Repeat preparation can skip them when their identity and change information match. The initial scan can take longer. This affects preparation time. We found no repeatable gameplay FPS increase.
- If you have restored or replaced game files, select ASTRAL and choose **Game & Paths → Review storage → Rescan all archives**. This runs Prepare Shaders once with a full scan. Existing translations remain available.
- Check the graphics package before installing LARP. Choose NVIDIA, AMD or Intel Arc when prompted. LARP 1.4 adds four 16:10 sizes. Review storage can set aside eligible older LARP driver cache folders. They remain on disk until you remove them.
- This build keeps the RTX 5080 first-indirect guard, replacement shaders and optional trainer files. Close the launcher completely and reopen it after installing, before starting the game or enabling mods.

## Features from 1.2.4

- **Find existing progress.** ASTRAL checks common VODKA and LARP locations across local drives, even after it creates an empty player profile. On Home, choose **Existing saves found** to review the results. The list is always available in **Saves**.
- **Keep control of imports.** Check the source folder, slot count and newest date. Nothing is copied until you confirm. Back up your progress separately first.
- Version 1.2.4 retained the 1.2.3 game executable, shaders and trainer.

## Features from 1.2.3

- **Saves** sits between Mods and Console. **Latest** opens the main library as usual. **Pin** starts a separate story from one chosen slot on every Play. **New Prologue** creates an empty story profile for the game to initialize. Choose **Continue latest** on a story to keep playing that copy. To return to your main saves, select **Latest**. Select Player when the game asks. The first run of a new story can include the game’s initial setup.
- **F10 → Display** now matches the dark F9 panel. Both display **Average FPS (native)** by default. Choose 10, 30 or 60 seconds, or the full session. The average divides native frames by elapsed time. The recent windows use approximately one-second samples. Output FPS includes generated frames.
- Choose the F9 headline rate, frame graph, lows, resolution, pipeline details and average row. The F10 header keeps the average visible even if F9 is hidden.
- **Game activity on Discord** is off by default. Open the Discord icon to share the game title, GTA VI logo and elapsed time during Play. The launcher talks to your local Discord desktop client. No sign-in, server invite or bot token is required. Your privacy controls apply. Some Discord views can show the existing application registration name.
- **Start `app/ASTRAL.exe`**. Older clients expect `runtime/vodka.exe` inside the ZIP. At first launch the verified ASTRAL engine becomes `runtime/ASTRAL.exe` with the same SHA-256. Original VODKA and LARP installs keep their names. Check the supplied manifests before opening the launcher.
- **Builds & mods** shows supported mod updates and download progress. ASTRAL packages are mirrored on the website and GitHub.

## Keeping your stories

Open **Saves → VODKA & LARP saves** to review existing progress. ASTRAL checks common locations on local Windows drives and lists compatible stories by newest save. You can use **Search again** after connecting a drive or **Pick folder** to search a custom games library. For a backup or a deeply nested install, select its data or saves folder directly. Discovery stays on this PC. Confirming an import backs up and replaces your main save folder, including the autosave. The original stays in place. Select **Latest** to play your imported progress.

With shared saves on, the selection follows the shared library. Separate mode remembers a choice per build. If a pinned source disappears or changes, select it again or choose Latest. Use the same build when possible as save compatibility varies. ASTRAL keeps up to 32 story folders per library and never automatically deletes one. Use **Open folder** and archive the entire folder outside the installation with the game and launcher closed to free space. Each continued story has up to two recovery copies in its own `backups` folder. Keep an independent backup of all your progress. Earlier launchers do not list these new stories.

## Supported builds and mods

- **Mods → Homestead** lets you download version 0.3.0 from [seven on GTA HUB](https://git.gtahub.st/seven/homestead). It starts off. Back up your saves, check Native mods, then choose **Enable**. In story mode press **H** on foot in free roam. Disable it before the next launch to stop loading it. Purchases and settings can affect other slots in the same save folder.
- **Builds & mods** checks [VODKA on GTA HUB](https://git.gtahub.st/github/skuza-oss--vodka) and [LARP City](https://git.larpcity.xyz/larpcity/larp). If LARP City cannot be reached, an explicitly labelled 1.3.1 archive can be offered to a missing or older installation. It must match the pinned SHA-256. The live version check remains unavailable until the project responds.
- The bundled engine stays on the ASTRAL fork of VODKA 0.8.0. The [Linux launcher](https://astral-launcher-win.pages.dev/linux) has its own downloads. Random Weather is exclusive to PengVIn.

## Trainer and overlay

- **F9** cycles through the compact panel, the full performance panel and off. The Wide layout in ASTRAL starts dark in the top right. It separates displayed FPS from real FPS during frame generation. Use **F10 → Display** to adjust the position, scale or opacity. A previously saved corner takes priority.
- **Mods → ASTRAL Trainer** adds an optional story menu for game **1.0.2.1** with **ASTRAL 1.2.5** or **VODKA 0.8.1**. It starts off. A one-time tip opens Mods. Inspect your mods, back up saves, turn on **Native mods** if needed, then choose **Enable**. The trainer starts on the left, opposite F9. On the next game launch use **F4** or **RB / R1 + D-pad Down**. Choose **Disable** before the next launch to play without it.
- The launcher checks the game, runtime and bundled files before loading the trainer. An extra mods folder, conflicting native plugins or an inherited restriction can suspend it. No plugins move and no running game is changed. Your normal native-mod settings still apply. Read the [trainer guide](trainer/payload/Trainer.md) before use. Changes can persist in saves.

## Features retained from 1.2.0

- The ASTRAL runtime now uses **VODKA 0.8.0**. It retains the [NVIDIA first-use guard](engine/crates/larp-gpu/src/nvbind.rs) for indirect draw and mesh pipelines. This targets a crash seen on an RTX 5080. Other crashes can have different causes.
- Switch installed builds without reloading the launcher window. Home stays visible while the launcher checks paths and runtimes.
- **Settings → Advanced → Share compatible shaders** is on by default for the managed ASTRAL 1.2 and VODKA 0.8 caches. Files stay local to this installation. Reusing them after a switch or update depends on the cache format, settings and graphics driver. ASTRAL 1.1.5 translations need a fresh pass unless a compatible VODKA cache can supply them.
- **Settings → Advanced → ASTRAL CPU scheduling** offers six render and six translation workers with your normal cap or a temporary 40 FPS limit. Standard remains the default. The cap can lower CPU load at the cost of peak FPS. It applies to ASTRAL gameplay only. Shader preparation has a separate core slider.
- ASTRAL leaves NVIDIA application profiles unchanged and uses a dark F10 menu with ASTRAL styling. Prepare shaders again if prompted.
- The launcher warns when the engine reports a late shutdown or pending save timeout after a successful process exit. **Save in-game and wait for the save indicator to disappear before closing.** Check the latest slot before you continue. The launcher keeps up to ten automatic shared-session backups within 2 GiB. Keep your own separate copy too.
- **Updates & saves → Release history** links to the original downloads and full hashes. Rollback is a manual clean extraction into a separate folder. Newer saves may be incompatible with an older runtime. Startup checks only offer newer versions.

## Field test limits

On one RTX 5080 and Ryzen 9 5900X, the 0.8.0 test build completed 108 gameplay sessions without the target crash. Every window-close trial missed the one-second suspension deadline. Some runs logged dropped indirect operations. A zero exit status cannot confirm that the last action was saved. The shipped engine, launcher and dependency lock have since changed. See [verification and limits](VERIFICATION.txt).

## Review before running

| What to inspect | Where to look |
| --- | --- |
| Launcher interface and build selector | [Home and settings](launcher/source/src/main.ts) · [Updates and saves](launcher/source/src/library.ts) |
| What gets downloaded, verified and installed | [Release metadata and ZIP checks](launcher/source/src-tauri/src/releases.rs) · [Build installation](launcher/source/src-tauri/src/channels.rs) · [Runtime downloads](launcher/source/src-tauri/src/runtimes.rs) |
| Save import, backups and shared profiles | [Discovery](launcher/source/src-tauri/src/save_discovery.rs) · [Import](launcher/source/src-tauri/src/save_import.rs) · [Sharing](launcher/source/src-tauri/src/shared_saves.rs) |
| Local hardware estimates | [Device detection](launcher/source/src-tauri/src/hardware.rs) · [Rating rules](launcher/source/src/readiness.ts) |
| Starting a game and limiting shader CPU use | [Process management](launcher/source/src-tauri/src/process.rs) · [Physical core limit](launcher/source/src-tauri/src/shader_limit.rs) |
| Optional trainer and dependencies | [Integration](launcher/source/src-tauri/src/trainer.rs) · [Trainer source](trainer/source) · [Inventory](trainer/files.json) · [Credits](trainer/payload/notices/CREDITS.md) |
| F9 layout and graph | [Layout](engine/crates/larp-overlay/src/perf/layout.rs) · [Drawing](engine/crates/larp-overlay/src/perf/draw.rs) · [Frame time](engine/crates/larp-overlay/src/perf/graph.rs) |
| Runtime and F10 settings menu | [Engine crates](engine/crates) · [Menu drawing](engine/crates/larp-overlay/src/settings/draw.rs) · [Shader list](SHADERS.txt) |
| Tests and known limits | [Frontend tests](launcher/source/tests) · [Rust code and tests](launcher/source/src-tauri/src) · [Release checks](VERIFICATION.txt) |

The ASTRAL launcher lives in [launcher/source](launcher/source). The older launcher in the engine tree belongs to the upstream project. Some shader files are too large for GitHub's text preview. Use **Raw** or the source ZIP to read those locally.

## Verify the download

Download `SHA256SUMS.txt` from the same release page as your ZIP. The website names the Windows file `ASTRAL-1.2.5-Windows.zip`. GitHub names it `astral-portable-v2-win64.zip`. The two files have the same SHA-256.

Run `Get-FileHash .\ASTRAL-1.2.5-Windows.zip -Algorithm SHA256` in PowerShell, using the filename you downloaded. Compare the full hash to the corresponding entry. Stop if it differs. Each ZIP lists its files in `CONTENTS.sha256`. The Windows ZIP includes `BUILD-INFO.json` with the source revision, source manifest digest and executable hashes.

These checks detect file differences. They cannot authenticate the publisher. The engine and native mods run with your account’s permissions. Use a disposable Windows environment and synthetic saves for testing.

## First launch

1. Extract the Windows ZIP into a new writable NTFS folder. Keep `app` and `runtime` together. Open `app\ASTRAL.exe`.
2. Choose the folder containing your game EXE and its .rpf archives together on any drive. Select **Install essentials** for D3D12 Agility and SDL3. No game files or saves are included.
3. To bring your progress across, make a backup first. Select **Import saves** and check both paths. Import replaces the full destination save folder, including its autosave. ASTRAL backs up the previous copy and leaves your source in place.
4. Open **Updates & saves → Builds & mods** to review optional VODKA and LARP releases. You can disable **Check for updates at startup** and use **Check now** at any time.

See the [setup guide](SETUP.txt) for system requirements, separate saves and shader preparation.

## Credits and license

ASTRAL is an independent fork of [VODKA 0.8.0](https://git.gtahub.st/github/skuza-oss--vodka) with its own launcher and in-game styling. See the [GPL license](LICENSE), [credits](CREDITS.md) and [third-party notices](THIRD-PARTY-NOTICES.txt).
