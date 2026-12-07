"""Writes THIRD-PARTY.txt to standard output from the files scripts/third-party.sh
leaves in DIR: cargo-about's JSON (about.json) and one cargo tree listing per
package and target (<package>.<target>), for the targets in TARGETS. The Rust
standard library and musl are added by hand: they are in no Cargo.lock. The
musl text is read from LICENSES."""

import hashlib
import json
import re
import sys
import textwrap
from pathlib import Path

WIDTH = 78
RULE = "=" * WIDTH
CLI, GUI = "qconvoy-cli", "qconvoy-gui"
NAMES = {CLI: "qconvoy", GUI: "qconvoy-send and qconvoy-receive"}
PLATFORMS = [("Linux", "linux"), ("Windows", "windows"), ("macOS", "apple")]
STD = ("Rust standard library", "MIT OR Apache-2.0", "Apache-2.0")
# The musl release the toolchain's musl targets link (musl-toolchain.sh under
# src/ci/docker/scripts in rust-lang/rust); check it when the toolchain changes.
MUSL = ("musl libc", "1.2.5")
MUSL_SOURCE = "https://git.musl-libc.org/cgit/musl/tree/?h=v1.2.5"
# The placeholder form of the SPDX license templates, as in
# "Copyright (c) <year> <copyright holders>".
PLACEHOLDER = re.compile(r"<[a-z][a-z ]*>")
# Packages whose LICENSE scripts/licenses holds split into one text per
# license (scripts/about.toml), with the SHA-256 of the LICENSE split.
SPLIT = {
    "aws-lc-rs": "b50b376e7d24a0598488b730c3034ffcd0b58dd36c0913a24b9903a3cfd04bf7",
    "aws-lc-sys": "728536b4160e051f86d7c9c388f704866b3d512cd7df97ac3516c65279523c4e",
}


def fail(message):
    sys.exit(f"third-party: {message}")


def programs(path):
    """Each package in the targets file and its targets, in file order."""
    out = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        package, target = line.split()
        if package not in NAMES:
            fail(f"{path} names {package}, which is not a shipped program")
        out.setdefault(package, []).append(target)
    if set(out) != set(NAMES):
        fail(f"{path} must list targets for {join(sorted(NAMES))}")
    return out


def tree(path):
    """The registry crates of one cargo tree listing, as (name, version)."""
    crates = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) < 2:
            continue
        # A workspace member carries its path: "qconvoy-core v0.1.0 (/...)".
        if len(parts) > 2 and parts[2] != "(*)":
            continue
        crates.add((parts[0], parts[1].removeprefix("v")))
    return crates


def platforms(targets, shipped):
    """'every platform', or the platforms in targets, an architecture named
    where only one of a platform's two targets is in the set."""
    if set(targets) == set(shipped):
        return "every platform"
    out = []
    for label, key in PLATFORMS:
        own = [t for t in shipped if key in t]
        have = [t for t in own if t in targets]
        if len(have) == len(own):
            out.append(label)
        else:
            out += [f"{label} {t.split('-')[0]}" for t in have]
    return join(out)


def join(items):
    if len(items) <= 1:
        return "".join(items)
    return ", ".join(items[:-1]) + " and " + items[-1]


def ships_in(where, shipped):
    cli, gui = where.get(CLI, set()), where.get(GUI, set())
    if cli == set(shipped[CLI]) and gui == set(shipped[GUI]):
        return "every program on every platform"
    on = {p: platforms(where[p], shipped[p]) for p in (CLI, GUI) if where.get(p)}
    if len(on) == 2 and on[CLI] == on[GUI]:
        return f"every program on {on[CLI]}"
    return "; ".join(f"{NAMES[p]} on {text}" for p, text in on.items())


def normalize(text):
    lines = [line.rstrip() for line in textwrap.dedent(text.expandtabs(4)).splitlines()]
    while lines and not lines[0]:
        lines.pop(0)
    while lines and not lines[-1]:
        lines.pop()
    return "\n".join(lines)


