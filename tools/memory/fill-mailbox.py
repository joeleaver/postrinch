#!/usr/bin/env python3
"""Fill a test IMAP server's mailbox with synthetic mail, over IMAPS APPEND.

  fill-mailbox.py PORT CA_PEM COUNT [START]

For the sync measurements of docs/memory.md, against the server
tools/memory/sync-server.sh starts (user load@example.org, password
load-pass, on 127.0.0.1:PORT, its certificate signed by CA_PEM).

Message i (from START, default 0) is the same every time: Message-ID
<load-i@synthetic>, seeded by i. The mix: 87% text and HTML of 2-30 KB,
10% HTML with 1-4 inline pictures of 50-600 KB, 3% with 1-2 attachments of
1-5 MB. Every fifth message replies to one of the 200 before it. 70% are
read. COUNT messages from START append the next ones for an incremental sync.
"""
import imaplib, random, ssl, sys, time
from datetime import datetime, timedelta, timezone
from email.message import EmailMessage
from email.utils import format_datetime

port, ca, count = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
start = int(sys.argv[4]) if len(sys.argv) > 4 else 0
imap = imaplib.IMAP4_SSL("127.0.0.1", port, ssl_context=ssl.create_default_context(cafile=ca))
imap.login("load@example.org", "load-pass")
WORDS = ("alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike "
         "november oscar papa quebec romeo sierra tango uniform victor whiskey xray yankee zulu "
         "invoice meeting project report schedule budget travel review release design").split()
BASE = datetime(2026, 1, 1, tzinfo=timezone.utc)


def text(rng, n):
    return " ".join(rng.choice(WORDS) for _ in range(n // 6))


def message(i):
    rng = random.Random(i)
    msg = EmailMessage()
    msg["From"] = f"Sender {i % 97} <sender{i % 97}@example.com>"
    msg["To"] = "Load <load@example.org>"
    msg["Subject"] = f"{rng.choice(WORDS).title()} {rng.choice(WORDS)} #{i}"
    msg["Message-ID"] = f"<load-{i}@synthetic>"
    when = BASE + timedelta(minutes=37 * i)
    msg["Date"] = format_datetime(when)
    if i % 5 == 0 and i > 10:
        parent = rng.randrange(max(0, i - 200), i)
        msg["In-Reply-To"] = msg["References"] = f"<load-{parent}@synthetic>"
    kind = rng.random()
    body = text(rng, rng.randint(2_000, 30_000))
    msg.set_content(body)
    if kind < 0.87:
        msg.add_alternative(f"<html><body><p>{body}</p></body></html>", subtype="html")
    elif kind < 0.97:
        pics = rng.randint(1, 4)
        html = "".join(f'<p>{body[:500]}</p><img src="cid:pic{k}-{i}@s">' for k in range(pics))
        msg.add_alternative(f"<html><body>{html}</body></html>", subtype="html")
        for k in range(pics):
            msg.get_payload()[1].add_related(
                rng.randbytes(rng.randint(50_000, 600_000)), maintype="image", subtype="png",
                cid=f"<pic{k}-{i}@s>")
    else:
        for k in range(rng.randint(1, 2)):
            msg.add_attachment(rng.randbytes(rng.randint(1_000_000, 5_000_000)),
                               maintype="application", subtype="octet-stream",
                               filename=f"file{k}-{i}.bin")
    flags = "(\\Seen)" if rng.random() < 0.7 else "()"
    return flags, imaplib.Time2Internaldate(when), msg.as_bytes()


t0 = time.time()
for i in range(start, start + count):
    typ, _ = imap.append("INBOX", *message(i))
    if typ != "OK":
        sys.exit(f"append {i}: {typ}")
    if (i - start + 1) % 500 == 0:
        print(f"{i - start + 1} appended, {time.time() - t0:.0f} s", flush=True)
imap.logout()
print(f"{count} appended in {time.time() - t0:.0f} s")
