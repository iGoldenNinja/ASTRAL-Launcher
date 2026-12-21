# Publishing a stable ASTRAL update

The default command only builds a local preview. The maintainer runs the live command once per approved release. It targets `iGoldenNinja/ASTRAL-Launcher` and the `astral-launcher-win` Cloudflare Pages project. A Git push alone cannot issue an app notification.

## Clean installation required from 1.1.2

The 1.1.2 updater recognizes `astral-win64.zip` and can carry old libraries into the newly staged runtime. Retire that name permanently for **all future releases**. Publish only `astral-portable-v2-win64.zip`, the versioned source ZIP and `SHA256SUMS.txt`. Never add a compatibility alias, even temporarily. The historical 1.1.2 release stays untouched. An older launcher can report a missing asset when checking GitHub. Users need a one-time manual download of an approved kit.

The website and the start of each GitHub release note must carry the following warning.

> **Clean install required**
>
> Upgrading from 1.1.2 or an unapproved build? Skip the old updater. Back up your saves separately. Extract the ZIP into a new, empty NTFS folder. Select Install essentials for fresh runtimes, then import only your saves. Never copy old DLLs.

Keep the original installation and backup separate until you have confirmed progress loads in the new installation. Future updates initiated from the approved new launcher can use the verified channel. A release script cannot control an unrelated repository or prevent a later manual upload. Restrict GitHub release edits and recheck the published asset list after any change.

## Preview without credentials or a network

Use Python 3.11+ and Git in the exact checkout corresponding to the kit. Put the two ZIPs, offline Git bundle and `SHA256SUMS.txt` in the kit directory. Choose a new output path outside the repository. Run from its root.

~~~powershell
python -B tools/test_release.py -v
python -B tools/release.py ..\private ..\preview
~~~

Inspect `preview/site/index.html` and `preview/site/updates/stable.json` locally. Preview builds carry a private label. Do not upload that directory. The launcher metadata has only four fields.

| Field | Meaning |
| --- | --- |
| `schema` | Integer 1 |
| `version` | Stable major.minor.patch without a prefix |
| `size` | Windows ZIP length in bytes |
| `sha256` | Lowercase SHA-256 of those exact Windows ZIP bytes |

The feed contains no executable URL. The launcher compares the website offer with GitHub. A checksum cannot establish publisher identity. A user must approve each download. A release on both hosts can still be compromised if both accounts are controlled by a third party.

The site uses the reviewed HTML template and a fixed list of static assets from the historic site. Pages serves smaller ZIPs directly. For a ZIP above 24 MiB, a versioned root link redirects to that tag’s matching GitHub release asset. These redirects work only on the deployed site. The offline files are under `preview/github`. The website uses `ASTRAL-<version>-Windows.zip` and GitHub uses `astral-portable-v2-win64.zip`. The two checksum lists follow their respective names. Neither upload includes the offline bundle, symbol files or external review records.

## Prepare a final release

1. Start from the public `main` tip and prepare **one** reviewed release commit on top of it. Do not push a branch containing internal candidate commits. Inspect the commit message, source, site, licenses and complete ZIP contents for private data. Update the version and build checks consistently. Keep the local `security/<version>-rc` ref used by the kit verifier on this final commit.
2. Prepare final public documentation and packaging **before** review. Remove private review language from the public README, BUILD, SETUP and VERIFICATION files. Run `tools/package_candidate.py` as described in BUILD.md with `--public-ready` to stage the final unsigned bytes locally. This flag alone cannot publish anything. The workflow accepts only `public release, unsigned` for publication. It rejects metadata claiming a signed build until executable signature verification is implemented. Private kits cannot be published. Regenerate the complete kit and preview after all changes. Start your Markdown release notes with the exact contents of `preview/MIGRATION-NOTICE.md` and append the changes beneath the warning before obtaining review. This starter file stays outside both upload directories. Keep all private reviewer correspondence outside the source, kit and staging paths.
3. For an external review, obtain independent clearance covering this exact revision, Windows ZIP, source ZIP, release notes and update method. The maintainer must authenticate the reviewer and evidence through a trusted channel. An operator-supplied JSON record tracks that decision and protects against an accidental change of bytes. The tool cannot authenticate the reviewer. No endorsement or branding rights follow from a technical review.
4. Record the decision outside the repository. Replace the placeholders with the authenticated results only. Use full lowercase SHA-256 digests, including the exact bytes and line endings of the public release notes. Any changed artifact requires a new review.

~~~json
{
  "decision": "<release decision>",
  "daybreak_updater_review": "<update method decision>",
  "review_reference": "<private review identifier>",
  "version": "<version>",
  "source_commit": "<40 lowercase hex characters>",
  "windows_sha256": "<64 lowercase hex characters>",
  "source_sha256": "<64 lowercase hex characters>",
  "notes_sha256": "<64 lowercase hex characters>"
}
~~~

Both decision fields must read PASS for the external review path. Never supply an external decision on behalf of a reviewer.

## Manual project owner decision for 1.2.0

When an external assessment is unavailable, the project owner may explicitly approve the exact unsigned 1.2.0 release. This decision is distinct from any third-party assessment or endorsement. Keep the decision and reference outside the repository. Provide the package hashes, candidate commit, test results, release notes, known limitations and site manifest digest. Record the scope and wording of the owner’s explicit distribution decision. If that decision is conditional on specific final changes, verify those exact changes first and bind the resulting artifacts once. Distinguish an operator-recorded digest from an owner signature.

Use the six fields from release.owner_binding(info, assets, site, notes), including site_manifest_sha256. Add only owner_decision set to APPROVE_PUBLIC_RELEASE, scope set to github-website-stable and approval_reference identifying the owner's decision. The digest covers the sorted website SHA-256 manifest including the feed and all staged content. Any byte change requires a new decision. The JSON records a decision and is unsigned. Check the original communication before use.

For this route replace the --review option below with --owner-approval and the path to the owner decision JSON. The CLI rejects combined records. The exact-file, public status, forward-only, migration and staged rollout checks still apply.

## Publish only after explicit authorization

Use a clean reviewed checkout and a staging path that does not exist. Verify the GitHub CLI, HTTPS Git push, Wrangler and curl installations. Authenticate to the correct accounts independently. Confirm the Pages production branch is `main`. Keep secrets out of the repository, site and command arguments.

~~~powershell
python -B tools/release.py ..\final-kit ..\publish-stage --publish --review ..\review-record.json --notes ..\release-notes.md
~~~

1. The script verifies the kit, review binding and release status. It advances GitHub `main` without a force push and creates a stable `v<version>` release. It checks GitHub’s latest tag, exact commit and asset metadata. Existing matching releases can resume without replacing an asset. The tool rejects extra assets, any spelling or case variant of the legacy ZIP, and changes to reviewed release notes on GitHub.
2. It deploys the website first with the feed withheld, then compares the served page, setup guide, checksums and downloads with local bytes. App checks during this brief interval can be unavailable. The legacy updater cannot select the new asset name.
3. It rechecks GitHub before deploying the same site with `/updates/stable.json` enabled. It then verifies the deployed feed and Windows ZIP and checks the GitHub release again. Retain both Wrangler deployment IDs, the Git commit and final checksums with the release evidence.

If a verification fails, stop and inspect both hosts. The command has no automatic rollback. Do not edit an already published ZIP or reassign an existing tag. For an incorrect release, withdraw the feed by restoring the previous known-good Pages deployment, investigate the GitHub release separately and prepare a reviewed higher version. For a transient failure with matching bytes, rerun from a fresh staging path.
