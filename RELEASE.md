**Linux 1.2.4 · Experimental · x86-64**

[Download and set up ASTRAL for Linux](https://astral-launcher-win.pages.dev/linux) · [First steps](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.4/FIRST-STEPS.md) · [Browse the source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.4) · [Windows](https://astral-launcher-win.pages.dev/)

### What changed

- **Saves** opens your main library by default. Confirm **New Prologue** to start fresh or **Pin save** to replay a chosen slot from a new copy on every Play. Use **Continue latest** to keep making progress in a separate story. **Latest** returns to your main library. Both engines use the same choice.
- **Discord activity** is off by default. Choose the Discord icon beside the theme switch to preview **ASTRAL · Grand Theft Auto VI**. If you opt in, ASTRAL shares only while running a Play session. You can turn it off while the game is open. Discord desktop and your activity privacy settings still apply.
- **Updates → Mods** now checks installed, supported mods. Homestead uses separate packages for VODKA and PengVIn. Random Weather is available for PengVIn only. Review the engine and version, approve the download and follow its progress through verification. Choose **Enable** in Mods to use it. Back up your saves first.
- **Future launcher updates** download through the ASTRAL website with GitHub as a fallback. ASTRAL still checks the signed release notice and GitHub digest. The bundled VODKA 0.8.1 Experimental, PengVIn 0.3.0, private RADV and trainer are unchanged.

### Install or update

Already using Linux 1.2.1, 1.2.2 or 1.2.3? Choose **Updates → Check now → Review update → Download & stage**, close ASTRAL and reopen your usual shortcut. Check the launcher reports **1.2.4**. Your system package can keep its old version. To roll back, choose **Updates → Previous version**. Earlier Linux releases remain on [GitHub](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases).

For a fresh install, use the Ubuntu 24.04 installer or extract the portable archive into an empty folder. You need a 64-bit Linux desktop, glibc 2.39+, an x86-64-v3 CPU with AVX2 and Vulkan hardware. VODKA supports AMD and NVIDIA. PengVIn requires AMD RDNA 2, 3 or 4. Keep your own game executable, original libraries and RPF archives together.

Save checks used disposable files and launcher paths. The game decides which slot to open. Verify the mission before saving and test a new slot on a copy before relying on cross-engine reloads.

We tested the Linux Discord integration using a local simulator and a disposable process. Visibility on a live Linux Discord account and physical Linux gameplay remain unverified. Some Discord views may use the original application name or artwork. The in-game ASTRAL overlays belong to the Windows fork and do not change either Linux engine.

### Downloads and verification

Choose one of the two application packages. The Ubuntu installer and portable archive are unsigned. Verify the [signed SHA-256 list](https://astral-launcher-win.pages.dev/linux-verify.txt) before extracting or installing. The Linux release public key is in [astral/release.pub](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.4/astral/release.pub).

| File | SHA-256 |
| --- | --- |
| `astral-launcher-linux_1.2.4-1_amd64.deb` | `c08d42f1f45ebb8166801c25c0616649e49a6c22e5823e1343b7d50da0e9548b` |
| `ASTRAL-Linux-1.2.4-x86_64.tar.gz` | `86873fc552cf6551bc8218c24cdedf0a9a45d1c0c7a5f25b793f228c248b59ad` |
| `ASTRAL-Linux-1.2.4-source-kit.tar.gz` | `07f9b0b21abb893d5fc1842a1f9469228f2601f1d7187b3ece0b656de5e52b53` |

Use the **source kit** to reproduce the packages. GitHub’s automatic source downloads omit large upstream inputs. See the [build guide](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.4/BUILD.md).
