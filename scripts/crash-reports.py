#!/usr/bin/env python3
"""Prints the macOS crash reports of test binaries written since a time.

usage: crash-reports.py <since> [<process name prefix>...]

Reads the .ips files in ~/Library/Logs/DiagnosticReports and
/Library/Logs/DiagnosticReports modified at or after <since> (seconds since
the epoch) whose file name starts with a prefix, or all of them when none is
given, waiting up to 30 s for the first. For each it prints the exception,
the termination reason, the application-specific messages, then the frames
of the crashed thread and of thread 0; with none it says so.
"""

import json
import os
import sys
import time

DIRS = [os.path.expanduser("~/Library/Logs/DiagnosticReports"), "/Library/Logs/DiagnosticReports"]
WAIT_SECS = 30
# A report holds thousands of frames across its threads; one thread's top
# frames name the fault.
MAX_FRAMES = 40
MAX_REPORT = 16 * 1024 * 1024


def frames(thread, images):
    for f in thread.get("frames", [])[:MAX_FRAMES]:
        i = f.get("imageIndex")
        image = images[i].get("name", "?") if isinstance(i, int) and 0 <= i < len(images) else "?"
        symbol = f.get("symbol", "?")
        print(f"    {image} {symbol} +{f.get('symbolLocation', f.get('imageOffset', 0))}")


def show(path):
    with open(path, "rb") as fh:
        raw = fh.read(MAX_REPORT).decode("utf-8", "replace")
    head, _, body = raw.partition("\n")
    try:
        name = json.loads(head).get("name", "?")
        report = json.loads(body)
    except ValueError:
        print(f"crash-reports: {path}: not an .ips report")
        return
    print(f"crash-reports: {path} ({name})")
    for key in ("exception", "termination", "asi", "ktriageinfo"):
        if key in report:
            print(f"  {key}: {json.dumps(report[key])[:2000]}")
    images = report.get("usedImages", [])
    threads = report.get("threads", [])
    crashed = report.get("faultingThread", 0)
    for n in dict.fromkeys([crashed, 0]):
        if isinstance(n, int) and 0 <= n < len(threads):
            t = threads[n]
            print(f"  thread {n} {t.get('name', '')} {t.get('queue', '')}".rstrip() + ":")
            frames(t, images)


def main():
    if len(sys.argv) < 2:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    since = float(sys.argv[1])
    prefixes = tuple(sys.argv[2:]) or ("",)
    # ReportCrash writes the report some seconds after the process dies.
    deadline = time.monotonic() + WAIT_SECS
    while True:
        found = reports(since, prefixes)
        if found or time.monotonic() >= deadline:
            break
        time.sleep(1)
    for path in found:
        show(path)
    if not found:
        print(f"crash-reports: no report in {', '.join(DIRS)} within {WAIT_SECS} s")
    return 0


def reports(since, prefixes):
    found = []
    for d in DIRS:
        try:
            names = sorted(os.listdir(d))
        except OSError:
            continue
        for n in names:
            path = os.path.join(d, n)
            if n.endswith(".ips") and n.startswith(prefixes) and os.path.getmtime(path) >= since:
                found.append(path)
    return found


if __name__ == "__main__":
    sys.exit(main())
