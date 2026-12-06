#!/usr/bin/env python3
"""VNC server (RFB 3.8, VNC auth, raw encoding) for a Wayland session of the Linux test VM.

Ubuntu's gnome-remote-desktop has no VNC (RDP only) and krfb on Plasma Wayland needs a
portal dialog accepted at the screen, so the test VM serves its Wayland sessions with this:

- frames: the compositor's own screenshot of the whole session (GNOME Shell's Screenshot
  D-Bus API, callable by the owner of the org.gnome.Screenshot name; Plasma: spectacle),
  taken for each FramebufferUpdateRequest (vncdotool asks only when it captures);
- input: two uinput devices, an absolute pointer (like QEMU's USB tablet) and a keyboard,
  which every compositor reads through libinput like real hardware.

Started by /usr/local/bin/vm-vnc in the session (scripts/sh/linux-vm.sh). Port 5900, the
password from ~/.vnc/plain. One client at a time is enough for vncdotool.
"""
import fcntl
import os
import socket
import struct
import subprocess
import sys
import threading
import time

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, Gio, GLib  # noqa: E402

PORT = 5900
SHOT = f"/dev/shm/vm-vnc-{os.getuid()}.png"
KDE = "KDE" in os.environ.get("XDG_CURRENT_DESKTOP", "")
LOCK = threading.Lock()


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


# ---- frames ---------------------------------------------------------------------------

BUS = None


def grab():
    """The session's screen as (w, h, RGBX bytes)."""
    global BUS
    # A failed grab must not serve the last frame again: spectacle exits 0 without a file
    # when KWin does not answer its screenshot request.
    if os.path.exists(SHOT):
        os.unlink(SHOT)
    if KDE:
        subprocess.run(["spectacle", "-b", "-n", "-f", "-o", SHOT], check=True, timeout=30,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        if BUS is None:
            BUS = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            # GNOME Shell answers Screenshot only to the owners of a few names.
            BUS.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                          "RequestName", GLib.Variant("(su)", ("org.gnome.Screenshot", 4)),
                          GLib.VariantType("(u)"), 0, 5000, None)
        BUS.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot",
                      "org.gnome.Shell.Screenshot", "Screenshot",
                      GLib.Variant("(bbs)", (False, False, SHOT)), GLib.VariantType("(bs)"), 0, 20000, None)
    if not os.path.exists(SHOT):
        raise RuntimeError("the compositor gave no screenshot")
    pb = GdkPixbuf.Pixbuf.new_from_file(SHOT)
    if not pb.get_has_alpha():
        pb = pb.add_alpha(False, 0, 0, 0)
    w, h, stride = pb.get_width(), pb.get_height(), pb.get_rowstride()
    data = pb.read_pixel_bytes().get_data()
    if stride != w * 4:
        data = b"".join(data[y * stride:y * stride + w * 4] for y in range(h))
    return w, h, bytes(data)


# ---- input ----------------------------------------------------------------------------

UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_RELBIT, UI_SET_ABSBIT = 0x40045564, 0x40045565, 0x40045566, 0x40045567
UI_DEV_CREATE = 0x5501
EV_SYN, EV_KEY, EV_REL, EV_ABS = 0, 1, 2, 3
BTN = {1: 0x110, 2: 0x112, 4: 0x111}  # RFB mask bit -> BTN_LEFT / BTN_MIDDLE / BTN_RIGHT
ABS_MAX = 32767


def uinput(name, keys, absolute):
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    fcntl.ioctl(fd, UI_SET_EVBIT, EV_KEY)
    for k in keys:
        fcntl.ioctl(fd, UI_SET_KEYBIT, k)
    absmax = [0] * 64
    if absolute:
        fcntl.ioctl(fd, UI_SET_EVBIT, EV_ABS)
        fcntl.ioctl(fd, UI_SET_ABSBIT, 0)
        fcntl.ioctl(fd, UI_SET_ABSBIT, 1)
        fcntl.ioctl(fd, UI_SET_EVBIT, EV_REL)
        fcntl.ioctl(fd, UI_SET_RELBIT, 8)  # REL_WHEEL
        absmax[0] = absmax[1] = ABS_MAX
    # struct uinput_user_dev: name[80], input_id (4 x u16), ff_effects_max, abs max/min/fuzz/flat[64]
    dev = struct.pack("80sHHHHi", name.encode(), 3, 0x1234, 0x5678, 1, 0)
    dev += struct.pack("64i", *absmax) + struct.pack("64i", *[0] * 64) * 3
    os.write(fd, dev)
    fcntl.ioctl(fd, UI_DEV_CREATE)
    return fd


def emit(fd, events):
    os.write(fd, b"".join(struct.pack("llHHi", 0, 0, t, c, v) for t, c, v in events + [(EV_SYN, 0, 0)]))


# X keysym -> (evdev code, shift)
KEYS = {0x20: (57, 0), 0xFF08: (14, 0), 0xFF09: (15, 0), 0xFF0D: (28, 0), 0xFF1B: (1, 0), 0xFFFF: (111, 0),
        0xFF50: (102, 0), 0xFF51: (105, 0), 0xFF52: (103, 0), 0xFF53: (106, 0), 0xFF54: (108, 0),
        0xFF55: (104, 0), 0xFF56: (109, 0), 0xFF57: (107, 0), 0xFFE1: (42, 0), 0xFFE2: (54, 0),
        0xFFE3: (29, 0), 0xFFE4: (97, 0), 0xFFE9: (56, 0), 0xFFEA: (100, 0), 0xFFE7: (125, 0),
        0xFFEB: (125, 0), 0xFFC8: (87, 0), 0xFFC9: (88, 0)}
for i in range(10):
    KEYS[0xFFBE + i] = (59 + i, 0)  # F1..F10
