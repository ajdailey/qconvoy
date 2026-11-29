#!/usr/bin/env python3
"""AT-SPI reader for the gui-check drivers.

Reads the accessibility tree of the programs on the private session bus and
prints plain lines for the shell drivers. Every subcommand exits 0 when it
found what it was asked for and 1 when it did not. `listen` logs events
until it is killed.
"""

import argparse
import json
import os
import subprocess
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib  # noqa: E402

# A call on an object the program has just destroyed waits out the D-Bus
# timeout; keep it short.
Atspi.set_timeout(2000, 10000)
S = Atspi.StateType
WIN = Atspi.CoordType.WINDOW
TOPLEVEL_ROLES = ("frame", "dialog", "window", "alert", "file chooser")


def apps(name):
    desk = Atspi.get_desktop(0)
    out = []
    for i in range(desk.get_child_count()):
        a = desk.get_child_at_index(i)
        if a is not None and (name is None or a.get_name() == name):
            out.append(a)
    return out


def children(a):
    try:
        n = a.get_child_count()
    except GLib.Error:
        return []
    out = []
    for i in range(n):
        try:
            c = a.get_child_at_index(i)
        except GLib.Error:
            continue
        if c is not None:
            out.append(c)
    return out


def has(a, state):
    try:
        return a.get_state_set().contains(state)
    except GLib.Error:
        return False


def info(a):
    try:
        return a.get_role_name(), a.get_name() or "", a.get_description() or ""
    except GLib.Error:
        return "", "", ""


def walk(a, depth=0, showing=True):
    """Yields (object, depth) under `a`, skipping hidden subtrees."""
    yield a, depth
    for c in children(a):
        if showing and not has(c, S.SHOWING):
            continue
        yield from walk(c, depth + 1, showing)


def toplevels(app):
    return [c for c in children(app) if has(c, S.SHOWING)]


def toplevel_of(a):
    p = a
    while p is not None:
        try:
            parent = p.get_parent()
        except GLib.Error:
            return None
        if parent is None or parent.get_role_name() == "application":
            return p
        p = parent
    return None


def find_all(app_name, name=None, role=None, title=None, contains=False, desc=None):
    out = []
    for app in apps(app_name):
        for top in toplevels(app):
            if title is not None and top.get_name() != title:
                continue
            for a, _ in walk(top):
                r, n, d = info(a)
                if role is not None and r != role:
                    continue
                if desc is not None and d != desc:
                    continue
                if name is not None:
                    if contains and name not in n:
                        continue
                    if not contains and n != name:
                        continue
                out.append(a)
    return out


def find(args):
    found = find_all(args.app, args.name, args.role, args.title, args.contains, args.desc)
    return found[args.index] if len(found) > args.index else None


def extents(a):
    e = a.get_extents(WIN)
    return e.x, e.y, e.width, e.height


def origin(title):
    """Screen position of the toplevel titled `title`."""
    if os.environ.get("GDK_BACKEND") == "x11":
        ids = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--name", "^" + title + "$"],
            capture_output=True,
            text=True,
            check=False,
        ).stdout.split()
        if not ids:
            return 0, 0
        geo = subprocess.run(
            ["xdotool", "getwindowgeometry", "--shell", ids[-1]],
            capture_output=True,
            text=True,
            check=False,
        ).stdout
        vals = dict(line.split("=", 1) for line in geo.split() if "=" in line)
        return int(vals.get("X", 0)), int(vals.get("Y", 0))
    tree = json.loads(
        subprocess.run(
            ["swaymsg", "-t", "get_tree", "-r"], capture_output=True, text=True, check=True
        ).stdout
    )
    stack = [tree]
    while stack:
        n = stack.pop()
        if n.get("name") == title and n.get("pid"):
            return n["rect"]["x"], n["rect"]["y"]
        stack.extend(n.get("nodes", []) + n.get("floating_nodes", []))
    return 0, 0


def text_of(a):
    try:
        t = a.get_text_iface()
    except (GLib.Error, AttributeError):
        t = None
    if t is None:
        return None
    return Atspi.Text.get_text(a, 0, Atspi.Text.get_character_count(a))


