# ASTRAL downloads for Windows 1.2.3 and Linux 1.2.4

The [Windows release](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/v1.2.3) contains the Windows templates and their build tools. The [Linux release](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/linux-v1.2.4) contains the six Linux download files. The Linux source kit predates the website and can be used to rebuild the application independently.

## Build the two-platform site

Use Python 3.11 or newer. Start from the root of this Git tree with the original Windows site output in `windows-site` and the six Linux release files in `linux-files`. Choose a new directory for each build.

```sh
python3 -B website/render.py windows-site linux-files web
```

The Linux page describes starting-save choices only when the verified application includes them. The release tools generate the `linux_stories` value in [inputs.json](inputs.json) from the portable archive. Keep it paired with those pinned Linux files.

The renderer checks the pinned input digests in [inputs.json](inputs.json), adds platform navigation, includes both update notices and preserves download links for earlier releases. This first build points package links to the GitHub releases. The production site uses the [delivery overlay on the website branch](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/website/website/delivery) to serve the same application files through Cloudflare R2.

## Stage before offering updates

For the first deployment, keep the stable Windows 1.2.2 notice and the [signed Linux 1.2.3 notice](https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/download/linux-v1.2.3/linux-x86_64.json). Check the digests of both against the archived production deployment. Pass both files to the renderer.

```sh
python3 -B website/render.py windows-site linux-files web-stage \
  --previous-feed previous/updates/linux-x86_64.json \
  --previous-windows-feed previous/updates/stable.json
```

Use the same R2 package manifest on both builds. Confirm the public packages, hashes, signatures, source links, release history and download recovery before enabling either update. Only the two files under `updates/` should change between deployments. Windows remains the stable GitHub release. Linux updates use their own signed channel and the `linux-v1.2.4` prerelease tag.
