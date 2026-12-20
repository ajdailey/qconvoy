#!/usr/bin/env python3
"""Writes and checks the release SBOM (CycloneDX JSON).

usage: sbom.py merge VERSION REPO CLI.json GUI.json OUT.json NAME=VERSION...
       sbom.py check SBOM.json

merge: joins the cargo-cyclonedx SBOMs of qconvoy-cli and qconvoy-gui under
one root component, qconvoy VERSION. Each component and dependency appears
once; a dependency both inputs list gets the union of their edges. REPO, the
checkout path in the path+file bom-refs, becomes /qconvoy, so the file does not
name the build host's directory. Each NAME=VERSION adds the GENERIC component
NAME, which every GENERIC entry needs. The serial number is a hash of the
content, so the same inputs give the same file.

check: fails unless the SBOM holds every REQUIRED crate and GENERIC component.
"""

import json
import sys
import urllib.parse
import uuid

# Components cargo cannot see: name -> (purl namespace, type, license, the
# crates that link it or None for the release itself, description).
GENERIC = {
    "musl": (
        "musl",
        "library",
        {"license": {"id": "MIT"}},
        ["qconvoy-cli"],
        "C runtime statically linked into the Linux qconvoy CLI, from the Rust toolchain",
    ),
    "glibc": (
        "gnu",
        "library",
        {"expression": "LGPL-2.1-or-later"},
        ["qconvoy-gui"],
        "Startup objects zig builds from glibc and links into the Linux desktop programs; "
        "libc itself loads from the host",
    ),
    "zig": (
        "ziglang",
        "library",
        {"expression": "MIT AND Apache-2.0 WITH LLVM-exception"},
        ["qconvoy-gui"],
        "Runtime zig builds and links into the Linux desktop programs: LLVM libunwind, "
        "and the UBSan runtime and compiler_rt for aws-lc's jitterentropy, built at -O0",
    ),
    "msvc-crt": (
        "microsoft",
        "library",
        {"license": {"name": "Microsoft Visual Studio license terms"}},
        ["qconvoy-cli", "qconvoy-gui"],
        "Static Visual C++ runtime (libcmt, libvcruntime) linked into the Windows programs",
    ),
    "ucrt": (
        "microsoft",
        "library",
        {"license": {"name": "Microsoft Windows SDK license terms"}},
        ["qconvoy-cli", "qconvoy-gui"],
        "Static Universal C Runtime (libucrt) linked into the Windows programs",
    ),
    "nsis": (
        "nsis",
        "application",
        {"license": {"id": "Zlib"}},
        None,
        "Installer and uninstaller stubs and plugins in the Windows setup",
    ),
}

# Crates whose absence means a program's stack is missing: both programs, the
# GTK, Win32 and AppKit frontends, and the update check's HTTP and TLS.
REQUIRED = [
    "qconvoy-cli",
    "qconvoy-gui",
    "gtk4",
    "windows",
    "objc2",
    "objc2-app-kit",
    "ureq",
    "rustls",
    "aws-lc-sys",
]


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def relocate(value, old, new):
    """Replaces old with new in every string inside value."""
    if isinstance(value, str):
        return value.replace(old, new)
    if isinstance(value, list):
        return [relocate(v, old, new) for v in value]
    if isinstance(value, dict):
        return {k: relocate(v, old, new) for k, v in value.items()}
    return value


def generic(name, version):
    namespace, kind, lic, _, description = GENERIC[name]
    purl = f"pkg:generic/{namespace}/{name}@{urllib.parse.quote(version, safe='')}"
    return {
        "type": kind,
        "bom-ref": purl,
        "name": name,
        "version": version,
        "licenses": [lic],
        "purl": purl,
        "description": description,
    }


def merge(version, repo, inputs, versions):
    old = "path+file://" + repo.rstrip("/")
    boms = [relocate(load(p), old, "path+file:///qconvoy") for p in inputs]
    crates = {b["metadata"]["component"]["name"]: b["metadata"]["component"] for b in boms}
    components = {}
    deps = {}
    for bom in boms:
        for c in [bom["metadata"]["component"], *bom.get("components", [])]:
            components.setdefault(c["bom-ref"], c)
        for d in bom.get("dependencies", []):
            deps.setdefault(d["ref"], set()).update(d.get("dependsOn", []))

    first = boms[0]["metadata"]["component"]
    quoted = urllib.parse.quote(version, safe="")
    root = {
        "type": "application",
        "bom-ref": f"pkg:github/ajdailey/qconvoy@{quoted}",
        "name": "qconvoy",
        "version": version,
        "description": "The qconvoy CLI and the qconvoy-send and qconvoy-receive desktop programs",
        "licenses": first.get("licenses", []),
        "purl": f"pkg:github/ajdailey/qconvoy@{quoted}",
        "externalReferences": first.get("externalReferences", []),
    }
    deps[root["bom-ref"]] = {c["bom-ref"] for c in crates.values()}
    for name, (_, _, _, linked_by, _) in GENERIC.items():
        c = generic(name, versions[name])
        components[c["bom-ref"]] = c
        deps[c["bom-ref"]] = set()
        for crate in linked_by or [None]:
            ref = crates[crate]["bom-ref"] if crate else root["bom-ref"]
            deps.setdefault(ref, set()).add(c["bom-ref"])

    meta = boms[0]["metadata"]
    out = {
        "bomFormat": "CycloneDX",
        "specVersion": boms[0]["specVersion"],
        "version": 1,
        "metadata": {
            "timestamp": meta["timestamp"],
            "tools": meta.get("tools", []),
            "component": root,
            "properties": meta.get("properties", []),
        },
        "components": [components[k] for k in sorted(components)],
        "dependencies": [{"ref": k, "dependsOn": sorted(deps[k])} for k in sorted(deps)],
    }
    content = json.dumps(out, sort_keys=True).encode("utf-8")
    serial = uuid.uuid5(uuid.NAMESPACE_URL, content.hex())
    return {"serialNumber": f"urn:uuid:{serial}", **out}


def check(bom):
    names = {c["name"] for c in bom.get("components", [])}
    purls = [c.get("purl", "") for c in bom.get("components", [])]
    missing = [n for n in REQUIRED if n not in names]
    for name, (namespace, *_) in GENERIC.items():
        if not any(p.startswith(f"pkg:generic/{namespace}/{name}@") for p in purls):
            missing.append(name)
    return missing


def main():
    args = sys.argv[1:]
    if len(args) >= 6 and args[0] == "merge":
        versions = dict(a.split("=", 1) for a in args[6:] if "=" in a)
        absent = [n for n in GENERIC if not versions.get(n)]
        if absent:
            sys.exit(f"sbom: no version for {', '.join(absent)}")
        bom = merge(args[1], args[2], args[3:5], versions)
        with open(args[5], "w", encoding="utf-8", newline="\n") as out:
            json.dump(bom, out, indent=2)
            out.write("\n")
    elif len(args) == 2 and args[0] == "check":
        missing = check(load(args[1]))
        if missing:
            sys.exit(f"sbom: {args[1]} lacks {', '.join(missing)}")
        print(f"sbom: {args[1]} holds {', '.join(REQUIRED)} and {', '.join(GENERIC)}")
    else:
        sys.exit(__doc__.split("\n\n")[1])


if __name__ == "__main__":
    main()
