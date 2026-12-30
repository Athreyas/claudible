#!/usr/bin/env python3
"""An open Claude Code session: starts it, asks each time the file <go> appears, quits when <go>.quit does."""
import os, pty, select, sys, time, struct, fcntl, termios
go, out = sys.argv[1:3]
pid, fd = pty.fork()
if pid == 0: os.execvp("claude", ["claude"])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
f = open(out, "wb")
def pump(s):
    end = time.time() + s
    while time.time() < end:
        if select.select([fd], [], [], .1)[0]:
            try: f.write(os.read(fd, 65536)); f.flush()
            except OSError: sys.exit("claude ended")
pump(5); open(go + ".ready", "w").close()
while not os.path.exists(go + ".quit"):
    if os.path.exists(go):
        os.remove(go); os.write(fd, b"Say hello"); pump(1); os.write(fd, b"\r")
    pump(.5)
os.write(fd, b"\x03"); pump(.3); os.write(fd, b"\x03"); pump(2)
