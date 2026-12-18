#!/usr/bin/env python3
"""Writes the NSIS include files.nsh for the setup stage DIR.

usage: nsis-files.py <DIR> <OUT.nsh>

files.nsh defines four macros, every list sorted by path, so the setup does
not depend on the order the host lists a directory:

- QCONVOY_INSTALL_FILES: a File command for every file under DIR.
- QCONVOY_UNINSTALL_FILES DELETE: pushes each of those files' installed path
  and calls DELETE, then an RMDir for each directory, deepest first.
- QCONVOY_EACH_FILE FUNC: pushes each file's path relative to DIR and calls
  FUNC.
- QCONVOY_OWNED_NAME: sets $R1 to 1 when $R0 names an entry directly under
  DIR, else to 0.
"""

import os
import sys


def collect(root):
    """Returns the sorted /-separated directories and files under root."""
    dirs, files = [], []
    for top, subdirs, names in os.walk(root):
        rel = os.path.relpath(top, root).replace(os.sep, "/")
        prefix = "" if rel == "." else rel + "/"
        dirs.extend(prefix + d for d in subdirs)
        files.extend(prefix + n for n in names)
    return sorted(dirs), sorted(files)


def escape(text):
    """Quotes text for an NSIS string: $ and the double quote are special."""
    return text.replace("$", "$$").replace('"', '$\\"')


def target(relative):
    """The installed path of a /-separated path under the stage."""
    if not relative:
        return "$INSTDIR"
    return "$INSTDIR\\" + escape(relative.replace("/", "\\"))


def render(root):
    root = os.path.abspath(root)
    dirs, files = collect(root)
    out = ["!macro QCONVOY_INSTALL_FILES\n"]
    current = None
    for f in files:
        d = f.rpartition("/")[0]
        if d != current:
            out.append(f'  SetOutPath "{target(d)}"\n')
            current = d
        out.append(f'  File "{escape(os.path.join(root, *f.split("/")))}"\n')
    out.append('  SetOutPath "$INSTDIR"\n')
    out.append("!macroend\n\n")

    out.append("!macro QCONVOY_UNINSTALL_FILES DELETE\n")
    for f in files:
        out.append(f'  Push "{target(f)}"\n')
        out.append("  Call ${DELETE}\n")
    out.extend(f'  RMDir "{target(d)}"\n' for d in reversed(dirs))
    out.append("!macroend\n\n")

    out.append("!macro QCONVOY_EACH_FILE FUNC\n")
    for f in files:
        relative = escape(f.replace("/", "\\"))
        out.append(f'  Push "{relative}"\n')
        out.append("  Call ${FUNC}\n")
    out.append("!macroend\n\n")

    out.append("!macro QCONVOY_OWNED_NAME\n")
    out.append("  StrCpy $R1 0\n")
    for name in sorted(e for e in dirs + files if "/" not in e):
        out.append(f'  ${{If}} $R0 == "{escape(name)}"\n')
        out.append("    StrCpy $R1 1\n")
        out.append("  ${EndIf}\n")
    out.append("!macroend\n")
    return "".join(out)


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: nsis-files.py <DIR> <OUT.nsh>")
    if not os.path.isdir(sys.argv[1]):
        sys.exit(f"nsis-files: {sys.argv[1]} is not a directory")
    with open(sys.argv[2], "w", encoding="utf-8", newline="\n") as out:
        out.write(render(sys.argv[1]))


if __name__ == "__main__":
    main()
