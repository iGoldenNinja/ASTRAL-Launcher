"""Offline checks for the release command. No credentials, network or live uploads."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import release as r


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.info = {"version": "1.1.4", "source_commit": "a" * 40, "status": "public release, unsigned"}
        self.docs = {"SETUP.txt": b"Setup", "VERIFICATION.txt": b"Checks", "WINDOWS-CONTENTS.sha256": b"Manifest"}
        self.assets, self.site = r.build_site("1.1.4", self.info, b"Windows", b"Source", self.docs)
        self.notes = r.NOTICE + b"\nRelease notes"
        self.review = {"decision": "PASS", "daybreak_updater_review": "PASS", "review_reference": "synthetic",
                       "version": "1.1.4", "source_commit": "a" * 40, "windows_sha256": r.digest(b"Windows"),
                       "source_sha256": r.digest(b"Source"), "notes_sha256": r.digest(self.notes)}
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        for name in ("SETUP.txt", "README.md", "BUILD.md", "VERIFICATION.txt"):
            (self.out / name).write_bytes(b"Test text")

    def test_site_and_feed(self):
        self.assertEqual(json.loads(self.site[r.FEED]), {
            "schema": 1, "version": "1.1.4", "size": 7, "sha256": r.digest(b"Windows")})
        self.assertEqual(self.site["ASTRAL-1.1.4-Windows.zip"], self.assets[r.WIN])
        self.assertEqual(r.parse(self.site["SHA256SUMS.txt"])["ASTRAL-1.1.4-Windows.zip"],
                         r.parse(self.assets["SHA256SUMS.txt"])[r.WIN])
        page = self.site["index.html"]
        self.assertIn(b"Clean install required", page)
        self.assertLess(page.index(r.MIGRATION.encode()), page.index(b'class="download"'))
        for word in [b"1.1.2", b"empty NTFS folder", b"Back up", b"Install essentials", b"Never copy old DLLs"]:
            self.assertIn(word, page)
        self.assertIn(b"game_scarlett_master.exe", self.site["index.html"])
        self.assertIn(b"appdata0.rpf", self.site["index.html"])
        self.assertIn(b"no-store", self.site["_headers"])
        self.assertNotIn(b"Save source", self.site["index.html"])
        for bad in ("v1.1.4", "1.01.4", "1.1.4-rc", "1.1", "1.1.4/other"):
            with self.assertRaises(ValueError):
                r.version_tuple(bad)

    def test_legacy_filename_is_permanently_absent(self):
        self.assertEqual(r.WIN, "astral-portable-v2-win64.zip")
        for v in ("1.1.4", "1.2.0", "1.2.2", "1.2.3", "1.2.4", "2.0.0"):
            assets, site = r.build_site(v, self.info, b"Windows", b"Source", self.docs)
            self.assertEqual(set(assets), {r.WIN, f"ASTRAL-{v}-source.zip", "SHA256SUMS.txt"})
            self.assertNotIn(b"astral-win64.zip", assets["SHA256SUMS.txt"].lower())
            self.assertNotIn(b"astral-win64.zip", site["index.html"].lower())
            self.assertNotIn(b"astral-win64.zip", site["SHA256SUMS.txt"].lower())

    def test_no_legacy_or_unreviewed_extra_asset_even_with_valid_review(self):
        with patch.object(r, "ROOT", self.out), patch.object(r, "api") as api, patch.object(r.subprocess, "run") as run:
            for name in ("astral-win64.zip", "Astral-Win64.ZIP", "extra.zip"):
                changed = {**self.assets, name: b"Windows"}
                with self.assertRaises(ValueError):
                    r.authorize(self.info, changed, self.notes, self.review)
                with self.assertRaises(ValueError):
                    r.publish_github("1.1.4", "a" * 40, changed, self.out, self.notes)
            legacy = {**self.assets, "SHA256SUMS.txt": self.assets["SHA256SUMS.txt"] + b"abc  astral-win64.zip\n"}
            with self.assertRaises(ValueError):
                r.authorize(self.info, legacy, self.notes, self.review)
            api.assert_not_called()
            run.assert_not_called()

    def test_signed_metadata_cannot_claim_signature_verification(self):
        signed = dict(self.info, status="public release, signed")
        with self.assertRaises(ValueError):
            r.build_site("1.1.4", signed, b"Windows", b"Source", self.docs)
        with patch.object(r, "ROOT", self.out), self.assertRaises(ValueError):
            r.authorize(signed, self.assets, self.notes, self.review)

    def test_reviewed_notes_must_start_with_clean_install_notice(self):
        with patch.object(r, "ROOT", self.out):
            for note in (b"Release notes", b"Release notes\n" + r.NOTICE, r.NOTICE,
                         self.notes.replace(b"1.1.2", b"1.1.3")):
                with self.assertRaises(ValueError):
                    r.authorize(self.info, self.assets, note, dict(self.review, notes_sha256=r.digest(note)))
            crlf = self.notes.replace(b"\n", b"\r\n")
            r.authorize(self.info, self.assets, crlf, dict(self.review, notes_sha256=r.digest(crlf)))

    def test_resuming_existing_release_rejects_extra_or_legacy_uploads(self):
        directory = self.out / "github"
        r.materialize(directory, self.assets)
        for name in ("astral-win64.zip", "ASTRAL-win64.zip", "extra.zip"):
            release = {"tag_name": "v1.1.4", "draft": False, "prerelease": False,
                       "body": self.notes.decode(), "assets": [{"name": n} for n in [*self.assets, name]]}
            with patch.object(r, "api", side_effect=[release, release, {"sha": "a" * 40}]), \
                 patch.object(r.subprocess, "run") as run:
                with self.assertRaises(ValueError):
                    r.publish_github("1.1.4", "a" * 40, self.assets, directory, self.notes)
                run.assert_not_called()

    def test_large_assets_redirect_to_fixed_release(self):
        data = b"x" * (24 * 1024**2 + 1)
        _, site = r.build_site("1.1.4", self.info, data, data, self.docs)
        self.assertNotIn("ASTRAL-1.1.4-source.zip", site)
        self.assertNotIn("ASTRAL-1.1.4-Windows.zip", site)
        base = f"https://github.com/{r.REPO}/releases/download/v1.1.4/"
        self.assertEqual(site["_redirects"].decode().splitlines(),
                         [f"/ASTRAL-1.1.4-Windows.zip {base}{r.WIN} 302",
                          f"/ASTRAL-1.1.4-source.zip {base}ASTRAL-1.1.4-source.zip 302"])
        self.assertEqual(json.loads(site[r.FEED])["size"], len(data))

    def test_private_or_changed_kit_is_rejected(self):
        with patch.object(r, "ROOT", self.out):
            r.authorize(self.info, self.assets, self.notes, self.review)
            private = dict(self.info, status="private review candidate, unsigned")
            with self.assertRaises(ValueError):
                r.authorize(private, self.assets, self.notes, self.review)
            for key in self.review:
                with self.assertRaises(ValueError, msg=key):
                    r.authorize(self.info, self.assets, self.notes, dict(self.review, **{key: ""}))
            with self.assertRaises(ValueError):
                r.authorize(self.info, self.assets, b"Different notes", self.review)
            with self.assertRaises(ValueError):
                r.authorize(self.info, dict(self.assets, **{r.WIN: b"Changed"}), self.notes, self.review)
            (self.out / "SETUP.txt").write_bytes(b"PRIVATE REVIEW ONLY")
            with self.assertRaises(ValueError):
                r.authorize(self.info, self.assets, self.notes, self.review)

    def test_manual_approval_covers_only_the_exact_release_and_site(self):
        info = dict(self.info, version="1.2.5")
        assets, site = r.build_site("1.2.5", info, b"Windows", b"Source", self.docs)
        owner = dict(r.owner_binding(info, assets, site, self.notes),
                     owner_decision="APPROVE_PUBLIC_RELEASE", scope="github-website-stable",
                     approval_reference="synthetic-test-only")
        with patch.object(r, "ROOT", self.out):
            def check(record, website=site, details=info):
                r.authorize(details, assets, self.notes, record, owner_site=website)
            check(owner)
            with self.assertRaises(ValueError):
                r.authorize(info, assets, self.notes, owner)
            for field in owner:
                with self.assertRaises(ValueError, msg=field):
                    check(dict(owner, **{field: ""}))
            for path in [r.FEED, "history.html", "index.html", "_headers"]:
                with self.assertRaises(ValueError, msg=path):
                    check(owner, dict(site, **{path: b"changed"}))
            with self.assertRaises(ValueError):
                check(dict(owner, daybreak_updater_review="PASS"))
            with self.assertRaises(ValueError):
                check(owner, details=dict(info, status=r.PRIVATE))
            with self.assertRaises(ValueError):
                r.owner_binding(self.info, self.assets, self.site, self.notes)

    def test_older_or_future_owner_decisions_cannot_authorize_this_release(self):
        for wrong_version in ("1.2.4", "1.2.6"):
            info = dict(self.info, version=wrong_version)
            with self.assertRaises(ValueError):
                r.owner_binding(info, self.assets, self.site, self.notes)

    def test_history_is_read_only_and_keeps_the_migration_boundary(self):
        info = dict(self.info, version="1.2.5")
        assets, site = r.build_site("1.2.5", info, b"Windows", b"Source", self.docs)
        records = json.loads(site["history.json"])
        self.assertEqual([item["version"] for item in records], ["1.2.5", "1.2.4", "1.2.3", "1.2.2", "1.2.1", "1.2.0", "1.1.5", "1.1.4", "1.1.2"])
        self.assertEqual(records[0]["windows_sha256"], r.digest(assets[r.WIN]))
        self.assertEqual(records[0]["source_sha256"], r.digest(assets["ASTRAL-1.2.5-source.zip"]))
        self.assertNotIn(r.LEGACY.encode(), site["history.html"].lower())
        self.assertIn(b"/releases/tag/v1.1.2", site["history.html"])
        self.assertIn(b"/releases/download/v1.1.5/astral-portable-v2-win64.zip", site["history.html"])
        self.assertEqual(set(json.loads(site[r.FEED])), {"schema", "version", "size", "sha256"})
        _, preview = r.build_site("1.2.5", dict(info, status=r.PRIVATE), b"Windows", b"Source", self.docs)
        self.assertNotIn(b"1.2.5", preview["history.json"])

    def test_pages_retry_always_requires_exact_bytes(self):
        with patch.object(r.time, "sleep"), patch.object(r.subprocess, "check_output", side_effect=[b"old", b"new"]):
            r.verify_web("index.html", b"new")
        with patch.object(r.time, "sleep"), patch.object(r.subprocess, "check_output", return_value=b"old"):
            with self.assertRaises(ValueError):
                r.verify_web(r.FEED, b"new")

    def test_trainer_requires_the_full_pinned_inventory(self):
        import package_candidate as p
        sources = {"trainer/files.json": b"{}"}
        manifest = {}
        for i in range(10):
            name = f"doc{i}"
            sources["trainer/payload/" + name] = b"test"
            manifest[name] = {"size": 4, "sha256": r.digest(b"test")}
        for name in ("mods/Astral.asi", "mods/ViceHook.dll"):
            manifest[name] = {"size": 4, "sha256": r.digest(b"test")}
        sources["trainer/files.json"] = json.dumps(manifest).encode()
        a, v = self.out / "fixture1", self.out / "fixture2"
        a.write_bytes(b"test")
        v.write_bytes(b"test")
        self.assertEqual(len(p.trainer_files(sources, a, v)), 12)
        v.write_bytes(b"fail")
        with self.assertRaises(ValueError):
            p.trainer_files(sources, a, v)
        v.write_bytes(b"test")
        sources["trainer/payload/extra.txt"] = b"test"
        with self.assertRaises(ValueError):
            p.trainer_files(sources, a, v)

    def test_unexpected_file_blocks_upload(self):
        directory = self.out / "site"
        r.materialize(directory, self.site)
        r.unchanged(directory, self.site)
        (directory / "review.json").write_bytes(b"local")
        with self.assertRaises(ValueError):
            r.unchanged(directory, self.site)

    def test_github_requires_exact_digest_size_and_tag_commit(self):
        assets = [{"name": name, "size": len(data), "state": "uploaded", "digest": "sha256:" + r.digest(data),
                   "browser_download_url": f"https://github.com/{r.REPO}/releases/download/v1.1.4/{name}"}
                  for name, data in self.assets.items()]
        latest = {"tag_name": "v1.1.4", "draft": False, "prerelease": False, "assets": assets, "body": self.notes.decode()}
        commit = {"sha": self.info["source_commit"]}
        def check():
            with patch.object(r, "api", side_effect=[latest, commit]):
                r.check_latest("1.1.4", "a" * 40, self.assets, self.notes)
        check()
        for row, change in ((latest, {"prerelease": True}), (latest, {"tag_name": "v1.1.5"}),
                            (commit, {"sha": "b" * 40}), (assets[0], {"size": 0}), (assets[0], {"digest": None}),
                            (assets[0], {"browser_download_url": "https://example.invalid/file"}),
                            (latest, {"body": "No warning"}), (latest, {"body": self.notes.decode() + "changed"}),
                            (latest, {"assets": assets + [assets[0]]}),
                            (latest, {"assets": assets + [{"name": "ASTRAL-WIN64.ZIP"}]})):
            with patch.dict(row, change), self.assertRaises(ValueError):
                check()

    def test_staged_site_precedes_feed_and_failure_blocks_feed(self):
        for fail in (True, False):
            events = []
            def web(path, data):
                if path == "ASTRAL-1.1.4-Windows.zip" and fail:
                    raise ValueError("changed")
            with patch("builtins.print"), patch.object(r, "ROOT", self.out), patch.object(r, "git", side_effect=["", "a" * 40]), \
                 patch.object(r.shutil, "which", return_value="tool"), \
                 patch.object(r, "publish_github", side_effect=lambda *_: events.append("github")), \
                 patch.object(r, "deploy", side_effect=lambda _, files, rev: events.append("feed" if r.FEED in files else "site")), \
                 patch.object(r, "verify_web", side_effect=web), \
                 patch.object(r, "check_latest", side_effect=lambda *_: events.append("latest")):
                args = (self.info, self.assets, self.site, self.out / str(fail), self.notes, self.review)
                if fail:
                    with self.assertRaises(ValueError):
                        r.publish(*args)
                    self.assertEqual(events, ["github", "site"])
                else:
                    r.publish(*args)
                    self.assertEqual(events, ["github", "site", "latest", "feed", "latest"])


if __name__ == "__main__":
    unittest.main()
