"""End-to-end smoke test: run the real terminal app in a pseudo-terminal.

It opens the app on a throwaway HOME with a small folder to scan, visits every
page (1 to 9), then asks to quit with `q` and checks the exit code. A second
run closes the terminal under the app and checks that it ends by itself (it
once spun on the dead terminal and ignored SIGTERM). Standard library only. Usage: python3 -I scripts/smoke_pty.py target/debug/maccleanup
"""

import fcntl
import os
import pty
import select
import shutil
import struct
import sys
import tempfile
import termios
import time

BIN = sys.argv[1]
ROWS, COLS = 40, 140


def read_for(fd, seconds):
    """Everything the app writes during `seconds`."""
    out = b""
    end = time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], 0.1)
        if ready:
            try:
                data = os.read(fd, 65536)
            except OSError:
                break
            if not data:
                break
            out += data
    return out


def spawn(home, root):
    """The app in a pseudo-terminal: (pid, master fd)."""
    env = dict(os.environ, HOME=home, TERM="xterm-256color")
    pid, fd = pty.fork()
    if pid == 0:
        os.execve(
            BIN,
            [BIN, "--holding-dir", os.path.join(home, "hold"), "--no-animation", root],
            env,
        )
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
    return pid, fd


def ends_when_the_terminal_closes(home, root):
    pid, fd = spawn(home, root)
    read_for(fd, 3)
    os.close(fd)  # the terminal window is gone
    for _ in range(50):
        done, _ = os.waitpid(pid, os.WNOHANG)
        if done:
            return
        time.sleep(0.1)
    os.kill(pid, 9)
    os.waitpid(pid, 0)
    sys.exit("the app kept running after its terminal closed")


def main():
    home = tempfile.mkdtemp(prefix="maccleanup-smoke-")
    try:
        root = os.path.join(home, "scan")
        os.makedirs(os.path.join(root, "dir"))
        with open(os.path.join(root, "dir", "a.bin"), "wb") as f:
            f.write(b"x" * 100_000)
        pid, fd = spawn(home, root)
        seen = read_for(fd, 4)
        if b"Explorer" not in seen:
            sys.exit("the sidebar never appeared:\n" + seen.decode("utf8", "replace")[-600:])
        for page in "1234567890":
            os.write(fd, page.encode())
            seen += read_for(fd, 1.0)
        os.write(fd, b"1")
        read_for(fd, 0.5)
        os.write(fd, b"q")
        status = None
        for _ in range(100):
            done, status = os.waitpid(pid, os.WNOHANG)
            if done:
                break
            read_for(fd, 0.1)
        else:
            os.kill(pid, 9)
            sys.exit("q did not end the app")
        if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
            sys.exit(f"the app exited with status {status}")
        ends_when_the_terminal_closes(home, root)
        print("SMOKE OK")
    finally:
        shutil.rmtree(home, ignore_errors=True)


main()
