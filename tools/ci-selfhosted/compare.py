#!/usr/bin/env python3
"""Pairs the shadow workflow's runs with ci.yml's on the same commits.

    tools/ci-selfhosted/compare.py [--since 2026-12-02] [--until 2026-12-08T19:14:00Z] [--out pairs.jsonl]

--since takes a date or a UTC time (2026-12-04T03:00:00Z), to start a phase of
the trial at the moment its runner setup changed; --until (same forms) ends
it, for a phase that is over.

For every shadow run (shadow-selfhosted.yml) it finds ci.yml's run for the same
head commit and event, and writes one JSON line: the wall time of each side's Linux
jobs (from the run's creation to its last Linux job's end, so queueing
counts), each job's own time, how long each job took to start (from the
run's creation to the job's start: the wait for a runner, plus the jobs it
`needs:`, so ci.yml's `video` start includes its `libmpv` job; `test`
needs nothing on either side), and both sides' conclusions per check. Windows
and macOS jobs are left out: the shadow has no counterpart for them.

`warm_ok` says the shadow's warm-setup check passed (kache, mold, shared build
dir); `built_libmpv` that it built the video library on a cache miss. Only
warm runs without that build count toward the timing.

`agree` compares like with like: test, greenmail and video (with the libmpv
Linux build folded into video, as the shadow does). A run still in progress
or cancelled on either side, or whose jobs GitHub won't list (`unreadable`),
is listed but not counted. So is a shadow run named in excluded-runs.txt
(beside this script): its row carries the reason as `excluded`.
"""
import argparse
import json
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path

REPO = "joeleaver/postrinch"

# ci.yml's Linux job names -> the check they belong to.
CI_JOBS = {
    "test (ubuntu-latest)": "test",
    "greenmail smoke test": "greenmail",
    "libmpv / linux": "video",
    "video (ubuntu-latest)": "video",
}
SHADOW_JOBS = {
    "test (self-hosted)": "test",
    "greenmail smoke test (self-hosted)": "greenmail",
    "video (self-hosted)": "video",
}
CHECKS = ("test", "greenmail", "video")
EXCLUDED_FILE = Path(__file__).with_name("excluded-runs.txt")


