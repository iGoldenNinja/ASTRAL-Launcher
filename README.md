# ASTRAL 1.2.3 for Linux

A launcher for VODKA Experimental and PengVIn with shared saves, display settings, local mods and an optional story trainer.

**Experimental Linux release.** Linux gameplay has not been verified on physical AMD or NVIDIA hardware. Keep an independent copy of your saves and test with a separate profile first.

[Download Linux 1.2.3](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.3) · [Windows](https://astral-launcher-win.pages.dev/) · [View the Linux source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.3)

**Updating from Linux 1.2.1 or 1.2.2** · Choose Updates → Check now → Review update. Approve the download, close ASTRAL and reopen your original shortcut. Use the same Linux account and XDG profile. The Linux update includes both pinned engines and the trainer. Existing saves, settings and installed runtimes stay separate.

**New in 1.2.3**

- In **Mods**, choose your engine beneath ASTRAL Trainer. [Homestead 0.3.0](https://git.gtahub.st/seven/homestead) has separate downloads for PengVIn and VODKA under Proton. Press **H** on foot in free roam. Proton support is experimental.
- [Random Weather 1.4.1](https://github.com/mirrox1337/random-weather) appears only with **PengVIn**. Download it and choose **Enable** to change the weather automatically every few in-game hours.
- Both native mods start off. ASTRAL downloads from the publisher and verifies the expected SHA-256. **Disable** stops loading the mod at the next launch and retains your records. Back up all save slots before trying either mod.
- [VODKA release notices](https://git.gtahub.st/github/skuza-oss--vodka) now use GTA HUB. The bundled runtime versions stay the same until a separate Linux update.

**Also included**

- PengVIn includes a private Mesa 26.3.1 build. Skip the compiler and development packages on the normal setup path. ASTRAL preserves a matching local driver and lets you choose the bundled one. It checks that the private driver can see your selected AMD device.
- Choose **Set up VODKA** to review only the missing managed components. The launcher verifies the downloads and tests the runtime in configuration mode without opening your game. Existing Proton and Wine setups are still available.
- Check setup explains the next action for a missing runtime and flags read-only or noexec game volumes. Run `./ASTRAL.sh --check-setup` for local diagnostics without downloads or gameplay.

Start with [First steps](FIRST-STEPS.md). Use your own installed game files. There are no game files, personal saves or Microsoft runtime DLLs in the Linux installer.

| Engine | Platform | Runtime | Trainer |
| --- | --- | --- | --- |
| VODKA 0.8.1 Experimental | AMD or NVIDIA with working Vulkan | Windows x64 core via Proton and umu, or a configured Wine prefix | ASTRAL ASI and ViceHook 0.28.1 |
| PengVIn 0.3.0 | Linux on recognized AMD RDNA 2, 3 or 4 | Native Linux x86-64-v3 and bundled patched RADV | Native ASTRAL preview for host ABI 1.4 |

The launcher keeps PengVIn visible and disabled on unsupported hardware. On a mixed system it passes the matching AMD adapter ID to PengVIn. The upstream project primarily optimizes for RDNA 4. Hardware detection establishes eligibility only. Rendering, performance and save behavior depend on your computer, drivers and game build.

The two engine choices use the same local save folder and separate shader caches. The game can change your progress while playing. Use **Saves → Back up now** before experimenting. Restoring a recovery point replaces the current shared set. Turning off a mod cannot reverse changes already saved.

## Updates and privacy

Automatic checks are optional. Enable them in Updates or Settings. Checks run when you open the launcher, at most once every 12 hours. **Check now** runs a manual check. The Linux channel is separate from Windows. If a check fails, keep your working installation and try again later.

The launcher requests public version metadata over HTTPS from the ASTRAL site, GitHub, GTA HUB and two Radicle nodes. The checks do not require an account. They send no game path, hardware report, log or save file. These services receive normal network connection details. Upstream changes appear as notices until a matching Linux package is available. No Radicle identity, node or background update service is created.

ASTRAL verifies an Ed25519 release notice and compares the archive digest with GitHub before offering an update. Review the notes, then choose whether to download. A verified package is extracted into its own directory and must pass a self-test before the next launch. The previous installation and data stay in place. The same package updates the launcher, both pinned engines and the trainer. Additional setup downloads happen separately. A changed engine may require new dependencies or shader preparation.

A native plugin and the game run with your account’s permissions. Only use trusted game files and plugins. The launcher does not enforce an operating system sandbox or block all network activity.

## Components

This Linux edition has its own GTK launcher. It uses the unmodified VODKA Linux runtime or PengVIn. The earlier Windows ASTRAL credits in notices/astral describe the origin of the visual assets and trainer. The Windows ASTRAL engine, its F9 implementation and its GPU changes are outside this edition.

- [VODKA v0.8.1 Linux setup](https://git.gtahub.st/github/skuza-oss--vodka/src/tag/v0.8.1/linux/README.md) is provided in its original archive. The launcher uses its engine and Linux scripts. The upstream launcher inside the archive is excluded from the extracted runtime.
- Optional [GE-Proton 11-17](https://github.com/GloriousEggroll/proton-ge-custom/releases/tag/GE-Proton11-17) and [umu 1.4.4](https://github.com/Open-Wine-Components/umu-launcher/releases/tag/1.4.4) are retrieved from upstream when you approve setup. umu provisions Steam Runtime as needed.
- [PengVIn](https://radicle.network/nodes/oak.radicle.garden/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b) is built from main revision `bd66bedcb0c35edd55cee7e90a3a0a9e207dce47` without the upstream GUI. See [component notes](notices/pengvin/THIRD-PARTY.md).
- [The private RADV build](notices/radv/README.md) uses the same upstream Mesa revision and PengVIn patch as the optional local build. The companion source kit contains the two engine source snapshots, the launcher and trainer sources, the recorded Git bundles for PengVIn and an offline verifier. The maintainer’s signed main reference covers PengVIn source only. The installation archives are unsigned. ASTRAL signs Linux update notices separately.
- The [trainer credits](payload/trainer/notices/CREDITS.md) and [controller guide](payload/trainer/Trainer.md) accompany the story trainer. Linux uses the original ASTRAL artwork, menu logic and selection controls with a native PengVIn adapter.
- Inter uses the [SIL Open Font License](assets/Inter-OFL.txt). See the [project license](LICENSE), [ASTRAL notices](notices/astral/THIRD-PARTY-NOTICES.txt) and notices alongside each component.

This is an independent launcher. This experimental release has no third-party security endorsement.
