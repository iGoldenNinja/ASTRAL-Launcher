# Archived site for the public 1.1.2 release

The files in `public/` are the static HTML, assets, guides, checksums and Cloudflare Pages headers for the existing 1.1.2 site. No bundler is required. They are historical records. Do not deploy this directory as a 1.1.3 site.

- [Production](https://astral-launcher-win.pages.dev/) and [pinned Pages deployment](https://fea5d3b9.astral-launcher-win.pages.dev/) both served the same 13 response bodies on December 13, 2026. The comparison covered `/`, the CSS and JS, five assets, three text files and two ZIPs. The Pages configuration file `_headers` is an input and was excluded from response hashes.
- The [original source](https://github.com/iGoldenNinja/ASTRAL-Launcher/tree/c89af4a5c30030294c2886107168cb9bf589dc81) and both historical per-file manifests here refer to 1.1.2. The site snapshot was recorded later. No signed linkage between that deployment and Git was available.
- To reconstruct the directory in a disposable location, copy `public/` and add the two ZIPs named in [its checksum list](public/SHA256SUMS.txt) from the pinned site. Check their hashes and those of the two text files. Do not run the old executables. The original ZIPs are excluded from the repository.
- A future public version will need a new site revision, public source commit, exact ZIP hashes and verification against both download locations after deployment. This private candidate has no public download.
