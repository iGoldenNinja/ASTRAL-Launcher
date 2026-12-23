**Linux 1.2.3 · Experimental · x86-64**

[Download and set up ASTRAL for Linux](https://astral-launcher-win.pages.dev/linux) · [First steps](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.3/FIRST-STEPS.md) · [Browse the source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.3) · [Windows release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.2.1)

### Optional downloads in Mods

- **[Homestead 0.3.0](https://git.gtahub.st/seven/homestead)** adds homes, garages and pets. Choose the native PengVIn version or try the Windows version with VODKA through Proton. Press **H** on foot in free roam. Each engine remembers its own choice.
- **[Random Weather 1.4.1](https://github.com/mirrox1337/random-weather)** changes the weather every few in-game hours. Only PengVIn offers it. Switching to VODKA leaves it out of the session.
- VODKA release checks now use [GTA HUB](https://git.gtahub.st/github/skuza-oss--vodka). The bundled engines remain VODKA 0.8.1 Experimental for AMD and NVIDIA and PengVIn 0.3.0 for AMD RDNA 2, 3 and 4. The private RADV driver and guided Proton setup remain available.

**Back up the whole save folder first.** Third-party mods run native code with your account’s permissions. Homestead changes can affect multiple slots. Review the project, choose **Download** under the trainer, then **Enable** before playing. Both start off. ASTRAL checks the files against pinned SHA-256 values. **Disable** removes the mod from future launches and keeps your data.

### Install or update

Already using Linux 1.2.1 or 1.2.2? Choose **Updates → Check now → Review update → Download & stage**, close ASTRAL and reopen the same shortcut. Confirm the launcher shows **1.2.3**. Your system package version can stay unchanged. To roll back, choose **Updates → Previous version**. The [1.2.2](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.2) and [1.2.1](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.1) files remain available.

For a fresh install, use the Ubuntu 24.04 installer or extract the portable archive into an empty folder. Both require a 64-bit Linux desktop, glibc 2.39+, an x86-64-v3 CPU with AVX2 and Vulkan hardware. Use your own game files. Keep the executable, original libraries and RPF archives together.

We tested isolated upgrades and rollback from both previous releases, real mod downloads, Proton configuration, and loading the native mods together and separately in a PengVIn test harness. **Physical Linux gameplay is unverified.** We have not confirmed visible weather changes, in-world Homestead on Proton or cross-engine save reloads.

### Downloads and verification

Choose one of the two application packages. The Ubuntu installer and portable archive are unsigned. Verify the [signed SHA-256 list](https://astral-launcher-win.pages.dev/linux-verify.txt) before extracting or installing. The Linux release public key is in [astral/release.pub](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.3/astral/release.pub).

| File | SHA-256 |
| --- | --- |
| `astral-launcher-linux_1.2.3-1_amd64.deb` | `d5fe8a6b9e0244a27d905d33ac1e2ec4180c6b883d3c21e658255ed1dd2f326f` |
| `ASTRAL-Linux-1.2.3-x86_64.tar.gz` | `8664d32c918ed980ecd3b82de67bc4bf2d4ed8c461092a8b9d6d1b4a1b28d693` |
| `ASTRAL-Linux-1.2.3-source-kit.tar.gz` | `d97de74b7d4a8172e7af27e093a572b0c1bf8b841886ffceb5567a6dd1226fca` |

Use the **source kit** to reproduce the packages. GitHub’s automatic source downloads omit large upstream inputs. See the [build guide](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.3/BUILD.md).
