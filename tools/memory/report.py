#!/usr/bin/env python3
"""Where a running Postrinch's memory is: docs/memory.md says how to read it.

    tools/memory-report.py PID            one report
    tools/memory-report.py PID --json     the same, as one JSON line

Reads /proc/PID/status, /proc/PID/smaps and /proc/PID/task/*/comm (Linux
only; no root needed for one's own process). Footprint is RssAnon + VmSwap:
the memory only this process holds. File pages (the binary, libraries, the
store's mapped files) count in RSS too, but the kernel drops them under
pressure and they come back from the page cache.
"""
import json
import os
import re
import sys
from collections import Counter, defaultdict

GPU = re.compile(r"(libLLVM|libvulkan|vulkan|mesa|/dri/|libdrm|libgallium|radeon|amdgpu|nvidia|libGLX|libEGL|libgbm)")


def group(path, size_kb):
    """The group a mapping's pages count in."""
    if path == "[heap]":
        return "heap (main arena)"
    if path in ("", "[anon]"):
        # glibc's thread arenas are 64 MiB reservations; thread stacks are
        # 2 MiB (Rust's default) or 8 MiB; the rest are big blocks mapped on
        # their own (and rinch's/wgpu's own buffers).
        return "anonymous"
    if path.startswith("[stack"):
        return "main stack"
    if path.endswith(".sst") or "/db/" in path:
        return "store files (mmap)"
    if path.startswith("/dev/dri") or path.startswith("/memfd:") or path.startswith("/dev/"):
        return "GPU/shared buffers"
    if GPU.search(path):
        return "GPU driver libraries"
    if path.endswith((".ttf", ".otf", ".ttc")):
        return "fonts"
    if "/postrinch" in path and ".so" not in path:
        return "postrinch binary"
    if ".so" in path:
        return "other libraries"
    return "other files"


def report(pid):
    status = {}
    for line in open(f"/proc/{pid}/status"):
        k, _, v = line.partition(":")
        if k in ("VmHWM", "VmRSS", "RssAnon", "RssFile", "RssShmem", "VmSwap", "Threads"):
            status[k] = int(v.split()[0])
    groups = defaultdict(lambda: Counter())
    anon_sizes = Counter()
    path, size = "", 0
    for line in open(f"/proc/{pid}/smaps"):
        m = re.match(r"^([0-9a-f]+)-([0-9a-f]+) \S+ \S+ \S+ \S+\s*(.*)$", line)
        if m:
            path = m.group(3).strip()
            size = (int(m.group(2), 16) - int(m.group(1), 16)) // 1024
            continue
        key, _, rest = line.partition(":")
        if key in ("Rss", "Anonymous", "Swap", "Private_Dirty"):
            kb = int(rest.split()[0])
            g = group(path, size)
            groups[g][key] += kb
            if key == "Anonymous" and g == "anonymous" and kb:
                bucket = ("64 MiB arena" if size in (65536, 131072) else
                          "<= 8 MiB" if size <= 8192 else "big block")
                anon_sizes[bucket] += kb
    threads = Counter()
    for tid in os.listdir(f"/proc/{pid}/task"):
        try:
            name = open(f"/proc/{pid}/task/{tid}/comm").read().strip()
        except OSError:
            continue
        threads[re.sub(r"[-_:]?\d+$", "", name)] += 1
    return {
        "status": status,
        "footprint_kb": status.get("RssAnon", 0) + status.get("VmSwap", 0),
        "groups": {g: dict(c) for g, c in groups.items()},
        "anonymous_by_mapping": dict(anon_sizes),
        "threads": dict(threads),
    }


def main():
    pid = int(sys.argv[1])
    r = report(pid)
    if "--json" in sys.argv:
        print(json.dumps(r))
        return
    s = r["status"]
    mb = lambda kb: f"{kb / 1024:7.1f}"
    print(f"RSS {mb(s['VmRSS'])} MB  anon {mb(s['RssAnon'])}  file {mb(s['RssFile'])}  "
          f"swap {mb(s.get('VmSwap', 0))}  peak (VmHWM) {mb(s['VmHWM'])}  "
          f"footprint {mb(r['footprint_kb'])}  threads {s['Threads']}")
    print(f"{'group':28} {'rss MB':>8} {'anon MB':>8} {'swap MB':>8}")
    for g, c in sorted(r["groups"].items(), key=lambda kv: -(kv[1]["Rss"] + kv[1]["Swap"])):
        if c["Rss"] + c["Swap"] < 512:
            continue
        print(f"{g:28} {mb(c['Rss']):>8} {mb(c['Anonymous']):>8} {mb(c['Swap']):>8}")
    print("anonymous by mapping:", ", ".join(f"{k} {mb(v).strip()} MB"
                                          for k, v in sorted(r["anonymous_by_mapping"].items())))
    print("threads:", ", ".join(f"{k} {n}" for k, n in sorted(r["threads"].items(), key=lambda kv: -kv[1])))


if __name__ == "__main__":
    main()
