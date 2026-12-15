"""Provision only this source tree's verified Linux browser, offline.

Reads a fixed-name, separately acquired npm tarball, never runs its package
scripts, unpacks exactly one verified regular member, never replaces a file.
"""
from __future__ import annotations

import hashlib
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile


ROOT = Path(__file__).resolve().parent
ARCHIVE = ROOT / "sparticuz-chromium-158.0.1.tgz"
TAR_HASH = "7501f4d7659320a25c86568246c2ca87f5517860fb4af0e165d67c2e940fb84e"
BROWSER_HASH = "78af8b346e62fd075f14f898754c867a217302095cac0efb5560f9307aff3121"
BROWSER_BYTES = 221_207_776


def unpack(data: bytes) -> bytes:
    # Brotli command or built-in Node zlib for offline compression support.
    # Neither is needed to build or run Hardcase after this one-time step.
    if brotli := shutil.which("brotli"):
        command = [brotli, "-d", "-c"]
    elif node := shutil.which("node"):
        js = (
            "const fs = require('node:fs');"
            "const zlib = require('node:zlib');"
            "process.stdout.write(zlib.brotliDecompressSync(fs.readFileSync(0)));"
        )
        command = [node, "-e", js]
    else:
        raise SystemExit("Install the Brotli command or Node.js to unpack the reviewed browser.")
    return subprocess.run(command, input=data, stdout=subprocess.PIPE,
                          check=True, timeout=120).stdout


def prepare() -> None:
    if len(sys.argv) != 1 or platform.system() != "Linux" or platform.machine() != "x86_64":
        raise SystemExit("This helper prepares only the fixed Linux x86-64 target.")
    if ARCHIVE.is_symlink() or not ARCHIVE.is_file() or ARCHIVE.stat().st_size != 76_429_276:
        raise SystemExit(f"Place the original pinned {ARCHIVE.name} beside this script.")
    if hashlib.sha256(ARCHIVE.read_bytes()).hexdigest() != TAR_HASH:
        raise SystemExit("Archive checksum mismatch; no extraction attempted.")
    tools = ROOT / ".tools"
    if tools.is_symlink() or (tools.exists() and not tools.is_dir()):
        raise SystemExit("Use a clean source directory.")
    exe = tools / "chromium"
    if exe.exists() or exe.is_symlink():
        raise SystemExit("Not replacing an existing browser. Use a fresh extraction.")
    with tarfile.open(ARCHIVE, "r:gz") as archive:
        member = archive.getmember("package/bin/chromium.br")
        if not member.isfile() or not 1 <= member.size < 80_000_000:
            raise SystemExit("Unexpected browser payload.")
        buf = archive.extractfile(member)
        if not buf:
            raise SystemExit("Missing browser payload.")
        with buf:
            chromium = unpack(buf.read())
    if len(chromium) != BROWSER_BYTES or hashlib.sha256(chromium).hexdigest() != BROWSER_HASH:
        raise SystemExit("Extracted browser failed verification.")
    tools.mkdir(mode=0o700, exist_ok=True)
    (tools / "locales").mkdir(mode=0o700, exist_ok=True)
    with exe.open("xb") as out:
        out.write(chromium)
    exe.chmod(0o700)
    print(f"Verified offline browser: {BROWSER_HASH[:16]}")


if __name__ == "__main__":
    prepare()
