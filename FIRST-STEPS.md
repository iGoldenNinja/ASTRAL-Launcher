# ASTRAL for Linux · First steps

This is an experimental release for 64-bit Linux. Physical GPU gameplay and long sessions still need testing. Start with an independent copy of your saves. The current target is Ubuntu 24.04 or another x86-64 desktop with glibc 2.39 or newer, Python 3.11 or newer, GTK 3 and a processor supporting x86-64-v3 including AVX2.

**Already on Linux 1.2.1 through 1.2.4?** Choose Updates → Check now → Review update, approve Download & stage, close ASTRAL and reopen the original shortcut. Use the same user account and XDG folders. Confirm the launcher says 1.2.5. This path keeps the original installation and its recovery option. If you installed the original .deb, its system package version can still show 1.2.1 while your user-selected launcher reports 1.2.5.

## 1. Install or unpack

Choose one installation method. Use a regular Linux account. Never run the launcher with sudo.

Start with the [verification guide](https://astral-launcher-win.pages.dev/linux-verify.txt) to check the signed checksum list against the pinned public key. Get the installer or portable archive and SHA256SUMS from the [Linux release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.5). In a new folder containing only the chosen download and its checksum list, run the following command. Confirm that the exact file you intend to use is listed as OK before continuing. The packages are unsigned.

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

For the Ubuntu installer, open a terminal in your download folder and install the local package.

```sh
sudo apt install ./astral-launcher-linux_1.2.5-1_amd64.deb
```

Open ASTRAL from the application menu. To use a terminal, run /opt/astral-linux/ASTRAL.sh.

For a portable copy, install the required desktop packages once. Extract the archive into a new folder on a Linux filesystem that allows programs to run.

```sh
sudo apt install python3 python3-gi python3-gi-cairo python3-cairo gir1.2-gtk-3.0 librsvg2-common libfontconfig1 libvulkan1 vulkan-tools openssl ca-certificates util-linux curl cabextract adwaita-icon-theme fonts-dejavu-core libelf1t64 libxcb-dri3-0 libwayland-client0 zlib1g libzstd1 libxcb1 libx11-xcb1 libxcb-present0 libxcb-xfixes0 libxcb-sync1 libxcb-randr0 libxcb-shm0 libxshmfence1 libexpat1
mkdir -p "$HOME/Applications/ASTRAL-1.2.5"
tar -xzf ASTRAL-Linux-1.2.5-x86_64.tar.gz -C "$HOME/Applications/ASTRAL-1.2.5"
cd "$HOME/Applications/ASTRAL-1.2.5/ASTRAL"
./ASTRAL.sh --self-test
./ASTRAL.sh
```

Use Settings → System → Add shortcut to make a portable copy appear in your app menu. Keep the original folder in place. Its shortcut follows the selected version, including after a rollback. Create shortcuts only from the original copy. You can move the game itself to any mounted drive.

## 2. Link your game folder

Choose Set up → Game folder → Browse. Select the folder with game_scarlett_master.exe beside the RPF archives. You can also select its parent if they are inside game/. Linux paths are case-sensitive. Keep the original folder structure and support libraries together. Use your own unmodified files. ASTRAL does not download the game.

A read-only or noexec game drive can still pass file checks. If you encounter a permissions or mapping error later, try a separate copy on a Linux drive that allows execution. Keep your original files and mount settings intact. Your ASTRAL data folder must be writable and allow programs to run.

Settings → System shows local detection. Install the current 64-bit Vulkan driver for your GPU. Use Refresh after changes. A software renderer cannot be used to play.

## 3. Choose one engine

### VODKA Experimental · AMD or NVIDIA

Select VODKA and choose **Set up VODKA** from Home or Settings → Setup with ASTRAL setup selected. Review the missing components and Microsoft SDK terms, then choose **Download & test** if you agree.

- ASTRAL downloads GE-Proton 11-17 and umu 1.4.4 from GitHub when needed (571 MiB). The compiler setup fetches the Windows SDK cabinet from Microsoft and installs only the verified shader compiler locally.
- Leave at least 5 GiB free. The runtime test may also download Steam Runtime and create a private prefix. It starts VODKA in configuration mode with mods disabled and checks the save and cache folders. The test does not load the game.
- Verified components are reused. Cancel before approving to skip the downloads. You can also install only Proton, set up the compiler separately or choose Test runtime once both are ready.

If you already have umu-launcher and GE-Proton or Proton Experimental, select Existing Proton. Select the Proton folder containing the executable named proton if detection fails. ASTRAL creates a dedicated prefix on first launch unless you select another one.

Alternatively, choose Wine 64-bit and a dedicated, initialized prefix with a Z drive mapped to the Linux root. Install matching x64 vkd3d-proton and DXVK in that prefix first. Choose the Wine binary if it is outside your PATH. Do not reuse a working prefix from a different game. All three routes require the Microsoft shader compiler. For external runners, choose Set up compiler if needed after reviewing the Microsoft terms. Optional upscaler libraries are separate.

### PengVIn · AMD RDNA 2, 3 or 4

Choose PengVIn. Confirm **Bundled RADV** under Settings → Setup, then choose **Check setup**. The private patched driver is included. You can skip the development packages below. The launcher checks the selected card with the bundled driver and leaves the system driver in place. An existing compatible local build stays selected until you choose Use bundled. On NVIDIA, choose VODKA.

Keep the original game libraries msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll, libHttpClient.GDK.dll and Bink2Scarlett.dll beside shaders.rpf. Use your own installation. The launcher does not provide these game files.

### Optional advanced setup · build a driver on this PC

Skip this section for normal use. If you deliberately want a CPU-specific build, open Advanced → Requirements. On Ubuntu 24.04 or Linux Mint 22, review the missing packages. The complete optional development list follows.

```sh
sudo apt install git python3-venv gcc g++ pkg-config ninja-build glslang-tools make flex bison libxcb1-dev libxcb-randr0-dev libx11-xcb-dev libxcb-dri3-dev libxcb-present-dev libxcb-shm0-dev libxcb-sync-dev libxshmfence-dev libxcb-xfixes0-dev libxrandr-dev libwayland-dev wayland-protocols libdrm-dev libexpat1-dev libzstd-dev libelf-dev zlib1g-dev libxkbcommon-dev libxcb-keysyms1-dev
```

Choose Advanced → Build locally to use PengVIn’s original build workflow. This needs internet access and several GiB. PengVIn builds its pinned Mesa revision and patch, with helper tools from Python’s package index and any required build dependencies. This driver resides in ASTRAL’s user folder. It leaves your system driver in place.

### Both engines

Choose Check setup after selecting your files. This is a preflight check. It cannot confirm gameplay. Under Picture, start with default scaling and a conservative frame cap. Settings → Shaders can prepare shaders before playing. The slider limits the logical CPUs available to this manual step. Shader work inside a game is controlled by the engine.

### Optional Discord activity

Choose the **Discord icon** beside the theme switch. Review the preview and turn on **Show gameplay on Discord** to share while running **Play** on either engine. The switch is off by default. You can change it during a game. It affects only activity shared by ASTRAL.

Launch Discord desktop under the same Linux account and check your Discord activity privacy settings. If the status stays on **Waiting for Discord desktop**, check whether your client allows local desktop integrations. You can keep playing without it. Avoid changing socket or system permissions. Some Discord views may use the original application name or show a different logo.

## 4. Share your saves

Close both games and keep an independent backup. Open **Saves → VODKA & LARP saves**. When your main library is empty, **Existing saves found** on Home opens the same list. Check the source path, slot count and newest date. Choose **Import saves** and confirm to copy one profile. Select **Latest** to play your imported progress.

The background search checks common home and XDG locations, the game folder, local game volumes and common Wine or Proton prefixes. It skips network mounts, linked directories and common backup locations. Nothing is uploaded or copied by the search. Use **Refresh** after connecting a drive.

For unusual layouts or backups, choose **Saves → Import folder** and select the data folder containing 7952987A, the 7952987A folder itself or its saves folder. This preview expects the local player’s versioned container layout. Raw story files or cloud archives need conversion by the originating engine before import.

Import replaces the full shared set and leaves the source untouched. ASTRAL keeps a verified recovery point of existing progress first. Backups retain the first recovery copy plus eight newer copies within 2 GiB. Identical backups are skipped. Damaged data preserved during a restore goes into a separate recovery folder for manual inspection.

### Choose what Play opens

**Latest** is the default on a fresh install or an upgrade from an earlier launcher. The game opens your usual main library. The choice follows you across both engines and restarts. You can change it when the game and other launcher tasks have stopped.

- **New Prologue** asks you to confirm **Create story**. This selects a new empty story. Later launches continue that story.
- Select a manual or automatic save in the main library or a separate story. Check the mission when shown, slot and local date, then confirm **Pin save**. Each Play creates a fresh story containing that slot and its player and profile records where available. The original stays untouched. A failed launch may still leave a copy. If the pinned slot changes or disappears, choose a save again.
- **Continue latest** uses the same story on future launches so you can keep making progress in it. Choose **Latest** to return to the main library.
- Cancel either confirmation to keep the previous selection. Import and the main recovery tools always affect the main library. You can use **Story recovery** on a separate story after it has a backup. Before continuing existing progress ASTRAL backs it up, keeping the first copy and up to two newer ones per story.
- Keep up to 32 separate stories. To free a space, select **Latest**, choose **Open folder** on a story, close the game and the launcher, then move that entire story folder outside the library. Keep a separate backup. Older launchers only see the main library.

The launcher prepares the files. The game decides which slot to load. Physical gameplay and cross-engine reloads still need testing. Check the mission and slot before playing. If they look wrong, exit without saving. Test on a copy, make a new manual save and wait for the save icon to disappear. Exit normally, then verify the exact slot in both engines. A zero exit code cannot confirm that a save finished. Avoid running a standalone engine against the same directory while ASTRAL is open.

## 5. Try the trainer and mods

Mods → ASTRAL Trainer → Enable applies to both engines on the next launch. It is off initially and requires the verified story game build 1.0.2.1. F4 or RB / R1 plus D-pad Down opens the menu. The default is the left side. Your choice of side, theme, shortcuts and favourites follows the trainer across both engines. Disable it before launching without the trainer. Use a separate save slot. Some changes persist.

The native PengVIn trainer is experimental. Windows-only inventory transactions, vehicle spawning, paint and equipment actions are unavailable. Controls and other effects need real hardware validation. The full VODKA menu also needs a Linux gameplay check. Read the trainer guide for limitations.

### Download a story mod

1. Back up the entire save folder. Select an engine below the trainer in **Mods**. Click **Project** to review the author’s instructions and terms.
2. Choose **Download**. The card shows the percentage and data transferred, then **Verifying**. The publisher supplies the files directly. ASTRAL checks the pinned size and SHA-256 before saving the archive and rechecks it before use. Downloading does not enable a mod.
3. Click **Enable**, confirm and start story build 1.0.2.1. Native mods run with your account’s permissions. Use only mods you trust. Select **Disable** before your next launch to stop loading one. Records and settings remain on disk.

[Homestead 0.3.0](https://git.gtahub.st/seven/homestead) adds homes, garages and pets. Press **H** on foot in free roam. Use the native version with PengVIn, or the experimental Windows version with VODKA through Proton. You choose separately for each engine. Purchases and edits may affect other slots.

[Random Weather 1.4.1](https://github.com/mirrox1337/random-weather) is available only with PengVIn. It chooses new weather every few in-game hours. Selecting VODKA leaves it out of the session. Switching back restores your PengVIn choice.

Avoid importing a second copy of these mods. To troubleshoot, try one at a time. Keep the private mod-records folder in your ASTRAL data directory when moving profiles. It can contain data outside your game saves.

### Import a local mod

Drop a trusted .asi or .dll into the VODKA library, or a native .so or mod.toml package folder into PengVIn. Enable imports individually. Turn manually imported mods off before using the trainer. Disabling a mod leaves the original file untouched.

### Updating installed mods

Open **Updates → Mods**. Auto updates only appear for ASTRAL supported mods. Select **Check now** for a manual check. With **Check when ASTRAL opens** enabled, a startup check runs at most once every 12 hours. Files added manually remain yours to maintain.

Each engine has its own Homestead package. Random Weather only has a PengVIn package. Review the version, engine, download size and digest. Choose **Download** to approve that package. ASTRAL checks the publisher again, verifies the archive and keeps your previous files. Use **Enable** in **Mods** to try the new version. If a check fails, use **Check now** later.

## 6. Updates and recovery

Enable automatic checks in Updates, or use Check now. No GitHub account is needed. You approve the download. Reopen the original shortcut to use the new release. The Linux feed is separate from Windows. A new upstream engine version is informational until a verified Linux bundle is available. From a terminal, use ./ASTRAL.sh --check-updates for a read-only check.

Settings → Local log shows recent results. Logs may contain file paths. Keep them private. For a recovery launch, open a terminal in the original folder.

```sh
./ASTRAL.sh --diagnose
./ASTRAL.sh --check-setup
./ASTRAL.sh --original
```

Use Updates → Previous version or run ./ASTRAL.sh --rollback with the launcher closed to return to the previous selection. Verify saves separately.

Default folders follow XDG. Progress and settings stay separate from program files.

- Shared saves live in ~/.local/share/astral-linux/shared/7952987A/saves
- Separate stories and their backups live in ~/.local/share/astral-linux/stories
- Your startup selection lives in ~/.config/astral-linux/startup-save.json
- Main recovery points live in ~/.local/share/astral-linux/recovery
- Settings live in ~/.config/astral-linux/settings.json
- Logs live in ~/.local/state/astral-linux
- Engine caches live in ~/.cache/astral-linux
