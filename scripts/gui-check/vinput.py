#!/usr/bin/env python3
"""Virtual keyboard and pointer for a wlroots compositor, driven by a FIFO.

    vinput.py CMD_FIFO ACK_FIFO WIDTH HEIGHT

Reads one command per line from CMD_FIFO and writes "ok" or "error ..." to
ACK_FIFO:

    key ctrl+shift+1    modifiers, then the key, as a US keyboard sends them
    type TEXT           each character with the modifiers its level needs
    move X Y            absolute pointer position in output pixels
    down N / up N       pointer button 1, 2 or 3
    hold shift / release  keep modifiers held across other commands

The keyboard carries the full US keymap from libxkbcommon, so a client sees
Shift+P as the keysym P with Shift consumed, as from a real keyboard. Both
devices stay open until the process is killed, so the seat keeps its
keyboard and pointer between commands. Speaks the Wayland wire protocol
directly: no client library is installed for Python.
"""

import array
import ctypes
import os
import select
import socket
import struct
import sys
import time

MODS = {
    "shift": ("Shift", "Shift_L"),
    "ctrl": ("Control", "Control_L"),
    "alt": ("Mod1", "Alt_L"),
    "super": ("Mod4", "Super_L"),
}
BUTTONS = {"1": 0x110, "2": 0x112, "3": 0x111}


class Xkb:
    def __init__(self):
        lib = ctypes.CDLL("libxkbcommon.so.0")
        lib.xkb_context_new.restype = ctypes.c_void_p
        lib.xkb_keymap_new_from_names.restype = ctypes.c_void_p
        lib.xkb_keymap_new_from_names.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int]
        lib.xkb_keymap_get_as_string.restype = ctypes.c_void_p
        lib.xkb_keymap_get_as_string.argtypes = [ctypes.c_void_p, ctypes.c_int]
        for f in ("xkb_keymap_min_keycode", "xkb_keymap_max_keycode"):
            getattr(lib, f).argtypes = [ctypes.c_void_p]
        lib.xkb_keymap_num_levels_for_key.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint]
        lib.xkb_keymap_key_get_syms_by_level.argtypes = [
            ctypes.c_void_p,
            ctypes.c_uint,
            ctypes.c_uint,
            ctypes.c_uint,
            ctypes.POINTER(ctypes.POINTER(ctypes.c_uint32)),
        ]
        lib.xkb_keymap_mod_get_index.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        lib.xkb_keysym_from_name.argtypes = [ctypes.c_char_p, ctypes.c_int]
        lib.xkb_keysym_from_name.restype = ctypes.c_uint32
        lib.xkb_utf32_to_keysym.restype = ctypes.c_uint32
        libc = ctypes.CDLL(None)
        libc.free.argtypes = [ctypes.c_void_p]

        class Names(ctypes.Structure):
            _fields_ = [(n, ctypes.c_char_p) for n in ("rules", "model", "layout", "variant", "options")]

        ctx = lib.xkb_context_new(0)
        names = Names(b"evdev", b"pc105", b"us", b"", b"")
        self.keymap = lib.xkb_keymap_new_from_names(ctx, ctypes.byref(names), 0)
        if not self.keymap:
            sys.exit("vinput: libxkbcommon compiled no US keymap")
        raw = lib.xkb_keymap_get_as_string(self.keymap, 1)
        self.text = ctypes.string_at(raw)
        libc.free(raw)
        self.lib = lib
        self.levels = {}
        for kc in range(lib.xkb_keymap_min_keycode(self.keymap), lib.xkb_keymap_max_keycode(self.keymap) + 1):
            for level in range(lib.xkb_keymap_num_levels_for_key(self.keymap, kc, 0)):
                syms = ctypes.POINTER(ctypes.c_uint32)()
                n = lib.xkb_keymap_key_get_syms_by_level(self.keymap, kc, 0, level, ctypes.byref(syms))
                for i in range(n):
                    self.levels.setdefault(syms[i], (kc, level))

    def mod_mask(self, xkb_name):
        return 1 << self.lib.xkb_keymap_mod_get_index(self.keymap, xkb_name.encode())

    def find(self, name):
        """(evdev code, level) of the keysym named `name` or of one character."""
        sym = self.lib.xkb_keysym_from_name(name.encode(), 0)
        if sym == 0 and len(name) == 1:
            sym = self.lib.xkb_utf32_to_keysym(ord(name))
        if sym not in self.levels:
            raise ValueError(f"no key for {name!r}")
        kc, level = self.levels[sym]
        return kc - 8, level


