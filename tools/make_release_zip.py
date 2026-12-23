#!/usr/bin/env python3
"""Build a self-contained kern release zip for v0.1.

The zip holds the release binaries (kern.exe and kern-mcp.exe on Windows),
README.md, CHANGELOG.md, the licence files, docs/ and examples/ under one
top-level folder kern-<version>/. Entry names are relative and every included
file is checked for this machine's paths and common secret shapes before the
zip is written. The script does not choose a licence, tag, push or publish.

Usage:
  python tools/make_release_zip.py
  python tools/make_release_zip.py --out dist/kern-v0.1.0-windows-x64.zip

Then check the zip with:
  python tools/release_smoke.py --zip dist/kern-v0.1.0-windows-x64.zip
"""
from __future__ import annotations

import argparse
import hashlib
import os
import re
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

# Text files that must come along at the top of the archive.
TOP_FILES = [
    "README.md",
    "RELEASE-NOTES.md",
    "CHANGELOG.md",
    "LICENSE_LGPL_21.txt",
    "OCCT_LGPL_EXCEPTION.txt",
]
TOP_DIRS = ["docs", "examples"]

# Anything matching these is a bug in the release contents, never shipped.
SECRET_PATTERNS = [
    re.compile(rb"ghp_[A-Za-z0-9]{20,}"),
    re.compile(rb"github_pat_[A-Za-z0-9_]{20,}"),
    re.compile(rb"AKIA[0-9A-Z]{16}"),
    re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
]
SKIP_NAMES = {".DS_Store", "Thumbs.db", "__pycache__"}


def read_version() -> str:
    text = open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8").read()
    section = text.split("[workspace.package]", 1)[1]
    match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', section)
    if not match:
        raise SystemExit("Cargo.toml has no [workspace.package] version")
    return match.group(1)


def included_files(folder: str):
    """Yield regular files under folder in sorted, relative form."""
    for dirpath, dirnames, filenames in os.walk(folder):
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_NAMES)
        for name in sorted(filenames):
            if name in SKIP_NAMES or name.endswith((".pyc", ".pyo")):
                continue
            full = os.path.join(dirpath, name)
            if os.path.isfile(full):
                yield full, os.path.relpath(full, ROOT).replace("\\", "/")


def forbidden_markers() -> list[bytes]:
    markers = [
        ROOT,
        ROOT.replace("\\", "/"),
        os.path.expanduser("~"),
        os.path.expanduser("~").replace("\\", "/"),
        os.environ.get("USERPROFILE", ""),
        os.environ.get("TEMP", ""),
        os.environ.get("TMP", ""),
        "opencode-test",
        "kern-workers",
    ]
    # These catch other checkouts on a machine with the same user name.
    if os.environ.get("USERNAME"):
        markers.append("C:\\Users\\" + os.environ["USERNAME"])
        markers.append("C:/Users/" + os.environ["USERNAME"])
    out = []
    for marker in markers:
        marker = (marker or "").strip()
        if len(marker) >= 4 and marker not in ("/tmp", "/var"):
            for enc in ("utf-8", "utf-16-le"):
                out.append(marker.encode(enc))
    return out


BINARY_NAMES = ("kern", "kern.exe", "kern-mcp", "kern-mcp.exe")


def check_contents(arcname: str, data: bytes, markers: list[bytes]):
    for marker in markers:
        if marker in data:
            hint = ""
            if arcname.rsplit("/", 1)[-1] in BINARY_NAMES:
                hint = (
                    "; rebuild the binaries with the cargo registry path remapped"
                    " (--remap-path-prefix, see tools/RELEASE_CHECKLIST.md step 0)"
                )
            raise SystemExit(
                f"release check failed: {arcname} contains a machine path"
                f" ({marker!r}){hint}"
            )
    for pattern in SECRET_PATTERNS:
        match = pattern.search(data)
        if match:
            raise SystemExit(
                f"release check failed: {arcname} matches a secret-like pattern "
                f"{match.group(0)[:24]!r}"
            )


def build_zip(out_path: str, bin_dir: str, version: str):
    top = f"kern-{version}"
    on_windows = os.name == "nt"
    kern_name = "kern.exe" if on_windows else "kern"
    mcp_name = "kern-mcp.exe" if on_windows else "kern-mcp"
    if not os.path.isabs(bin_dir):
        bin_dir = os.path.join(ROOT, bin_dir)
    binaries = []
    for name in (kern_name, mcp_name):
        path = os.path.join(bin_dir, name)
        if not os.path.isfile(path):
            raise SystemExit(
                f"missing release binary {path}; run cargo build --release first"
            )
        binaries.append((path, name))

    entries = []  # (arcname, path or None, bytes or None)
    for path, name in binaries:
        entries.append((f"{top}/{name}", path, None))
    for rel in TOP_FILES:
        path = os.path.join(ROOT, rel)
        if not os.path.isfile(path):
            raise SystemExit(f"missing release file {rel}")
        entries.append((f"{top}/{rel}", path, None))
    for rel_dir in TOP_DIRS:
        folder = os.path.join(ROOT, rel_dir)
        if not os.path.isdir(folder):
            raise SystemExit(f"missing release folder {rel_dir}/")
        for path, rel in included_files(folder):
            entries.append((f"{top}/{rel}", path, None))
    entries.sort(key=lambda item: item[0])

    markers = forbidden_markers()
    # Check every payload before writing anything.
    for arcname, path, _ in entries:
        if ".." in arcname.split("/") or arcname.startswith("/") or ":" in arcname:
            raise SystemExit(f"unsafe archive name {arcname!r}")
        with open(path, "rb") as f:
            data = f.read()
        check_contents(arcname, data, markers)

    out_path = os.path.abspath(out_path)
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    tmp_path = out_path + ".tmp"
    fixed_time = (2026, 12, 20, 0, 0, 0)
    with zipfile.ZipFile(tmp_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for arcname, path, _ in entries:
            info = zipfile.ZipInfo(arcname, date_time=fixed_time)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = (0o755 if arcname in (
                f"{top}/{kern_name}", f"{top}/{mcp_name}") else 0o644) << 16
            with open(path, "rb") as f:
                zf.writestr(info, f.read())
    os.replace(tmp_path, out_path)

    digest = hashlib.sha256()
    with open(out_path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    uncompressed = sum(os.path.getsize(path) for _, path, _ in entries)
    size = os.path.getsize(out_path)
    print(f"wrote {out_path}")
    print(f"version {version}; {len(entries)} files; "
          f"{uncompressed} bytes raw, {size} bytes zipped")
    print(f"sha256 {digest.hexdigest()}")
    print(f"top folder {top}/")
    for arcname, path, _ in entries:
        if arcname.count("/") == 1 or arcname.endswith(("/expected_volumes.json",)):
            print(f"  {arcname} ({os.path.getsize(path)} bytes)")
    return out_path


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", default=None,
                        help="output zip path (default dist/kern-v<version>-<platform>.zip)")
    parser.add_argument("--bin-dir", default=os.path.join("target", "release"),
                        help="folder holding the built kern and kern-mcp binaries")
    parser.add_argument("--version", default=None,
                        help="version string (default: workspace version in Cargo.toml)")
    args = parser.parse_args()
    version = args.version or read_version()
    platform = "windows-x64" if os.name == "nt" else (
        "macos" if sys.platform == "darwin" else "linux")
    out = args.out or os.path.join(ROOT, "dist", f"kern-v{version}-{platform}.zip")
    if not os.path.isabs(out):
        out = os.path.join(ROOT, out)
    build_zip(out, args.bin_dir, version)


if __name__ == "__main__":
    main()
