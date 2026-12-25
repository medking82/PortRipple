#!/usr/bin/python3
"""ssh over a network that can break. It runs the real server for the share `s`.

A test controls it with files beside this one. While `down` exists, there is no
connection, and its text says why. `answer` and `request` name a direction. They
hold `cut N`, `hold N` or `end N`: after N bytes of a session that way, the
connection breaks once, it stands still until the file is gone, or the server
ends by itself. With `old` the server does not know how to read a part of a file,
like those before 0.3.6."""
import os, subprocess, threading, time

root = os.path.dirname(os.path.abspath(__file__))


def note(name, text):
    with open(f"{root}/{name}", "ab", buffering=0) as file:
        file.write(text)


def read(name):
    try:
        with open(f"{root}/{name}", "rb") as file:
            return file.read()
    except FileNotFoundError:
        return b""


def lost(text):
    os.write(2, text)
    os._exit(255)


def room(way, count):
    """How many bytes may follow the first `count`."""
    while rule := read(way).split():
        if count < int(rule[1]):
            return int(rule[1]) - count
        if rule[0] == b"cut":
            os.remove(f"{root}/{way}")
            lost(b"Connection reset by 10.0.0.5 port 22\n")
        if rule[0] == b"end":
            os._exit(0)
        time.sleep(0.01)
    return 65536


def pump(way, source, sink):
    count = 0
    while data := os.read(source, 65536):
        if way == "request" and count < 65536:
            note("requests", data)
            if os.path.exists(f"{root}/old"):
                data = data.replace(b'"Read"', b'"Reap"')
        while data:
            n = os.write(sink, data[: room(way, count)])
            data = data[n:]
            count += n
    os.close(sink)


# Like ssh, it ends when nobody reads any more.
threading.excepthook = lambda _: os._exit(255)
note("calls", b"x")
if down := read("down"):
    lost(down)
server = subprocess.Popen(
    [os.environ["PROGRAM"], "serve", root + "/.portripple", "s"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
)
ways = [
    ("request", 0, server.stdin.fileno()),
    ("answer", server.stdout.fileno(), 1),
    ("error", server.stderr.fileno(), 2),
]
threads = [threading.Thread(target=pump, args=way, daemon=True) for way in ways]
for thread in threads:
    thread.start()
for thread in threads[1:]:
    thread.join()
os._exit(server.wait())
