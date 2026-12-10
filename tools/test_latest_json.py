"""Unit and CLI tests for `tools/latest-json.py`."""

from __future__ import annotations

import datetime
import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOLS_DIR = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("latest_json", TOOLS_DIR / "latest-json.py")
assert SPEC and SPEC.loader
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)


class LatestJsonTests(unittest.TestCase):
    def _populate(
        self, root: pathlib.Path, version: str, skip: str | None = None
    ) -> tuple[pathlib.Path, pathlib.Path]:
        assets = root / "assets"
        sigs = root / "sigs"
        assets.mkdir(parents=True, exist_ok=True)
        sigs.mkdir(parents=True, exist_ok=True)
        seen: set[str] = set()
        for _, asset in MOD.platform_assets(version):
            if asset in seen or asset == skip:
                continue
            seen.add(asset)
            (assets / asset).write_bytes(b"archive")
            (sigs / f"{asset}.sig").write_text(f"sig-for-{asset}\n", encoding="utf-8")
        return assets, sigs

    def test_builds_manifest_for_macos_and_linux(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            assets, sigs = self._populate(root, "0.9.0")
            now = datetime.datetime(2026, 12, 10, 12, 0, 0, tzinfo=datetime.timezone.utc)
            manifest = MOD.build_manifest(
                version="0.9.0",
                notes="First GPUI release\n",
                base_url="https://github.com/jemcorr/vile/releases/download/v0.9.0/",
                assets_dir=assets,
                sigs_dir=sigs,
                now=now,
            )
            self.assertEqual(manifest["version"], "0.9.0")
            self.assertEqual(manifest["notes"], "First GPUI release")
            self.assertEqual(manifest["pub_date"], "2026-12-10T12:00:00.000Z")
            platforms = manifest["platforms"]
            assert isinstance(platforms, dict)
            self.assertIn("darwin-aarch64", platforms)
            self.assertIn("linux-x86_64", platforms)
            self.assertIn("linux-x86_64-deb", platforms)
            self.assertNotIn("windows-x86_64", platforms)
            self.assertEqual(
                platforms["darwin-aarch64"]["url"],
                "https://github.com/jemcorr/vile/releases/download/v0.9.0/vile_0.9.0_macos_arm64.app.tar.gz",
            )
            self.assertEqual(
                platforms["darwin-aarch64"]["signature"],
                "sig-for-vile_0.9.0_macos_arm64.app.tar.gz",
            )

    def test_rejects_missing_assets_unless_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            assets, sigs = self._populate(root, "0.9.0", skip="vile_0.9.0_linux_amd64.deb")
            with self.assertRaises(ValueError):
                MOD.build_manifest(
                    version="0.9.0",
                    notes="notes",
                    base_url="https://example.invalid/v0.9.0",
                    assets_dir=assets,
                    sigs_dir=sigs,
                )
            partial = MOD.build_manifest(
                version="0.9.0",
                notes="notes",
                base_url="https://example.invalid/v0.9.0",
                assets_dir=assets,
                sigs_dir=sigs,
                allow_missing=True,
            )
            platforms = partial["platforms"]
            assert isinstance(platforms, dict)
            self.assertIn("darwin-aarch64", platforms)
            self.assertNotIn("linux-x86_64-deb", platforms)

    def test_rejects_bad_version_format(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            with self.assertRaises(ValueError):
                MOD.build_manifest(
                    version="v0.9.0",
                    notes="notes",
                    base_url="https://example.invalid",
                    assets_dir=root,
                    sigs_dir=root,
                )

    def test_cli_outputs_valid_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            assets, sigs = self._populate(root, "0.9.0")
            notes = root / "notes.md"
            notes.write_text("Release notes", encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS_DIR / "latest-json.py"),
                    "--version",
                    "0.9.0",
                    "--notes",
                    str(notes),
                    "--base-url",
                    "https://github.com/jemcorr/vile/releases/download/v0.9.0",
                    "--assets",
                    str(assets),
                    "--sigs",
                    str(sigs),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            parsed = json.loads(proc.stdout)
            self.assertEqual(parsed["version"], "0.9.0")
            self.assertEqual(len(parsed["platforms"]), 5)


if __name__ == "__main__":
    unittest.main()