class Wayland:
    def __init__(self):
        path = os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"])
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(path)
        self.buf = b""

    def request(self, obj, opcode, payload=b"", fd=None):
        msg = struct.pack("<II", obj, ((8 + len(payload)) << 16) | opcode) + payload
        if fd is None:
            self.sock.sendall(msg)
        else:
            self.sock.sendmsg([msg], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [fd]))])

    def events(self, block):
        """Reads what the compositor sent; yields (object, opcode, body)."""
        self.sock.setblocking(block)
        try:
            data = self.sock.recv(65536)
        except BlockingIOError:
            data = None
        if data == b"":
            sys.exit("vinput: the compositor closed the connection")
        if data:
            self.buf += data
        while len(self.buf) >= 8:
            obj, word = struct.unpack_from("<II", self.buf)
            size = word >> 16
            if len(self.buf) < size:
                break
            body, self.buf = self.buf[8:size], self.buf[size:]
            if obj == 1 and word & 0xFFFF == 0:
                sys.exit(f"vinput: protocol error {body!r}")
            yield obj, word & 0xFFFF, body


def string(s):
    b = s.encode() + b"\0"
    return struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)


def now():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


def main():
    cmd_path, ack_path, width, height = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    xkb = Xkb()
    wl = Wayland()
    registry, callback = 2, 3
    wl.request(1, 1, struct.pack("<I", registry))
    wl.request(1, 0, struct.pack("<I", callback))
    found, done = {}, False
    while not done:
        for obj, op, body in wl.events(True):
            if obj == registry and op == 0:
                name, n = struct.unpack_from("<II", body)
                found[body[8 : 8 + n - 1].decode()] = name
            elif obj == callback:
                done = True
    need = ("wl_seat", "zwlr_virtual_pointer_manager_v1", "zwp_virtual_keyboard_manager_v1")
    missing = [i for i in need if i not in found]
    if missing:
        sys.exit(f"vinput: the compositor lacks {', '.join(missing)}")
    seat, pmgr, kmgr, pointer, keyboard = 4, 5, 6, 7, 8
    for iface, oid in zip(need, (seat, pmgr, kmgr)):
        wl.request(registry, 0, struct.pack("<I", found[iface]) + string(iface) + struct.pack("<II", 1, oid))
    wl.request(pmgr, 0, struct.pack("<II", seat, pointer))
    wl.request(kmgr, 0, struct.pack("<II", seat, keyboard))
    fd = os.memfd_create("keymap")
    os.write(fd, xkb.text + b"\0")
    wl.request(keyboard, 0, struct.pack("<II", 1, len(xkb.text) + 1), fd=fd)
    os.close(fd)

    def mods(mask):
        wl.request(keyboard, 2, struct.pack("<IIII", mask, 0, 0, 0))

    def key(code, pressed):
        wl.request(keyboard, 1, struct.pack("<III", now(), code, 1 if pressed else 0))

    def chord(spec):
        parts = spec.split("+")
        held = [MODS[p.lower()] for p in parts[:-1]]
        code, level = xkb.find(parts[-1])
        if level == 1 and ("Shift", "Shift_L") not in held:
            held.append(MODS["shift"])
        mask = 0
        for xname, sym in held:
            key(xkb.find(sym)[0], True)
            mask |= xkb.mod_mask(xname)
            mods(mask)
            time.sleep(0.01)
        key(code, True)
        time.sleep(0.02)
        key(code, False)
        for xname, sym in reversed(held):
            key(xkb.find(sym)[0], False)
            mask &= ~xkb.mod_mask(xname)
            mods(mask)
        time.sleep(0.02)

    held_mods = []

    def hold(spec):
        """Presses the modifiers in `spec` (shift+ctrl) and keeps them held."""
        release()
        mask = 0
        for m in spec.split("+"):
            xname, sym = MODS[m.lower()]
            key(xkb.find(sym)[0], True)
            mask |= xkb.mod_mask(xname)
            held_mods.append(sym)
        mods(mask)

    def release():
        for sym in held_mods:
            key(xkb.find(sym)[0], False)
        held_mods.clear()
        mods(0)

    def button(n, pressed):
        wl.request(pointer, 2, struct.pack("<III", now(), BUTTONS[n], 1 if pressed else 0))
        wl.request(pointer, 4)

    cmd = os.open(cmd_path, os.O_RDWR)
    pending = b""
    print("ready", flush=True)
    while True:
        r, _, _ = select.select([cmd, wl.sock], [], [])
        if wl.sock in r:
            for _ in wl.events(False):
                pass
        if cmd not in r:
            continue
        pending += os.read(cmd, 65536)
        while b"\n" in pending:
            raw, pending = pending.split(b"\n", 1)
            verb, _, arg = raw.decode().partition(" ")
            reply = "ok"
            try:
                if verb == "key":
                    chord(arg)
                elif verb == "type":
                    for ch in arg:
                        chord("space" if ch == " " else ch)
                elif verb == "move":
                    x, y = (int(v) for v in arg.split())
                    wl.request(pointer, 1, struct.pack("<IIIII", now(), x, y, width, height))
                    wl.request(pointer, 4)
                elif verb == "hold":
                    hold(arg)
                elif verb == "release":
                    release()
                elif verb in ("down", "up"):
                    button(arg or "1", verb == "down")
                else:
                    reply = f"error unknown command {verb}"
            except (ValueError, KeyError) as e:
                reply = f"error {e}"
            with open(ack_path, "w", encoding="utf-8") as ack:
                ack.write(reply + "\n")


if __name__ == "__main__":
    main()
