#!/usr/bin/env python3
"""Writes DIR as a .tar.gz or .zip archive, by OUT's suffix.

usage: archive.py <OUT> <DIR>

Entries are named from DIR's own name down, in sorted order, with the
SOURCE_DATE_EPOCH time (default 1980-01-01), owner 0 and mode 0755 for an
executable or .exe file and 0644 otherwise, so the same input gives the same
bytes on every host.
"""

import gzip
import io
import os
import sys
import tarfile
import time
import zipfile

ZIP_EPOCH = 315532800  # 1980-01-01, the earliest time a zip entry holds.


def entries(root):
    base = os.path.dirname(os.path.abspath(root))
    for top, dirs, files in os.walk(root):
        dirs.sort()
        for name in sorted(files):
            path = os.path.join(top, name)
            # Windows file systems keep no executable bit.
            executable = name.endswith(".exe") or (os.name != "nt" and os.access(path, os.X_OK))
            arcname = os.path.relpath(path, base).replace(os.sep, "/")
            yield path, arcname, 0o755 if executable else 0o644


def write_tar(out, root, mtime):
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.PAX_FORMAT) as tar:
        for path, arcname, mode in entries(root):
            info = tarfile.TarInfo(arcname)
            info.size = os.path.getsize(path)
            info.mtime = mtime
            info.mode = mode
            with open(path, "rb") as data:
                tar.addfile(info, data)
    with open(out, "wb") as f, gzip.GzipFile(fileobj=f, mode="wb", mtime=0, filename="") as gz:
        gz.write(raw.getvalue())


def write_zip(out, root, mtime):
    stamp = time.gmtime(max(mtime, ZIP_EPOCH))[:6]
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for path, arcname, mode in entries(root):
            info = zipfile.ZipInfo(arcname, stamp)
            info.create_system = 3  # Unix, so unzip applies the mode.
            info.external_attr = (0o100000 | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            with open(path, "rb") as data:
                z.writestr(info, data.read())


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__.strip().splitlines()[2])
    out, root = sys.argv[1], sys.argv[2]
    mtime = int(os.environ.get("SOURCE_DATE_EPOCH", ZIP_EPOCH))
    if out.endswith(".tar.gz"):
        write_tar(out, root, mtime)
    elif out.endswith(".zip"):
        write_zip(out, root, mtime)
    else:
        raise SystemExit(f"{out}: not .tar.gz or .zip")


if __name__ == "__main__":
    main()
