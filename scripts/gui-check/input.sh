#!/usr/bin/env bash
# Real input and screen capture on the display GDK_BACKEND names: xdotool,
# ImageMagick and xclip on X11; vinput.py, grim and wl-clipboard on Wayland.
#   input.sh key ctrl+shift+1     press a chord (xdotool key names)
#   input.sh type TEXT            type literal text
#   input.sh move X Y | down [B] | up [B] | click X Y [B]
#   input.sh hold shift | release   keep modifiers held between actions
#   input.sh shot FILE            screenshot of the whole screen
#   input.sh clip-get | clip-set TEXT
#   input.sh cursor FILE X Y      print an identity of the cursor shape:
#                                 X11 the XFixes image's size, hot spot and
#                                 pixel sum; Wayland the pixels a shot with
#                                 the cursor (FILE) adds near (X, Y)
#   input.sh close TITLE          ask the window titled TITLE to close, as
#                                 a window manager's close button does
set -euo pipefail

x11() { [[ ${GDK_BACKEND:-} == x11 ]]; }

# One command to vinput.py, which answers once the events are sent.
vin() {
    printf '%s\n' "$*" >"$GC_TMP/vin.cmd"
    local reply
    read -r reply <"$GC_TMP/vin.ack"
    [[ $reply == ok ]] || {
        echo "input.sh: $reply" >&2
        exit 1
    }
}

case $1 in
key)
    if x11; then
        xdotool key --delay 40 "$2"
    else
        vin key "$2"
    fi
    ;;
type)
    if x11; then
        xdotool type --delay 20 -- "$2"
    else
        vin type "$2"
    fi
    ;;
move)
    if x11; then
        xdotool mousemove "$2" "$3"
    else
        vin move "$2" "$3"
    fi
    ;;
down | up)
    if x11; then
        xdotool "mouse$1" "${2:-1}"
    else
        vin "$1" "${2:-1}"
    fi
    ;;
hold)
    if x11; then
        xdotool keydown "$2"
    else
        vin hold "$2"
    fi
    ;;
release)
    if x11; then
        xdotool keyup shift ctrl alt
    else
        vin release
    fi
    ;;
click)
    "$0" move "$2" "$3"
    sleep 0.1
    "$0" down "${4:-1}"
    sleep 0.05
    "$0" up "${4:-1}"
    ;;
shot)
    if x11; then
        import -window root "$2"
    else
        grim "$2"
    fi
    ;;
clip-get)
    if x11; then
        timeout 5 xclip -selection clipboard -o
    else
        timeout 5 wl-paste --no-newline
    fi
    ;;
clip-set)
    if x11; then
        # Both fork a process that serves the selection; it must not hold
        # the caller's output open.
        printf '%s' "$2" | xclip -selection clipboard -i >/dev/null 2>&1
    else
        printf '%s' "$2" | wl-copy >/dev/null 2>&1
    fi
    ;;
cursor)
    if x11; then
        python3 - <<'PY'
import ctypes

x = ctypes.CDLL("libX11.so.6")
xf = ctypes.CDLL("libXfixes.so.3")
x.XOpenDisplay.restype = ctypes.c_void_p


class Image(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_short), ("y", ctypes.c_short),
        ("width", ctypes.c_ushort), ("height", ctypes.c_ushort),
        ("xhot", ctypes.c_ushort), ("yhot", ctypes.c_ushort),
        ("serial", ctypes.c_ulong), ("pixels", ctypes.c_void_p),
        ("atom", ctypes.c_ulong), ("name", ctypes.c_char_p),
    ]


xf.XFixesGetCursorImage.restype = ctypes.POINTER(Image)
xf.XFixesGetCursorImage.argtypes = [ctypes.c_void_p]
d = x.XOpenDisplay(None)
img = xf.XFixesGetCursorImage(d).contents
# The pixels are unsigned longs; their sum and the size identify the shape.
n = img.width * img.height
px = ctypes.cast(img.pixels, ctypes.POINTER(ctypes.c_ulong))
print(f"{img.width}x{img.height}+{img.xhot}+{img.yhot}:{sum(px[i] & 0xFFFFFFFF for i in range(n))}")
PY
    else
        grim -c "$2"
        grim "$2.bare.png"
        "$(dirname "$0")/pixels.py" sprite "$2" "$2.bare.png" "$3" "$4" 32 32
    fi
    ;;
close)
    if x11; then
        id=$(xdotool search --onlyvisible --name "^$2\$" | tail -1)
        python3 - "$id" <<'PY'
import ctypes, sys

x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
x.XInternAtom.restype = ctypes.c_ulong
x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
x.XFlush.argtypes = [ctypes.c_void_p]
x.XCloseDisplay.argtypes = [ctypes.c_void_p]


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
        ("pad", ctypes.c_long * 12),
    ]


d = x.XOpenDisplay(None)
ev = ClientMessage()
ev.type = 33
ev.window = int(sys.argv[1])
ev.message_type = x.XInternAtom(d, b"WM_PROTOCOLS", 0)
ev.format = 32
ev.data[0] = x.XInternAtom(d, b"WM_DELETE_WINDOW", 0)
x.XSendEvent(d, ev.window, 0, 0, ctypes.byref(ev))
x.XFlush(d)
x.XCloseDisplay(d)
PY
    else
        swaymsg -q "[title=\"^$2\$\"] kill"
    fi
    ;;
*)
    echo "input.sh: unknown action $1" >&2
    exit 2
    ;;
esac