for ch, code in zip("qwertyuiop", range(16, 26)):
    KEYS[ord(ch)] = (code, 0)
for ch, code in zip("asdfghjkl", range(30, 39)):
    KEYS[ord(ch)] = (code, 0)
for ch, code in zip("zxcvbnm", range(44, 51)):
    KEYS[ord(ch)] = (code, 0)
for ch in "abcdefghijklmnopqrstuvwxyz":
    KEYS[ord(ch.upper())] = (KEYS[ord(ch)][0], 1)
for ch, code in zip("1234567890", range(2, 12)):
    KEYS[ord(ch)] = (code, 0)
for plain, shifted, code in [("-", "_", 12), ("=", "+", 13), ("[", "{", 26), ("]", "}", 27), (";", ":", 39),
                             ("'", '"', 40), ("`", "~", 41), ("\\", "|", 43), (",", "<", 51), (".", ">", 52),
                             ("/", "?", 53)]:
    KEYS[ord(plain)], KEYS[ord(shifted)] = (code, 0), (code, 1)
for shifted, code in zip("!@#$%^&*()", range(2, 12)):
    KEYS[ord(shifted)] = (code, 1)

POINTER = uinput("vm-vnc pointer", list(BTN.values()), True)
KEYBOARD = uinput("vm-vnc keyboard", range(1, 249), False)


# ---- RFB ------------------------------------------------------------------------------

def recv(c, n):
    b = b""
    while len(b) < n:
        part = c.recv(n - len(b))
        if not part:
            raise ConnectionError("client closed")
        b += part
    return b


def des_response(challenge, password):
    from cryptography.hazmat.backends import default_backend
    from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
    # VNC's DES key: the password's first 8 bytes, each byte's bits reversed.
    key = bytes(int(f"{b:08b}"[::-1], 2) for b in password.encode()[:8].ljust(8, b"\0"))
    enc = Cipher(algorithms.TripleDES(key * 3), modes.ECB(), default_backend()).encryptor()
    return enc.update(challenge) + enc.finalize()


def serve(c, password):
    c.sendall(b"RFB 003.008\n")
    recv(c, 12)
    c.sendall(b"\x01\x02")  # one security type: VNC authentication
    if recv(c, 1) != b"\x02":
        return
    challenge = os.urandom(16)
    c.sendall(challenge)
    if recv(c, 16) != des_response(challenge, password):
        c.sendall(struct.pack(">I", 1) + struct.pack(">I", 21) + b"authentication failed")
        return
    c.sendall(struct.pack(">I", 0))
    recv(c, 1)  # ClientInit (shared flag)
    with LOCK:
        w, h, first = grab()
    # The ServerInit grab answers a request that comes at once, with no input in between
    # (`vncdo capture`): one screenshot per capture instead of two.
    fresh = time.monotonic()
    # RGB32 as vncdotool names it: 32 bpp, depth 24, little endian, true colour, R0 G8 B16.
    pf = struct.pack(">BBBBHHHBBBxxx", 32, 24, 0, 1, 255, 255, 255, 0, 8, 16)
    name = b"vm-session"
    c.sendall(struct.pack(">HH", w, h) + pf + struct.pack(">I", len(name)) + name)
    buttons = 0
    while True:
        t = recv(c, 1)[0]
        if t == 0:
            recv(c, 19)
        elif t == 2:
            _, n = struct.unpack(">BH", recv(c, 3))
            recv(c, 4 * n)
        elif t == 3:
            recv(c, 9)
            if first is not None and time.monotonic() - fresh < 1.0:
                fw, fh, data = w, h, first
            else:
                with LOCK:
                    fw, fh, data = grab()
            first = None
            c.sendall(struct.pack(">BxH", 0, 1) + struct.pack(">HHHHi", 0, 0, fw, fh, 0) + data)
        elif t == 4:
            first = None
            down, key = struct.unpack(">BxxI", recv(c, 7))
            code, shift = KEYS.get(key, (None, 0))
            if code is None:
                log("unmapped keysym", hex(key))
                continue
            ev = []
            if shift and down:
                ev.append((EV_KEY, 42, 1))
            ev.append((EV_KEY, code, 1 if down else 0))
            if shift and not down:
                ev.append((EV_KEY, 42, 0))
            with LOCK:
                emit(KEYBOARD, ev)
        elif t == 5:
            first = None
            mask, x, y = struct.unpack(">BHH", recv(c, 5))
            ev = [(EV_ABS, 0, x * ABS_MAX // max(w - 1, 1)), (EV_ABS, 1, y * ABS_MAX // max(h - 1, 1))]
            for bit, code in BTN.items():
                if (mask ^ buttons) & bit:
                    ev.append((EV_KEY, code, 1 if mask & bit else 0))
            for bit, step in ((8, 1), (16, -1)):  # wheel up / down
                if mask & bit and not buttons & bit:
                    ev.append((EV_REL, 8, step))
            buttons = mask
            with LOCK:
                emit(POINTER, ev)
        elif t == 6:
            recv(c, 3)
            (n,) = struct.unpack(">I", recv(c, 4))
            recv(c, n)
        else:
            log("unknown message", t)
            return


def main():
    password = open(os.path.expanduser("~/.vnc/plain")).read().strip()
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("0.0.0.0", PORT))
    s.listen(4)
    log("listening on", PORT, "kde" if KDE else "gnome")

    def client(c, addr):
        try:
            c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            serve(c, password)
        except Exception as e:  # a client gone mid-message, a failed grab: log, keep serving
            log("client", addr, type(e).__name__, e)
        finally:
            c.close()

    while True:
        c, addr = s.accept()
        threading.Thread(target=client, args=(c, addr), daemon=True).start()


if __name__ == "__main__":
    sys.exit(main())
