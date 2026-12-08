#!/usr/bin/env python3
"""Turns the trial's measurements into the tables of docs/ci-selfhosted-trial.md.

    tools/ci-selfhosted/compare.py --out pairs.jsonl
    tools/ci-selfhosted/summarize.py pairs.jsonl [~/actions-runner/trial/data] \
        [--since 2026-12-08T22:21:12Z] [--until ...]

Prints Markdown: every paired run, the median times (the first shadow run of
each job counted as cold, the rest as warm), how long jobs waited for a runner
on each side, the disagreements, the machine's load and the probe's `cargo
check` time with and without a job running, the shadow test job's time by
the machine's load during it, and the runners' disk use.

--since and --until (UTC times, as given to compare.py) keep the machine's
samples, jobs and disk use to one phase, for a data folder that holds more
than one. Runs that compare.py marked excluded are left out of the job
tables (their machine samples stay: the load was real).

The data folder can be an earlier phase's (one runner wrote a `job` column
where the runners now write `jobs`).
"""
import argparse
import csv
import json
import os
import sys
from datetime import datetime, timezone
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
        # A killed run's time says nothing about the runner.
        ratio = f"{c / s:.1f}×" if c and s and not p.get("excluded") else "–"
        agree = {True: "yes", False: "**no**", None: "not counted"}[p["agree"]]
        if p.get("excluded"):
            agree = f"excluded: {p['excluded']}"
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
    waits = {}
    for p in counted:
        for side in ("ci_jobs_wait_min", "shadow_jobs_wait_min"):
            for name, m in p.get(side, {}).items():
                waits.setdefault(name, []).append(m)
    if waits:
        out += ["", "| Job: wait for a runner (counted runs) | median min | p90 min | max min | n |",
                "|---|---|---|---|---|"]
        for name, ms in sorted(waits.items()):
            out.append(f"| {name} | {median(ms):g} | {fmt(pct(ms, 90))} | {max(ms):g} | {len(ms)} |")
    bad = [p for p in counted if not p["agree"]]
    if bad:
        out += ["", "Disagreements:"]
        for p in bad:
            out.append(f"- {p['sha']}: ci.yml {p['ci_checks']} vs shadow "
                       f"{p['shadow_checks']} ({p['ci_run']}, {p['shadow_run']})")
    return out


def utc(text):
    """A --since/--until time; one without a zone (or a bare date) is UTC,
    as compare.py reads it."""
    if not text:
        return None
    t = datetime.fromisoformat(text)
    return t if t.tzinfo else t.replace(tzinfo=timezone.utc)


class Window:
    """The phase's time range, and the shadow runs to leave out. A job
    belongs to the phase it started in, even if it ends after --until."""

    def __init__(self, since, until, excluded):
        self.since, self.until = utc(since), utc(until)
        self.excluded = excluded

    def has(self, when):
        if isinstance(when, str):
            when = datetime.fromisoformat(when)
        return ((self.since is None or when >= self.since)
                and (self.until is None or when <= self.until))

    def keeps_job(self, job):
        """A job id is `<run id>/<attempt>/<job>`."""
        return job.split("/", 1)[0] not in self.excluded


def load_section(data, w):
    busy_load, idle_load, busy_probe, idle_probe = [], [], [], []
    with open(os.path.join(data, "samples.csv")) as f:
        for row in csv.DictReader(f):
            if not w.has(row["time"]):
                continue
            busy = bool(row.get("jobs", row.get("job")))
            (busy_load if busy else idle_load).append(float(row["load1"]))
            if row["probe_s"] and row["probe_s"] != "fail":
                (busy_probe if busy else idle_probe).append(float(row["probe_s"]))
    out = ["| While | load1 median | load1 p95 | probe median (s) | probe p95 (s) | probes |",
           "|---|---|---|---|---|---|"]
    for label, lo, pr in (("no job", idle_load, idle_probe), ("a job runs", busy_load, busy_probe)):
        out.append(f"| {label} | {fmt(median(lo) if lo else None)} | {fmt(pct(lo, 95))} | "
                   f"{fmt(round(median(pr), 2) if pr else None)} | {fmt(pct(pr, 95))} | {len(pr)} |")
    return out


def phase_jobs(data, w):
    """The job ids that started inside the window, excluded runs left out."""
    with open(os.path.join(data, "jobs.csv")) as f:
        return {row[2] for row in csv.reader(f)
                if row[1] == "start" and w.has(row[0]) and w.keeps_job(row[2])}


