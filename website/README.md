# ASTRAL website for Linux 1.2.2 and Windows 1.2.1

The Linux download page and the platform links on the Windows pages use the existing Windows site’s typography, artwork, theme switch and security headers. The [Windows 1.2.1 source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/v1.2.1) contains its original website templates and packaging tools.

Rebuild the site with Python 3.11 or newer, an original Windows 1.2.1 site output directory, and a directory containing all six files from the [Linux release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.2). Run from the root of this Git tree. The complete engine source kit is for rebuilding the application. It predates the website.

```sh
python3 -B website/render.py windows-site linux-files web
```

The output path must be new. The script verifies its external inputs against [inputs.json](inputs.json), changes the navigation on two Windows pages and adds Linux resources. It preserves the original Windows update metadata and release history. The archives use redirects to GitHub. The output contains no server-side code.

During staging, use the optional `--previous-feed path/to/linux-x86_64.json` argument with the original [Linux 1.2.1 notice](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v1.2.1/linux-x86_64.json). Its digest is pinned. This keeps the previous signed feed live while the 1.2.2 downloads are verified. Both outputs preserve the older download URLs. The final output changes only the Linux feed.

Verify the public release assets and their SHA-256 values, both platform pages and installers, then the signed feed with a clean Linux client. Keep Windows as the stable GitHub release. Linux release tags use the form `linux-v1.2.2`.
