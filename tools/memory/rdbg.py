#!/usr/bin/env python3
"""Tiny rinch debug client. rdbg.py HOME PID METHOD [JSON_PARAMS]  (or import: Client(home, pid))."""
import json, socket, struct, sys, os


class Client:
    def __init__(self, home, pid):
        d = json.load(open(os.path.join(home, ".rinch/debug", f"{pid}.json")))
        self.s = socket.create_connection(("127.0.0.1", d["port"]), timeout=60)
        self.id = 0
        self._send({"protocol": "rinch-debug", "version": 1, "token": d["token"]})
        self.hello = self._recv()

    def _send(self, obj):
        b = json.dumps(obj).encode()
        self.s.sendall(struct.pack(">I", len(b)) + b)

    def _recv(self):
        n = struct.unpack(">I", self._exact(4))[0]
        return json.loads(self._exact(n))

    def _exact(self, n):
        buf = b""
        while len(buf) < n:
            c = self.s.recv(n - len(buf))
            if not c:
                raise EOFError
            buf += c
        return buf

    def call(self, method, **params):
        self.id += 1
        self._send({"id": self.id, "method": method, "params": params})
        while True:
            r = self._recv()
            if r.get("id") == self.id:
                return r


if __name__ == "__main__":
    c = Client(sys.argv[1], sys.argv[2])
    params = json.loads(sys.argv[4]) if len(sys.argv) > 4 else {}
    print(json.dumps(c.call(sys.argv[3], **params))[:4000])