def test_by_load_section(data, w):
    """The shadow test job's own time, by the machine's median load1 while it ran."""
    samples, mine = [], phase_jobs(data, w)
    with open(os.path.join(data, "samples.csv")) as f:
        for row in csv.DictReader(f):
            samples.append((datetime.fromisoformat(row["time"]), float(row["load1"])))
    starts, runs = {}, []
    with open(os.path.join(data, "jobs.csv")) as f:
        for row in csv.reader(f):
            when, kind, job = datetime.fromisoformat(row[0]), row[1], row[2]
            if not job.endswith("/test") or job not in mine:
                continue
            if kind == "start":
                starts[job] = when
            elif job in starts:
                a = starts.pop(job)
                loads = [load for t, load in samples if a <= t <= when]
                if loads:
                    runs.append((median(loads), (when - a).total_seconds() / 60))
    out = ["| Machine load1 during the job | jobs | median min | fastest min |", "|---|---|---|---|"]
    for lo, hi in ((0, 20), (20, 50), (50, 90), (90, None)):
        ms = [m for load, m in runs if load >= lo and (hi is None or load < hi)]
        label = f"{lo}–{hi}" if hi else f"{lo}+"
        out.append(f"| {label} | {len(ms)} | {fmt(round(median(ms), 1) if ms else None)} | "
                   f"{fmt(round(min(ms), 1) if ms else None)} |")
    out.append("")
    out.append("Includes test jobs that failed or were cancelled early (but not excluded "
               "runs); the per-job table above counts only paired, warm runs.")
    return out


def kache_section(data, w):
    path = os.path.join(data, "kache.csv")
    if not os.path.exists(path):
        return ["No kache records yet."]
    # kache.csv has no time: a row belongs to the phase if its job started in it.
    mine = phase_jobs(data, w)
    out = ["| Job | kache hits | misses | hit rate |", "|---|---|---|---|"]
    with open(path) as f:
        for row in csv.DictReader(f):
            if row["job"] not in mine:
                continue
            out.append(f"| {row['job']} | {row['local_hits'] or '–'} | {row['misses'] or '–'} | "
                       f"{row['hit_rate_pct'] or '–'}% |")
    return out


def disk_section(data, w):
    # The logger leaves build_bytes empty when it could not find the build
    # dir root (logger.sh); those rows have no build dir sample to show.
    with open(os.path.join(data, "disk.csv")) as f:
        all_rows = [r for r in csv.DictReader(f) if w.has(r["time"])]
    rows = [r for r in all_rows if r["build_bytes"]]
    skipped = len(all_rows) - len(rows)
    note = (f" {skipped} sample(s) had no build dir root and are left out."
            if skipped else "")
    if not rows:
        return ["No disk samples yet." if not all_rows else f"No build dir samples.{note}"]
    gib = 1 << 30
    last = rows[-1]
    peak = max(int(r["build_bytes"]) for r in rows)
    return [f"Latest ({last['time']}): work dir {int(last['work_bytes']) / gib:.1f} GiB, "
            f"build dir {int(last['build_bytes']) / gib:.1f} GiB (peak {peak / gib:.1f} GiB). "
            "`du` counts blocks the build dir shares with kache's store (XFS reflinks) in full, "
            f"so the build dir's own cost is lower.{note}"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("pairs")
    ap.add_argument("data", nargs="?", default=os.path.expanduser("~/actions-runner/trial/data"))
    ap.add_argument("--since", help="start of the phase (UTC time)")
    ap.add_argument("--until", help="end of the phase (UTC time)")
    a = ap.parse_args()
    with open(a.pairs) as f:
        pairs = [json.loads(line) for line in f if line.strip()]
    excluded = {p["shadow_run"].rsplit("/", 1)[1] for p in pairs if p.get("excluded")}
    w, data = Window(a.since, a.until, excluded), a.data
    sections = [("Paired runs", pairs_section(pairs)), ("Machine load", load_section(data, w)),
                ("Shadow test job by machine load", test_by_load_section(data, w)),
                ("kache per shadow job", kache_section(data, w)),
                ("Disk", disk_section(data, w))]
    for title, lines in sections:
        print(f"### {title}\n")
        print("\n".join(lines))
        print()


if __name__ == "__main__":
    main()