def line(a):
    r, n, d = info(a)
    flags = [
        s
        for s, v in (
            ("focusable", S.FOCUSABLE),
            ("focused", S.FOCUSED),
            ("sensitive", S.SENSITIVE),
            ("selected", S.SELECTED),
            ("checked", S.CHECKED),
            ("editable", S.EDITABLE),
        )
        if has(a, v)
    ]
    x, y, w, h = extents(a)
    return f"{r}\t{n}\t{d}\t{','.join(flags)}\t{x},{y},{w},{h}"


def cmd_tree(args):
    for app in apps(args.app):
        print("application", app.get_name())
        for top in toplevels(app):
            if args.title is not None and top.get_name() != args.title:
                continue
            for a, d in walk(top):
                print("  " * d + line(a))
    return 0


def cmd_find(args):
    a = find(args)
    if a is None:
        return 1
    print(line(a))
    return 0


def cmd_point(args):
    """Prints the screen point at fraction (fx, fy) of the object."""
    a = find(args)
    if a is None:
        return 1
    top = toplevel_of(a)
    ox, oy = origin(top.get_name() if top else "")
    x, y, w, h = extents(a)
    print(ox + x + int(w * args.fx) + args.dx, oy + y + int(h * args.fy) + args.dy)
    return 0


def cmd_rect(args):
    """Prints the object's screen rectangle: x y w h."""
    a = find(args)
    if a is None:
        return 1
    top = toplevel_of(a)
    ox, oy = origin(top.get_name() if top else "")
    x, y, w, h = extents(a)
    print(ox + x, oy + y, w, h)
    return 0


def cmd_text(args):
    a = find(args)
    if a is None:
        return 1
    t = text_of(a)
    if t is None:
        return 1
    print(t)
    return 0


def focused(app_name):
    for app in apps(app_name):
        for top in toplevels(app):
            for a, _ in walk(top):
                if has(a, S.FOCUSED):
                    return a
    return None


def cmd_focus(args):
    a = focused(args.app)
    if a is None:
        return 1
    top = toplevel_of(a)
    print(line(a) + "\t" + (top.get_name() if top else ""))
    return 0


def cmd_wait(args):
    end = time.monotonic() + args.timeout
    while time.monotonic() < end:
        a = find(args)
        if args.gone and a is None:
            return 0
        if not args.gone and a is not None:
            if args.sensitive is None or has(a, S.SENSITIVE) == (args.sensitive == "yes"):
                print(line(a))
                return 0
        time.sleep(0.1)
    return 1


def cmd_tops(args):
    for app in apps(args.app):
        for top in toplevels(app):
            print(info(top)[0] + "\t" + top.get_name())
    return 0


def cmd_rows(args):
    """Prints each row of the table or list named `name`: name, description,
    flags, screen rectangle."""
    a = find(args)
    if a is None:
        return 1
    top = toplevel_of(a)
    ox, oy = origin(top.get_name() if top else "")
    for r, _ in walk(a):
        role, name, desc = info(r)
        if role in ("table row", "list item") and r is not a:
            flags = ",".join(
                f for f, st in (("selected", S.SELECTED), ("focused", S.FOCUSED), ("sensitive", S.SENSITIVE))
                if has(r, st)
            )
            x, y, w, h = extents(r)
            print(f"{name}\t{desc}\t{flags}\t{ox + x} {oy + y} {w} {h}")
    return 0


def cmd_controls(args):
    """Prints every focusable object of the toplevel `title`."""
    for app in apps(args.app):
        for top in toplevels(app):
            if args.title is not None and top.get_name() != args.title:
                continue
            for a, _ in walk(top):
                if has(a, S.FOCUSABLE):
                    print(line(a))
    return 0


def cmd_parent(args):
    """Prints the role and name of the found object's parent."""
    a = find(args)
    if a is None:
        return 1
    p = a.get_parent()
    if p is None:
        return 1
    print(info(p)[0] + "\t" + info(p)[1])
    return 0


