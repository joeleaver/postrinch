#!/usr/bin/env python3
"""Turns the trial's measurements into the tables of docs/ci-selfhosted-trial.md.

    tools/ci-selfhosted/compare.py --out pairs.jsonl
    tools/ci-selfhosted/summarize.py pairs.jsonl [~/actions-runner/trial/data]

Prints Markdown: every paired run, the median times (the first shadow run of
each job counted as cold, the rest as warm), the disagreements, the machine's
load and the probe's `cargo check` time with and without a job running, and
the runner's disk use.
"""
import csv
import json
import os
import sys
from statistics import median, quantiles


def fmt(x):
    return "–" if x is None else f"{x:g}"


def pct(xs, p):
    if len(xs) < 2:
        return xs[0] if xs else None
    return round(quantiles(xs, n=100, method="inclusive")[p - 1], 2)


def pairs_section(pairs):
    out = ["| # | Commit | Event | ci.yml Linux (min) | Shadow (min) | Speed-up | Agree | Warm |",
           "|---|---|---|---|---|---|---|---|"]
    for i, p in enumerate(pairs, 1):
        c, s = p["ci_wall_min"], p["shadow_wall_min"]
        ratio = f"{c / s:.1f}×" if c and s else "–"
        agree = {True: "yes", False: "**no**", None: "not counted"}[p["agree"]]
        warm = "yes" if p.get("warm_ok") else "**no**"
        if p.get("built_libmpv"):
            warm += " (built libmpv)"
        out.append(f"| {i} | [{p['sha']}]({p['shadow_run']}) | {p['event']} | "
                   f"{fmt(c)} | {fmt(s)} | {ratio} | {agree} | {warm} |")
    counted = [p for p in pairs if p["agree"] is not None]
    # Timing: only runs that built through kache and mold, and didn't build
    # the video library on a cache miss.
    timed = [p for p in counted if p.get("warm_ok") and not p.get("built_libmpv")]
    cold, warm = timed[:1], timed[1:]
    out.append("")
    out.append(f"Counted pairs: {len(counted)} of {len(pairs)}; "
               f"agreeing: {sum(p['agree'] for p in counted)}; timed: {len(timed)}.")
    for label, group in (("Cold (first run)", cold), ("Warm", warm)):
        cs = [p["ci_wall_min"] for p in group]
        ss = [p["shadow_wall_min"] for p in group]
        if cs:
            out.append(f"{label}: ci.yml median {median(cs):g} min, "
                       f"shadow median {median(ss):g} min (n={len(group)}).")
    jobs = {}
    for p in warm:
        for side in ("ci_jobs_min", "shadow_jobs_min"):
            for name, m in p[side].items():
                jobs.setdefault(name, []).append(m)
    if jobs:
        out += ["", "| Job (warm runs) | median min | max min | n |", "|---|---|---|---|"]
        for name, ms in sorted(jobs.items()):
            out.append(f"| {name} | {median(ms):g} | {max(ms):g} | {len(ms)} |")
    bad = [p for p in counted if not p["agree"]]
    if bad:
        out += ["", "Disagreements:"]
        for p in bad:
            out.append(f"- {p['sha']}: ci.yml {p['ci_checks']} vs shadow "
                       f"{p['shadow_checks']} ({p['ci_run']}, {p['shadow_run']})")
    return out


def load_section(data):
    busy_load, idle_load, busy_probe, idle_probe = [], [], [], []
    with open(os.path.join(data, "samples.csv")) as f:
        for row in csv.DictReader(f):
            busy = bool(row["job"])
            (busy_load if busy else idle_load).append(float(row["load1"]))
            if row["probe_s"] and row["probe_s"] != "fail":
                (busy_probe if busy else idle_probe).append(float(row["probe_s"]))
    out = ["| While | load1 median | load1 p95 | probe median (s) | probe p95 (s) | probes |",
           "|---|---|---|---|---|---|"]
    for label, lo, pr in (("no job", idle_load, idle_probe), ("a job runs", busy_load, busy_probe)):
        out.append(f"| {label} | {fmt(median(lo) if lo else None)} | {fmt(pct(lo, 95))} | "
                   f"{fmt(round(median(pr), 2) if pr else None)} | {fmt(pct(pr, 95))} | {len(pr)} |")
    return out


def kache_section(data):
    path = os.path.join(data, "kache.csv")
    if not os.path.exists(path):
        return ["No kache records yet."]
    out = ["| Job | kache hits | misses | hit rate |", "|---|---|---|---|"]
    with open(path) as f:
        for row in csv.DictReader(f):
            out.append(f"| {row['job']} | {row['local_hits'] or '–'} | {row['misses'] or '–'} | "
                       f"{row['hit_rate_pct'] or '–'}% |")
    return out


def disk_section(data):
    with open(os.path.join(data, "disk.csv")) as f:
        rows = list(csv.DictReader(f))
    if not rows:
        return ["No disk samples yet."]
    gib = 1 << 30
    last = rows[-1]
    peak = max(int(r["build_bytes"]) for r in rows)
    return [f"Latest ({last['time']}): work dir {int(last['work_bytes']) / gib:.1f} GiB, "
            f"build dir {int(last['build_bytes']) / gib:.1f} GiB (peak {peak / gib:.1f} GiB). "
            "`du` counts blocks the build dir shares with kache's store (XFS reflinks) in full, "
            "so the build dir's own cost is lower."]


def main():
    pairs_path = sys.argv[1]
    data = sys.argv[2] if len(sys.argv) > 2 else os.path.expanduser("~/actions-runner/trial/data")
    with open(pairs_path) as f:
        pairs = [json.loads(line) for line in f if line.strip()]
    sections = [("Paired runs", pairs_section(pairs)), ("Machine load", load_section(data)),
                ("kache per shadow job", kache_section(data)),
                ("Disk", disk_section(data))]
    for title, lines in sections:
        print(f"### {title}\n")
        print("\n".join(lines))
        print()


if __name__ == "__main__":
    main()
