**Linux 1.2.5 · Experimental · x86-64**

[Download and set up ASTRAL for Linux](https://astral-launcher-win.pages.dev/linux) · [First steps](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.5/FIRST-STEPS.md) · [Browse the source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/linux-v1.2.5) · [Windows](https://astral-launcher-win.pages.dev/)

### What changed

- **Find existing saves.** Open Saves → VODKA & LARP saves to see detected profiles, slot counts and the newest date. An empty main library also shows a shortcut on Home when progress is found.
- **Look on other drives.** The local search checks common game folders, mounted volumes and Wine or Proton locations. Connect your drive and choose **Refresh**, or use **Import folder** for a custom path.
- **Choose what to import.** Close both games. Confirmation backs up your current main saves and replaces that library, including autosaves, with a copy of the selected profile. The source and separate stories stay intact. Choose **Latest** to play the imported progress.

The launcher is the only component updated. VODKA 0.8.1 Experimental, PengVIn 0.3.0, bundled RADV and the trainer are unchanged.

### Install or update

Already using Linux 1.2.1 through 1.2.4? Choose **Updates → Check now → Review update → Download & stage**, close ASTRAL and reopen your usual shortcut. Check the launcher reports **1.2.5**. Your system package can keep its old version. To roll back, choose **Updates → Previous version**. Earlier Linux releases remain on [GitHub](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases).

For a fresh install, use the Ubuntu 24.04 installer or extract the portable archive into an empty folder. You need a 64-bit Linux desktop, glibc 2.39+, an x86-64-v3 CPU with AVX2 and Vulkan hardware. VODKA supports AMD and NVIDIA. PengVIn requires AMD RDNA 2, 3 or 4. Keep your own game executable, original libraries and RPF archives together.

Save checks used disposable files and launcher paths. The game decides which slot to open. Verify the mission before saving and test a new slot on a copy before relying on cross-engine reloads.

We tested the Linux Discord integration using a local simulator and a disposable process. Visibility on a live Linux Discord account and physical Linux gameplay remain unverified. Some Discord views may use the original application name or artwork. The in-game ASTRAL overlays belong to the Windows fork and do not change either Linux engine.

### Downloads and verification

Choose one of the two application packages. The Ubuntu installer and portable archive are unsigned. Verify the [signed SHA-256 list](https://astral-launcher-win.pages.dev/linux-verify.txt) before extracting or installing. The Linux release public key is in [astral/release.pub](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.5/astral/release.pub).

| File | SHA-256 |
| --- | --- |
| `astral-launcher-linux_1.2.5-1_amd64.deb` | `48e49b37b82dd648008272ec0133744470e7d923477802c1f98ceb4d1325f666` |
| `ASTRAL-Linux-1.2.5-x86_64.tar.gz` | `92db9705b3e0a4242c7e4f327d87501db949dd777a99c896612fd35a296e3bf4` |
| `ASTRAL-Linux-1.2.5-source-kit.tar.gz` | `64f6a5d20b0b80678e2e05167c8e9d0b51115440cc17d7add7fe7f8bb7eb8ef0` |

Use the **source kit** to reproduce the packages. GitHub’s automatic source downloads omit large upstream inputs. See the [build guide](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.5/BUILD.md).
