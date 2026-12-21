**Experimental · Linux x86-64**

[Download and set up ASTRAL for Linux](https://astral-launcher-win.pages.dev/linux) · [First steps](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.1/FIRST-STEPS.md) · [Browse the source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.1) · [Windows release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.2.1)

Use the Ubuntu 24.04 installer or extract the portable archive to a new folder. Both require a 64-bit Linux desktop, glibc 2.39+, an x86-64-v3 CPU with AVX2 and a working hardware Vulkan driver. Use your own game files. Keep the game executable beside its RPF archives and original support libraries.

### What’s included

- **VODKA 0.8.1 Experimental** for AMD or NVIDIA through Proton with umu or a configured Wine prefix.
- **PengVIn 0.3.0** for recognized AMD RDNA 2, 3 and 4 hardware. Build the local patched RADV driver in Settings. The upstream project focuses on RDNA 4.
- Shared saves with recovery copies, display settings, individual mod controls and a CPU limit for manual shader preparation.
- Optional story trainer for game build 1.0.2.1, off by default. Enable it in Mods before starting. Use F4 or RB/R1 + D-pad Down. The native preview omits inventory transactions, vehicle spawning, paint and equipment actions.
- A separate Linux update channel with optional checks, signed release notices, user-confirmed installation and rollback. Setup may download additional dependencies. No GitHub account is needed.

### Before you play

**Start with a copy of your saves.** Physical GPU gameplay, performance and exact-slot sharing between engines still need field testing. Verify the slot after a normal exit. Keep your original backup. This preview has been checked on Ubuntu with desktop tests, a VODKA configuration launch, synthetic saves and a simulated older client for update recovery.

### Downloads and verification

Choose one of the two application packages. The Ubuntu installer and portable archive are unsigned. Verify the [signed SHA-256 list](https://astral-launcher-win.pages.dev/linux-verify.txt) before extracting or installing. The Linux release public key is in [astral/release.pub](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.1/astral/release.pub).

| File | SHA-256 |
| --- | --- |
| `astral-launcher-linux_1.2.1-1_amd64.deb` | `69dddd40234abbb4f8d496f99e9cedf21f2a9a3124e3fe79896901282637fce4` |
| `ASTRAL-Linux-1.2.1-x86_64.tar.gz` | `2736a8559207049665ad24e99fd92c8064b24fb50dc762d2d08e014d8d8b7c2e` |
| `ASTRAL-Linux-1.2.1-source-kit.tar.gz` | `a9790ea0d3fc58d3a74eadeea299b777fe9c50ef6ba7a935a32d5e1d38bff7c3` |

Use the **source kit** to reproduce the packages. GitHub’s automatic source downloads omit large upstream inputs. See the [build guide](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.1/BUILD.md).
