#!/usr/bin/env python3
"""Prints an account invite (OFSCP §4.1.1) from a fresh re-ofscp provider.

re-ofscp has no open registration: accounts come from admins and invites
(its docs/decisions/0004). tools/ofscp-interop.sh runs this against the
provider it started, which has no admin yet, to get the invite the interop
test registers with. It goes the way the admin console does
(docs/decisions/0005): the first owner, made with the setup token; its
sign-in, whose session may only enroll TOTP; TOTP enrolled and confirmed
with a code made here (RFC 6238: HMAC-SHA1, 6 digits, 30 s); then the
invite.

The provider runs with ADMIN_LOOPBACK_HTTP=true on a localhost DOMAIN, so
plain http from `http://{DOMAIN}` is accepted. Its session cookie is marked
Secure, which a client keeps only from https, so it is read from
`Set-Cookie` and sent back by hand.

Usage: re-ofscp-invite.py <plain http address> <DOMAIN> <ADMIN_SETUP_TOKEN>
"""

import base64
import hashlib
import hmac
import http.client
import json
import secrets
import struct
import sys
import time

COOKIE = "__Secure-re-ofscp-admin"


def totp(secret_b32: str, at: float) -> str:
    """The RFC 6238 code for `at`, as re-ofscp's admin/totp.rs makes it."""
    padded = secret_b32.upper() + "=" * (-len(secret_b32) % 8)
    key = base64.b32decode(padded)
    mac = hmac.new(key, struct.pack(">Q", int(at) // 30), hashlib.sha1).digest()
    offset = mac[-1] & 0x0F
    code = struct.unpack(">I", mac[offset : offset + 4])[0] & 0x7FFFFFFF
    return f"{code % 1_000_000:06d}"


class Admin:
    def __init__(self, address: str, domain: str):
        host, port = address.rsplit(":", 1)
        self.connection = http.client.HTTPConnection(host, int(port), timeout=30)
        self.origin = f"http://{domain}"
        self.cookie = None
        self.csrf = None

    def post(self, path: str, body: dict) -> dict:
        headers = {"content-type": "application/json", "origin": self.origin}
        if self.cookie:
            headers["cookie"] = f"{COOKIE}={self.cookie}"
        if self.csrf:
            headers["x-csrf-token"] = self.csrf
        self.connection.request("POST", path, json.dumps(body), headers)
        reply = self.connection.getresponse()
        text = reply.read().decode()
        if reply.status // 100 != 2:
            sys.exit(f"POST {path}: {reply.status} {text}")
        for value in reply.headers.get_all("set-cookie") or []:
            name, _, rest = value.partition("=")
            if name == COOKIE:
                self.cookie = rest.split(";", 1)[0]
        return json.loads(text) if text else {}


def main() -> None:
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    address, domain, setup_token = sys.argv[1:]
    admin = Admin(address, domain)
    owner = {"username": "interop-owner", "password": secrets.token_urlsafe(24)}
    admin.post("/api/admin/setup", {"setupToken": setup_token, **owner})
    # Without TOTP, a sign-in opens a session that may only enroll it.
    session = admin.post("/api/admin/login", owner)
    admin.csrf = session["csrfToken"]
    enrolled = admin.post("/api/admin/totp/enroll", {})
    admin.post("/api/admin/totp/confirm", {"code": totp(enrolled["secret"], time.time())})
    invite = admin.post("/api/admin/invites", {})
    print(invite["token"])


if __name__ == "__main__":
    main()
