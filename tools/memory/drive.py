#!/usr/bin/env python3
"""Drive a Postrinch window on a store copy and sample its memory all along.

Run by tools/memory/run.sh, inside rinch's isolated session (headless KWin):
  drive.py BIN OUT DATA_HOME PLAN
DATA_HOME holds postrinch/ (the store copy, used in place). PLAN is
comma-separated phases: settleN (wait N s), openN (j N times, 2 s apart),
report:NAME (report.py --json into OUT/NAME.json), shot:NAME (a screenshot),
kill (SIGKILL, for heaptrack's live-at-that-moment report).
A sampler thread writes /proc status every 0.25 s to OUT/samples.jsonl with
the phase it was in.
"""
import json, os, subprocess, sys, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rdbg import Client

BIN, OUT, DATA, PLAN = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4].split(",")
REPORT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "report.py")
os.makedirs(OUT, exist_ok=True)
cfg = os.path.join(OUT, "config")
os.makedirs(os.path.join(cfg, "postrinch"), exist_ok=True)
json.dump({"appearance": "Light", "calendar_span": "Week"},
          open(os.path.join(cfg, "postrinch", "settings.json"), "w"))
env = dict(os.environ, XDG_DATA_HOME=DATA, XDG_CONFIG_HOME=cfg, RINCH_DEBUG="1",
           POSTRINCH_APP_ADDR="127.0.0.1:7478")
app = subprocess.Popen([BIN], env=env, cwd=OUT, stdout=open(os.path.join(OUT, "app.log"), "w"),
                       stderr=subprocess.STDOUT)
pid = app.pid
open(os.path.join(OUT, "pid"), "w").write(str(pid))
t0 = time.time()
phase = ["start"]
stop = threading.Event()


def status():
    out = {}
    try:
        for line in open(f"/proc/{pid}/status"):
            k, _, v = line.partition(":")
            if k in ("VmHWM", "VmRSS", "RssAnon", "RssFile", "VmSwap", "Threads"):
                out[k] = int(v.split()[0])
    except OSError:
        pass
    return out


def sampler():
    with open(os.path.join(OUT, "samples.jsonl"), "w") as f:
        while not stop.is_set():
            f.write(json.dumps({"t": round(time.time() - t0, 2), "phase": phase[0], **status()}) + "\n")
            f.flush()
            time.sleep(0.25)


threading.Thread(target=sampler, daemon=True).start()
ddir = os.path.join(os.environ["HOME"], ".rinch/debug")
for _ in range(1500):
    found = [f for f in os.listdir(ddir)] if os.path.isdir(ddir) else []
    if found or app.poll() is not None:
        break
    time.sleep(0.2)
# Under a wrapper (heaptrack) the window is a child: its discovery file names it.
if found:
    pid = int(found[0].split(".")[0])
c = Client(os.environ["HOME"], pid)


def key(k, n=1, pause=2.0):
    for _ in range(n):
        c.call("key_press", key=k, shift=False, ctrl=False)
        time.sleep(pause)


def run(p):
    phase[0] = p
    if p.startswith("settle"):
        time.sleep(int(p[6:]))
    elif p.startswith("open"):
        key("j", int(p[4:]))
    elif p.startswith("report:"):
        name = p.split(":", 1)[1]
        r = subprocess.run([sys.executable, "-I", REPORT, str(pid), "--json"], capture_output=True, text=True)
        open(os.path.join(OUT, f"{name}.json"), "w").write(r.stdout)
        s = status()
        print(f"{round(time.time() - t0):5d}s {name}: rss {s.get('VmRSS', 0)//1024} anon "
              f"{s.get('RssAnon', 0)//1024} file {s.get('RssFile', 0)//1024} swap "
              f"{s.get('VmSwap', 0)//1024} hwm {s.get('VmHWM', 0)//1024} threads {s.get('Threads')}",
              flush=True)
    elif p == "kill":
        # Ends the window at once: under heaptrack, what it then reports as
        # leaked is what was live at this moment.
        os.kill(pid, 9)
        app.wait(60)
    elif p.startswith("shot:"):
        r = c.call("screenshot")
        open(os.path.join(OUT, p.split(":", 1)[1] + ".json"), "w").write(json.dumps(r)[:2_000_000])


try:
    for p in PLAN:
        run(p)
finally:
    stop.set()
    try:
        if app.poll() is None:
            c.call("close_app")
            app.wait(30)
    except Exception:
        app.kill()
    print("done", flush=True)
