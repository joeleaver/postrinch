#!/usr/bin/env python3
"""Sum up runs of tools/memory/run.sh, one line each, in MB:

    tools/memory/summary.py OUT...

footprint (fp) is RssAnon + VmSwap. hwm: VmHWM, the most RSS ever held,
mapped files included. startup: the highest footprint in the first settle
phase; settled: its mean over that phase's last 40 s; ticks: the highest
footprint from 40 s on in that phase, when only the half-minute notices
check runs; open: the highest footprint while mail opens; after:
the mean footprint of the last settle phase.
"""
import json
import statistics as st
import sys

for out in sys.argv[1:]:
    s = [json.loads(line) for line in open(f"{out}/samples.jsonl") if "RssAnon" in line]
    def fp(x):
        return (x["RssAnon"] + x.get("VmSwap", 0)) / 1024
    phases = []
    for x in s:
        if not phases or phases[-1][0] != x["phase"]:
            phases.append((x["phase"], []))
        phases[-1][1].append(x)
    settles = [xs for p, xs in phases if p.startswith("settle")]
    first, last = settles[0], settles[-1]
    tail = [x for x in first if x["t"] > first[-1]["t"] - 40]
    ticks = [fp(x) for x in first if x["t"] >= 40]
    opened = [x for p, xs in phases if p.startswith("open") for x in xs]
    print(
        f"{out.rstrip('/').split('/')[-1]:12} hwm {s[-1]['VmHWM'] / 1024:5.0f}"
        f"  startup {max(map(fp, first)):5.0f}  settled {st.mean(map(fp, tail)):5.0f}"
        f"  ticks {max(ticks) if ticks else 0:5.0f}"
        f"  open {max(map(fp, opened)) if opened else 0:5.0f}"
        f"  after {st.mean(map(fp, last)) if len(settles) > 1 else 0:5.0f}"
        f"  threads {s[-1]['Threads']}"
    )
