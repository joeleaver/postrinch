#!/usr/bin/env python3
"""Run a command and sample its memory and CPU time all along.

  sample.py OUT -- COMMAND [ARGS...]

Writes OUT/samples.jsonl (every 0.25 s: seconds since start, RssAnon,
VmSwap, RssFile, VmHWM, Threads in kB or count, and CPU seconds so far)
and OUT/stderr.log (the command's standard error, each line stamped with
seconds since start). Prints a summary: wall and CPU time, peak footprint
(RssAnon + VmSwap) and VmHWM. Used for the sync measurements of
docs/memory.md, with crates/postrinch-sync/tests/sync_load or the CLI.
"""
import json, os, resource, subprocess, sys, threading, time

OUT = sys.argv[1]
assert sys.argv[2] == "--", "usage: sample.py OUT -- COMMAND [ARGS...]"
CMD = sys.argv[3:]
os.makedirs(OUT, exist_ok=True)
HZ = os.sysconf("SC_CLK_TCK")
t0 = time.time()
proc = subprocess.Popen(CMD, stderr=subprocess.PIPE, text=True, errors="replace")
pid = proc.pid


def status():
    out = {}
    try:
        for line in open(f"/proc/{pid}/status"):
            k, _, v = line.partition(":")
            if k in ("VmHWM", "RssAnon", "RssFile", "VmSwap", "Threads"):
                out[k] = int(v.split()[0])
        stat = open(f"/proc/{pid}/stat").read()
        fields = stat[stat.rfind(")") + 2:].split()
        out["cpu"] = (int(fields[11]) + int(fields[12])) / HZ
    except (OSError, IndexError, ValueError):
        pass
    return out


samples = []


def sampler():
    with open(os.path.join(OUT, "samples.jsonl"), "w") as f:
        while proc.poll() is None:
            s = status()
            if s:
                s["t"] = round(time.time() - t0, 2)
                samples.append(s)
                f.write(json.dumps(s) + "\n")
                f.flush()
            time.sleep(0.25)


thread = threading.Thread(target=sampler)
thread.start()
with open(os.path.join(OUT, "stderr.log"), "w") as log:
    for line in proc.stderr:
        log.write(f"{time.time() - t0:8.2f} {line}")
        log.flush()
        if line.startswith("load:"):
            sys.stderr.write(line)
proc.wait()
thread.join()
children = resource.getrusage(resource.RUSAGE_CHILDREN)
foot = [s.get("RssAnon", 0) + s.get("VmSwap", 0) for s in samples]
summary = {
    "exit": proc.returncode,
    "wall_s": round(time.time() - t0, 1),
    # The child's whole CPU time, once it has been waited for.
    "cpu_s": round(children.ru_utime + children.ru_stime, 1),
    "peak_footprint_mb": round(max(foot, default=0) / 1024, 1),
    "hwm_mb": round(max((s.get("VmHWM", 0) for s in samples), default=0) / 1024, 1),
    "threads_max": max((s.get("Threads", 0) for s in samples), default=0),
}
json.dump(summary, open(os.path.join(OUT, "summary.json"), "w"))
print(json.dumps(summary))
