**Linux 1.2.2 · Experimental · x86-64**

[Download and set up ASTRAL for Linux](https://astral-launcher-win.pages.dev/linux) · [First steps](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.2/FIRST-STEPS.md) · [Browse the source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.2) · [Windows release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.2.1)

**Already using Linux 1.2.1?** Open **Updates → Check now → Review update**. Choose **Download & stage**, close the launcher and reopen the same shortcut from the same profile. The in-app update keeps the original installation. To roll back, choose **Updates → Previous version**. The [1.2.1 Linux files](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.1) remain available.

### Setup changes

- **PengVIn 0.3.0** includes a private, patched RADV driver for supported AMD RDNA 2, 3 and 4 graphics cards. Open **Settings → Setup**, select the bundled driver and choose **Check setup**. You can skip the development packages. A compatible local build stays selected until you choose **Use bundled**. The system driver stays in place.
- **VODKA 0.8.1 Experimental** on AMD or NVIDIA now has a **Set up VODKA** button. Review the missing components, free space and license terms. **Download & test** sets up missing managed components with your consent and runs a configuration test. Existing Proton and Wine setups remain available.
- **Check setup** flags read-only and noexec game volumes. For a local report, run `./ASTRAL.sh --check-setup` from the **1.2.2** program directory. The original 1.2.1 shortcut supports the updated graphical settings but cannot parse this new command-line option.

### Before you play

Use the Ubuntu 24.04 installer or extract the portable archive to a new folder. Both require a 64-bit Linux desktop, glibc 2.39+, an x86-64-v3 CPU with AVX2 and working Vulkan hardware. Use your own game files and keep the original libraries and RPF archives beside the game executable. This Linux update keeps both engines, the optional story trainer and the Windows release unchanged.

**Start with a copy of your saves.** We tested an upgrade and rollback from Linux 1.2.1, synthetic saves, VODKA configuration and PengVIn setup on simulated AMD devices under Ubuntu. Physical GPU gameplay, frame rates and reloading the same slot across engines still need field testing.

### Downloads and verification

Choose one of the two application packages. The Ubuntu installer and portable archive are unsigned. Verify the [signed SHA-256 list](https://astral-launcher-win.pages.dev/linux-verify.txt) before extracting or installing. The Linux release public key is in [astral/release.pub](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.2/astral/release.pub).

| File | SHA-256 |
| --- | --- |
| `astral-launcher-linux_1.2.2-1_amd64.deb` | `dceea4cd0371ff52c334a7ee3f41bc784ae14411781608c99e27ad21594b3bf6` |
| `ASTRAL-Linux-1.2.2-x86_64.tar.gz` | `4d738254fefd75de8cd852ff427ad29040f86810b3d587e31de4fb1273d5692e` |
| `ASTRAL-Linux-1.2.2-source-kit.tar.gz` | `75167159e39596d2a0042cb1a27e2ee1067a6b1574960f8a3842958bf9beee61` |

Use the **source kit** to reproduce the packages. GitHub’s automatic source downloads omit large upstream inputs. See the [build guide](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.2/BUILD.md).