def main():
    if len(sys.argv) != 5:
        fail("usage: third-party.py DIR RUST_VERSION TARGETS LICENSES")
    work, rust = Path(sys.argv[1]), sys.argv[2]
    shipped = programs(Path(sys.argv[3]))
    musl_text = (Path(sys.argv[4]) / "musl-COPYRIGHT").read_text(encoding="utf-8")
    where = {}
    for program, targets in shipped.items():
        for target in targets:
            for crate in tree(work / f"{program}.{target}"):
                where.setdefault(crate, {}).setdefault(program, set()).add(target)
    if not where:
        fail("cargo tree listed no crates")

    about = json.loads((work / "about.json").read_text(encoding="utf-8"))
    declared = {}
    for c in about["crates"]:
        p = c["package"]
        declared[(p["name"], p["version"])] = c["license"]
    for c in about["crates"]:
        p = c["package"]
        if p["name"] not in SPLIT or (p["name"], p["version"]) not in where:
            continue
        digest = hashlib.sha256(
            (Path(p["manifest_path"]).parent / "LICENSE").read_bytes()
        ).hexdigest()
        if digest != SPLIT[p["name"]]:
            fail(
                f"the LICENSE of {p['name']} {p['version']} (sha256 {digest}) is not the one "
                "split in scripts/licenses; split it again and update SOURCES, "
                "scripts/about.toml and SPLIT in scripts/third-party.py"
            )
    missing = sorted(set(where) - set(declared))
    if missing:
        fail(f"cargo-about has no license for {', '.join(f'{n} {v}' for n, v in missing)}")

    # (license id, normalized text) -> name, crates using it
    texts = {}
    for lic in about["licenses"]:
        users = {(u["crate"]["name"], u["crate"]["version"]) for u in lic["used_by"]}
        users &= set(where)
        if lic["id"] == STD[2] and lic["source_path"] is None:
            users.add(STD[:1] + (rust,))
        if not users:
            continue
        key = (lic["id"], normalize(lic["text"]))
        texts.setdefault(key, [lic["name"], set()])[1].update(users)
    std = STD[:1] + (rust,)
    if not any(std in users for _, users in texts.values()):
        fail(f"cargo-about gave no SPDX {STD[2]} text for the Rust standard library")
    texts.setdefault(("MIT", normalize(musl_text)), ["MIT License", set()])[1].add(MUSL)
    for (_, text), (lname, users) in texts.items():
        if found := PLACEHOLDER.search(text):
            fail(
                f"the {lname} text for {join([f'{n} {v}' for n, v in sorted(users)])} holds "
                f"the template placeholder {found[0]}; commit the upstream text in "
                "scripts/licenses and point scripts/about.toml at it"
            )
    under = {}
    for (lid, _), (_, users) in texts.items():
        for crate in users:
            under.setdefault(crate, set()).add(lid)
    unlicensed = sorted(set(where) - set(under))
    if unlicensed:
        fail(f"no license text for {', '.join(f'{n} {v}' for n, v in unlicensed)}")

    declared[std] = STD[1]
    where[std] = {p: set(t) for p, t in shipped.items()}
    declared[MUSL] = "MIT"
    where[MUSL] = {CLI: {t for t in shipped[CLI] if t.endswith("-linux-musl")}}
    out = [
        "Third-party software in QConvoy distributions",
        "",
        "The license texts follow the list.",
        "",
    ]
    for crate in sorted(where):
        name, version = crate
        license = declared[crate]
        chosen = " AND ".join(sorted(under[crate]))
        if chosen != license:
            license += f", used under {chosen}"
        source = {
            std: f"https://github.com/rust-lang/rust/tree/{version}/library",
            MUSL: MUSL_SOURCE,
        }.get(crate, f"https://crates.io/crates/{name}/{version}")
        out.append(f"{name} {version}")
        ships = f"Ships in: {ships_in(where[crate], shipped)}."
        for line in (f"License: {license}", f"Source: {source}", ships):
            out += textwrap.wrap(
                line,
                WIDTH,
                initial_indent="  ",
                subsequent_indent="  ",
                break_on_hyphens=False,
                break_long_words=False,
            )
        out.append("")
    for (_, text), (lname, users) in sorted(
        texts.items(), key=lambda kv: (kv[1][0], min(kv[1][1]))
    ):
        used = join([f"{n} {v}" for n, v in sorted(users)])
        out += [
            RULE,
            *textwrap.wrap(
                f"{lname}: {used}", WIDTH, break_on_hyphens=False, break_long_words=False
            ),
            RULE,
            "",
            text,
            "",
        ]
    sys.stdout.write("\n".join(out))


main()
