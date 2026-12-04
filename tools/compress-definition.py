#!/usr/bin/env python3
"""Compress a Vial definition exactly as vial-qmk embeds it in firmware.

Same steps as vial-qmk util/vial_generate_definition.py (pinned commit in
tools/fetch-vial-qmk.sh): minify with json.dumps(separators=(',', ':')),
then lzma.compress with Python's defaults (xz format, preset 6, CRC64).
Writes the raw compressed bytes instead of a C header.

Usage: tools/compress-definition.py vial.json vial.json.xz
"""
import json
import lzma
import sys


def main():
    if len(sys.argv) != 3:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 1
    with open(sys.argv[1], "r") as inf:
        data = inf.read()
    data = json.dumps(json.loads(data), separators=(",", ":")).strip()
    with open(sys.argv[2], "wb") as outf:
        outf.write(lzma.compress(data.encode("utf-8")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
