#!/usr/bin/env python3
"""Writes the static updater manifest (`latest.json`) for one release to stdout."""

from __future__ import annotations

import argparse
import datetime
import json
import pathlib
import re
import sys


def platform_assets(version: str) -> list[tuple[str, str]]:
    """Each updater platform key and the release asset it serves (PD1: macOS + Linux)."""
    macos = f"vile_{version}_macos_arm64.app.tar.gz"
    appimage = f"vile_{version}_linux_amd64.AppImage"
    deb = f"vile_{version}_linux_amd64.deb"
    return [
        ("darwin-aarch64-app", macos),
        ("darwin-aarch64", macos),
        ("linux-x86_64-appimage", appimage),
        ("linux-x86_64", appimage),
        ("linux-x86_64-deb", deb),
    ]


def build_manifest(
    *,
    version: str,
    notes: str,
    base_url: str,
    assets_dir: pathlib.Path,
    sigs_dir: pathlib.Path,
    allow_missing: bool = False,
    now: datetime.datetime | None = None,
) -> dict[str, object]:
    """Builds the manifest object. Raises ValueError when an asset or signature is missing."""
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError(f'version must be MAJOR.MINOR.PATCH, got "{version}"')
    base = base_url.rstrip("/")
    platforms: dict[str, dict[str, str]] = {}
    missing: list[str] = []
    for key, asset in platform_assets(version):
        asset_path = assets_dir / asset
        sig_path = sigs_dir / f"{asset}.sig"
        if not asset_path.is_file() or not sig_path.is_file():
            missing.append(asset)
            continue
        platforms[key] = {
            "signature": sig_path.read_text(encoding="utf-8").strip(),
            "url": f"{base}/{asset}",
        }
    if missing and not allow_missing:
        raise ValueError(f"missing asset or signature for: {', '.join(missing)}")
    ts = (now or datetime.datetime.now(datetime.timezone.utc)).strftime(
        "%Y-%m-%dT%H:%M:%S.000Z"
    )
    return {
        "version": version,
        "notes": notes.strip(),
        "pub_date": ts,
        "platforms": platforms,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build latest.json release manifest.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--notes", required=True, type=pathlib.Path)
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--assets", required=True, type=pathlib.Path)
    parser.add_argument("--sigs", required=True, type=pathlib.Path)
    parser.add_argument("--allow-missing", action="store_true")
    args = parser.parse_args(argv)

    manifest = build_manifest(
        version=args.version,
        notes=args.notes.read_text(encoding="utf-8"),
        base_url=args.base_url,
        assets_dir=args.assets,
        sigs_dir=args.sigs,
        allow_missing=args.allow_missing,
    )
    sys.stdout.write(json.dumps(manifest, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:  # noqa: BLE001
        sys.stderr.write(f"latest-json: {exc}\n")
        raise SystemExit(1)