def cmd_scan(args):
    """Prints where the text in $GC_SCAN appears: toplevel, role and field
    of each object whose name, description or text holds it. The text comes
    from the environment so it never shows on a command line."""
    needle = os.environ.get("GC_SCAN", "")
    if not needle:
        return 2
    for app in apps(args.app):
        for top in toplevels(app):
            for a, _ in walk(top, showing=False):
                r, n, d = info(a)
                t = text_of(a) or ""
                for field, value in (("name", n), ("description", d), ("text", t)):
                    if needle in value:
                        print(f"{top.get_name()}\t{r}\t{field}")
    return 0


FM_XML = """<node><interface name="org.freedesktop.FileManager1">
<method name="ShowFolders"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
<method name="ShowItems"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
<method name="ShowItemProperties"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
</interface></node>"""


def cmd_filemanager(args):
    """Owns org.freedesktop.FileManager1 on the session bus and appends each
    call's URIs to `out`, in place of a file manager."""
    from gi.repository import Gio

    info_ = Gio.DBusNodeInfo.new_for_xml(FM_XML).interfaces[0]

    def call(conn, sender, path, iface, method, params, inv):
        with open(args.out, "a", encoding="utf-8") as f:
            f.write(f"{method} {' '.join(params.unpack()[0])}\n")
        inv.return_value(None)

    def acquired(conn, name):
        conn.register_object("/org/freedesktop/FileManager1", info_, call, None, None)

    Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.FileManager1", 0, acquired, None, None)
    GLib.MainLoop().run()
    return 0


def cmd_listen(args):
    out = open(args.out, "a", buffering=1, encoding="utf-8")  # noqa: SIM115

    def on_event(ev):
        try:
            src = ev.source
            r, n, _ = info(src)
            app = src.get_application()
            an = app.get_name() if app is not None else ""
            # Inserted text is logged by length only: a pasted key passes
            # through a field.
            detail = ev.any_data if isinstance(ev.any_data, (str, int)) else ""
            if ev.type.startswith("object:text-changed") and isinstance(detail, str):
                detail = f"{len(detail)} chars"
            out.write(
                json.dumps(
                    {
                        "t": round(time.time(), 3),
                        "type": ev.type,
                        "app": an,
                        "role": r,
                        "name": n,
                        "detail1": ev.detail1,
                        "data": detail,
                    }
                )
                + "\n"
            )
        except GLib.Error:
            pass

    listener = Atspi.EventListener.new(on_event)
    for t in (
        "object:property-change:accessible-name",
        "object:state-changed:focused",
        "object:text-changed:insert",
        "object:announcement",
        "window:create",
    ):
        listener.register(t)
    Atspi.event_main()
    return 0


def main():
    p = argparse.ArgumentParser(prog="probe.py")
    sub = p.add_subparsers(dest="cmd", required=True)

    def obj(sp):
        sp.add_argument("--app", required=True)
        sp.add_argument("--name")
        sp.add_argument("--role")
        sp.add_argument("--desc")
        sp.add_argument("--title")
        sp.add_argument("--index", type=int, default=0)
        sp.add_argument("--contains", action="store_true")

    for name in ("find", "text", "rows", "parent"):
        obj(sub.add_parser(name))
    sp = sub.add_parser("point")
    obj(sp)
    sp.add_argument("--fx", type=float, default=0.5)
    sp.add_argument("--fy", type=float, default=0.5)
    sp.add_argument("--dx", type=int, default=0)
    sp.add_argument("--dy", type=int, default=0)
    obj(sub.add_parser("rect"))
    sp = sub.add_parser("wait")
    obj(sp)
    sp.add_argument("--timeout", type=float, default=10)
    sp.add_argument("--gone", action="store_true")
    sp.add_argument("--sensitive", choices=("yes", "no"))
    for name in ("tree", "controls", "tops"):
        sp = sub.add_parser(name)
        sp.add_argument("--app")
        sp.add_argument("--title")
    for name in ("focus", "scan"):
        sub.add_parser(name).add_argument("--app")
    sub.add_parser("listen").add_argument("--out", required=True)
    sub.add_parser("filemanager").add_argument("--out", required=True)
    args = p.parse_args()
    return globals()["cmd_" + args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