def excluded_runs(path=EXCLUDED_FILE):
    """Shadow run id -> why it's left out, from lines `<run id> <reason>`,
    separated by a space (blank lines and # comments skipped). A line without a reason is an
    error: every exclusion has to say why."""
    out = {}
    for n, line in enumerate(path.read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        run_id, _, reason = line.partition(" ")
        if not run_id.isdigit() or not reason.strip():
            sys.exit(f"compare: {path.name}:{n}: expected '<run id> <reason>'")
        out[int(run_id)] = reason.strip()
    return out


def gh(path, tries=4):
    """GET a paginated API path. GitHub's API answers the odd 5xx under load;
    a failed call is retried after 2, 4 and 8 s before the error stands."""
    for attempt in range(tries):
        r = subprocess.run(["gh", "api", "--paginate", "--slurp", path],
                           capture_output=True, text=True, stdin=subprocess.DEVNULL)
        if r.returncode == 0:
            return json.loads(r.stdout)
        if attempt + 1 < tries:
            time.sleep(2 ** (attempt + 1))
    raise RuntimeError(f"gh api {path}: {r.stderr.strip()}")


def ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")) if s else None


def runs(workflow, since, until=None):
    # GitHub's created range A..B includes B.
    created = f"{since}..{until}" if until else f">={since}"
    pages = gh(f"repos/{REPO}/actions/workflows/{workflow}/runs?per_page=100&created={created}")
    return [r for p in pages for r in p["workflow_runs"]]


def jobs(run, names):
    try:
        pages = gh(f"repos/{REPO}/actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs?per_page=100")
    except RuntimeError as e:
        # GitHub sometimes can't list a run's jobs at all (a steady 502, seen
        # on cancelled runs). The run is listed as unreadable, not counted.
        print(f"compare: {run['html_url']}: jobs unreadable ({e})", file=sys.stderr)
        return None, {}, {}, {}, False, None
    js = [j for p in pages for j in p["jobs"] if j["name"] in names]
    created = ts(run["created_at"])
    ends = [ts(j["completed_at"]) for j in js if j["completed_at"]]
    per_check = {}
    for j in js:
        c = names[j["name"]]
        # A check fails if any of its jobs failed; skipped jobs don't count.
        if j["conclusion"] in (None, "skipped"):
            continue
        prev = per_check.get(c, "success")
        per_check[c] = prev if j["conclusion"] == "success" else j["conclusion"]
    job_min = {
        j["name"]: round((ts(j["completed_at"]) - ts(j["started_at"])).total_seconds() / 60, 1)
        for j in js if j["completed_at"] and j["started_at"] and j["conclusion"] != "skipped"
    }
    job_wait = {
        j["name"]: round((ts(j["started_at"]) - created).total_seconds() / 60, 1)
        for j in js if j["started_at"] and j["conclusion"] != "skipped"
    }
    done = len(js) > 0 and all(j["status"] == "completed" for j in js)
    wall = round((max(ends) - created).total_seconds() / 60, 1) if done and ends else None
    # Each job that ran, with its steps' conclusions by name.
    steps = [{st["name"]: st["conclusion"] for st in j.get("steps", [])}
             for j in js if j["conclusion"] != "skipped"]
    return wall, job_min, job_wait, per_check, done, steps


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--since", default="2026-12-02")
    ap.add_argument("--until", help="end of the phase: shadow runs created up to it (inclusive)")
    ap.add_argument("--out")
    a = ap.parse_args()
    excluded = excluded_runs()
    ci = {(r["head_sha"], r["event"]): r for r in reversed(runs("ci.yml", a.since))}
    rows = []
    for s in sorted(runs("shadow-selfhosted.yml", a.since, a.until), key=lambda r: r["created_at"]):
        c = ci.get((s["head_sha"], s["event"]))
        sw, sj, swait, sc, sdone, ssteps = jobs(s, SHADOW_JOBS)
        cw, cj, cwait, cc, cdone, csteps = jobs(c, CI_JOBS) if c else (None, {}, {}, {}, False, [])
        unreadable = ssteps is None or csteps is None
        ssteps = ssteps or []
        # Timing counts only runs that really built warm (the assertion step
        # passed in every job that ran) and didn't build the video library.
        warm_ok = bool(ssteps) and all(j.get("Check the warm setup") == "success" for j in ssteps)
        built_lib = any(j.get("Build the library (cache miss)") == "success" for j in ssteps)
        why_excluded = excluded.get(s["id"])
        counted = (sdone and cdone and s["conclusion"] != "cancelled"
                   and c["conclusion"] != "cancelled" and why_excluded is None)
        agree = all(sc.get(k) == cc.get(k) for k in CHECKS) if counted else None
        rows.append({
            "created": s["created_at"], "sha": s["head_sha"][:9], "event": s["event"],
            "branch": s["head_branch"], "ci_wall_min": cw, "shadow_wall_min": sw,
            "ci_checks": cc, "shadow_checks": sc, "agree": agree,
            "warm_ok": warm_ok, "built_libmpv": built_lib, "unreadable": unreadable,
            "excluded": why_excluded,
            "ci_jobs_min": cj, "shadow_jobs_min": sj,
            "ci_jobs_wait_min": cwait, "shadow_jobs_wait_min": swait,
            "ci_run": c["html_url"] if c else None, "shadow_run": s["html_url"],
        })
    text = "\n".join(json.dumps(r) for r in rows) + "\n"
    if a.out:
        with open(a.out, "w") as f:
            f.write(text)
    else:
        sys.stdout.write(text)


if __name__ == "__main__":
    main()
