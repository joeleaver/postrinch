# Memory

Where Postrinch's memory goes, what has been done about it, and how to
measure it again. Raw measurements stay out of the repository; this page
keeps the numbers that decide things.

## What to count

**Footprint = `RssAnon` + `VmSwap`**: the memory only this process holds,
whether the kernel has it in RAM or swapped it out. `RSS` also counts file
pages (the binary, the GPU driver's libraries, the store's mapped SST files)
that the kernel drops under pressure and reads back from the page cache, so
RSS swings by hundreds of MB on a busy machine without meaning anything.
`VmHWM` is the most RSS the process ever held, file pages included.

`tools/memory/report.py PID` breaks a running window down: anonymous memory
by kind (glibc arenas, big blocks), the store's mapped files, GPU driver
libraries, fonts, the binary, and threads by name.

## Where it goes

Measured on a copy of a real store: five accounts, about 64,000 messages,
2.3 GB of store files and 4.6 GB of blobs, in a 2560×1440 window, with
`tools/memory/run.sh` (below). Footprint in MB; each "before" is two runs.

| | before (develop b774ab2) | streamed store passes | + garbage collection |
|---|---|---|---|
| startup peak | 292, 299 | 137, 135 | 109, 107 |
| settled, 2 min after start | 158, 159 | 96, 99 | 97, 99 |
| at each half-minute notices check | 188, 189 | 102, 100 | 99, 102 |
| opening 10 mails, peak | 191, 201 | 181, 176 | 178, 177 |
| `VmHWM` (RSS high-water, files included) | 616, 627 | 444, 449 | 418, 474 |

### At startup, and every half minute: whole-table scans

The largest cost was the store reading a whole object type into memory to
look at a few fields of each. `scan_type_projected` returns every object at
once, each with a `HashMap` of its fields: for the sidebar's counts on this
store, 86 MB at once (heaptrack: 70.6 MB of field maps, 14.7 MB of vector
growth), from `Commands::view_counts` → `query_threads` →
`Store::find_messages`. The same shape ran in the start-up upkeep
(`fill_thread_latest`, `fill_replied_last`, `collect_garbage`), the
people and calendar code, and the half-minute notices check
(`Commands::arrived`), which spiked anonymous memory by 100 MB and the
store's file pages by 110 MB every 30 s, and took 1.5–4.5 s of CPU each time.
The biggest single start-up cost was `Store::message_counts` (the accounts'
counts, read when rules run at start): every message of an account with its
fields, then all their content links in one read, about 70 MB.

Now every such pass goes through `Store::each_projected`, which reads the
type in rhypedb's chunks of 1,024 and hands each object to a closure: one
object's fields are held at a time. The pass pins one snapshot (a read
transaction) so compaction cannot drop versions it still reads.
`Store::written` reads content links 4,096 messages at a time, and
`message_counts` keeps only what it counts. Small types (accounts, views,
drafts, the outbox) still use `scan_type_projected`.

Searching got no slower: CPU time per query, median of three, two
sittings, `tools/memory/bench.sh` (peak RSS of `postrinch-cli` in brackets):

| | before | streamed |
|---|---|---|
| `in:inbox` | 0.59, 0.63 s (405 MB) | 0.46, 0.52 s (340 MB) |
| `is:unread` | 0.51, 0.54 s (417 MB) | 0.44, 0.49 s (337 MB) |
| `invoice` (words) | 0.36, 0.38 s | 0.33, 0.36 s |
| `newer_than:2d` | 0.50, 0.59 s (412 MB) | 0.44, 0.49 s (336 MB) |
| the sidebar's counts (`views`) | 6.1, 7.6 s (487 MB) | 5.1, 5.7 s (409 MB) |

The notices check asks for mail received since the window opened, and
still makes one streamed pass over every message to find it: 1.5–4 s of CPU
each half minute on this store, though no longer any memory. Narrowing it by
the `received` index needs an exact ids-only index range from rhypedb (the
limited index scan can return fewer entries than match when deletions sit in
a newer layer): rhypedb#119.

### At startup: garbage collection

The start-up garbage collection listed every blob file (about 64,000 here)
with its path, held every referenced hash as a string, and then chose: 39 MB
at once (heaptrack). It now holds the referenced hashes as 32 bytes each,
and reads the blob directory twice, holding only the files that would go:
once to choose them, once over the skeletons that stay, for the parts they
still need. A message's whole file and its skeleton (an interrupted split
leaves both) are judged apart.

### Opening mail

Heaptrack, opening ten mails one after another, peak heap 115 MB with the
scans streamed. Of it, 66 MB was Postrinch's own rendering:

- 25 MB: the reader looked each message up by cloning the open thread's
  whole map of rendered messages (every document, pictures inlined), twice
  per message drawn.
- 21 MB: inlining a mail's `cid:` pictures as base64 `data:` URLs copied
  the whole document once per picture.
- 12 MB: sanitizing (`rinch_html` clean), its picture rule holding a copy
  of every picture.

The reader now reads the map in place, and the map holds each message
behind an `Arc`, so drawing one copies nothing. Pictures are inlined in one
pass into a string sized for all of them. The sanitizer's picture rule
shares the message's pictures. Peak heap opening the same ten mails:
115 → 88 MB, Postrinch's rendering 66 → 29 MB. (Footprint at that peak is
too noisy to show it: 161, 179 MB after, against 178, 177 before, because
swap and the window's own allocations move more than this.)

### Sync

Measured on a test server, not real mail: Dovecot (`tools/memory/sync-server.sh`)
holding 6,000 synthetic messages, 2.0 GB, from `tools/memory/fill-mailbox.py`.
Most are 2–30 KB of text and HTML, one in ten carries 1–4 pictures of
50–600 KB, and one in thirty carries 1–2 attachments of 1–5 MB.
`crates/postrinch-sync/tests/sync_load` syncs it as the window does, on the
same runtime (a worker per core), and `tools/memory/sample.py` samples it.
Footprint in MB, peak; CPU in seconds, user + system.

The headers (the first pass, 6,000 messages) peak at 8.5 MB. Downloading the
bodies afterwards is what costs memory:

| downloading 6,000 bodies | footprint | CPU | wall |
|---|---|---|---|
| before (develop fc79c5e) | 120, 120 | 24.8, 24.2 | 212, 193 |
| streamed blob split | 92.5, 92.5 | 23.5, 25.4 | 134, 196 |
| streamed blob split, again | 92.8, 93.1 | 26.0, 27.5 | 235, 263 |
| + batches bounded by bytes | 68.1, 66.5 | 26.7, 28.1 | 242, 267 |

The first two rows are one sitting, the last two another, their runs taken
in turn; the machine's load moves wall time by a minute between sittings.
Peak heap (heaptrack): 71 → 37 MB.

An incremental sync, 300 new messages on the synced store (headers and
bodies, runs taken in turn):

| 300 new messages | footprint | CPU | wall |
|---|---|---|---|
| before (develop fc79c5e) | 99.7, 98.7 | 1.8, 1.8 | 26, 29 |
| both fixes | 44.6, 56.3 | 1.8, 2.1 | 25, 28 |

Heaptrack before, peak heap 71 MB:

- 25 MB: a batch of twenty bodies, all held from the fetch until they are
  stored. Twenty messages with attachments of a few MB each are 100 MB.
- 42 MB: storing one 5 MB message. Splitting its attachments out of the
  message (`blobs::split`) decoded each into a growing vector, encoded it
  again to check it rebuilds the same bytes, rebuilt the whole message to
  check that, and compressed each piece into a vector before writing it.

The split now decodes into a vector sized once, compares the re-encoding
with the message as it goes instead of building it, and compresses each
piece straight into its file. A batch now stops at 4 MiB by the sizes the
headers gave (one bigger message goes alone), still at most twenty.

What made no difference here: fewer sync workers (`TOKIO_WORKER_THREADS=4`:
119.8 MB, the work is one connection's). `MALLOC_ARENA_MAX=2` took 19 MB off
before the fixes, but cost wall time (253 s).

The first pass's wall time (313–565 s for headers Dovecot sends in 25 s) is
the store's: rhypedb syncs its log to disk on every commit, and storing a
message is several commits.

### Fixed costs

- 18 MB winit's event loop and 14 MB opening the store (rhypedb
  `Database::open`), held for the life of the process.
- The GPU driver's libraries are 100–200 MB of file pages: shared, dropped
  under pressure, not footprint.

### What made no difference

glibc tuning, as Pimble did (`MALLOC_ARENA_MAX=8`, mmap and trim thresholds
of 1 MiB, via `GLIBC_TUNABLES`): settled footprint 158/157 MB against
158/159 MB, and the same peaks. Postrinch already trims after loads
(`Store::release_memory`: `malloc_trim` and `MADV_DONTNEED` on the store's
mapped files).

## Upgrading to rhypedb 0.3

rhypedb 0.3 changes the store's files: `db/sst/MANIFEST` lists the live
files and those superseded, with a `continuity=` line in `db/LOCK`
(rhypedb#73), and the full-text indexes move to a shorter key layout
(#110). Nothing is done by hand. The first open of an older store rebuilds
both full-text indexes (mail and Social) in the background; then
`compact_once` (upkeep.rs, layout 5) waits for the rebuild and the sweep of
the old rows, and compacts once.

On a copy of the real store (`db` 2.3 GB, 76,941 messages and social
messages indexed), on a loaded machine (load 15–30), 2026-12-12:

| | |
|---|---|
| open | 1.4 s |
| search by words ready | 91 s (116 s in an earlier run) |
| sweep and compaction done | 241 s from open (the compaction 150 s of it) |
| CPU | 110 s |
| peak footprint (RssAnon + VmSwap) | 131 MB |
| VmHWM (with the files' pages) | 870 MB |
| `db` after | 1.5 GB (2.3 GB before; 2.9 GB after the rebuild alone) |

Meanwhile everything but search by words works. Lists and searches without
words answer as usual, if slower while the rebuild competes for the disk
(`in:inbox` 0.1–9 s). A search by words, or a list whose search has words
(a view's, or the list's filter box), shows "Search is getting ready: 41%
indexed. Mail found by words shows when it is done." in place of its
results; once it is done the window loads them again (search_ready.rs).
Everything else waits too while any other view's search has words, as it
leaves out what those views show. The sidebar counts every other view;
those that wait have no count until then. Desktop notices go on for the
views that don't wait, and those that do tell what came in since the
window opened once search is ready. Agents and the CLI get "search is
getting ready (41% indexed); try again in a moment", and list_views and
`postrinch-cli views` say which views are not counted yet.

If the rebuild fails, rhypedb leaves the index unfinished and builds it
again at the next open. The window stops following it and says, in the
same place, "Search by words is unavailable: building its index failed.
Postrinch builds it again the next time it starts."; agents and the CLI
get the same in their words. The views that waited send no desktop notices
until then.

Without the compaction after the sweep, searches took 0.4–0.65 s of CPU
and the sidebar's counts 5–6 s, against 0.25–0.4 s and 3.6 s on 0.2.1;
with it, 0.18–0.33 s and 2.1–2.3 s, with 270–340 MB peak RSS against
300–410 MB.

An older build still opens the store afterwards: it rebuilds the full-text
indexes in its own layout (search by words fails until then, as it does
there), and 0.3 rebuilds them again at its next open.

## Measuring

Never open the real store with a development build: copy it, with the
window closed (`~/.local/share/postrinch/{db,blobs,social-media,window.json}`
into `<dir>/postrinch/`). The copy carries mail, so keep it off the
repository and delete it after.

1. Build: `cargo build --release -p postrinch -p postrinch-cli --features postrinch/debug`.
2. Run: `tools/memory/run.sh <out> target/release/postrinch <dir>`. The
   window runs in rinch's isolated session (headless KWin, its own D-Bus, no
   secret service, so sync stays off and nothing reaches the desktop), and
   `tools/memory/drive.py` samples `/proc/<pid>/status` every 0.25 s while it
   settles for two minutes, opens ten mails (`j`) and settles for one more.
   Each `report:` phase writes `report.py --json`.
3. Sum up: `tools/memory/summary.py <out>...`, one line per run.
4. Attribute the heap: run under heaptrack with a wrapper as the binary
   (`exec heaptrack -o "$PWD/heaptrack" <real binary> "$@"`; the driver finds
   the window through rinch's discovery file). For what is live at a moment,
   end the plan with `kill`: heaptrack then reports what was still allocated
   as leaked. `heaptrack_print --flamegraph-cost-type peak -F <file>` gives
   the peak by stack.
5. Speed: `tools/memory/bench.sh target/release/postrinch-cli <dir>` times
   searches and the sidebar's counts, so a memory change is checked for
   making listing or search slower. Compare builds in one sitting; the
   machine's load makes wall-clock time noisy.

Run each build at least twice: swapping on a loaded machine moves single
runs by 10–20 MB.

### Measuring sync

1. Start the test server and fill it, in a folder outside the repository:
   `tools/memory/sync-server.sh start <dir>`, then
   `tools/memory/fill-mailbox.py 39993 <dir>/ssl/ca.pem 6000` (the
   same messages every time). `stop <dir>` removes it.
2. Build the harness: `cargo test --release -p postrinch-sync --test sync_load --no-run`.
3. Run it under the sampler, with `<dir>/env.sh` sourced and a fresh store
   folder: `POSTRINCH_LOAD_STORE=<store> tools/memory/sample.py <out> -- <sync_load binary> --ignored --nocapture`.
   `POSTRINCH_LOAD_STEPS=sync` stops after the headers; copying that store
   and running `backfill` on each copy measures the bodies alone, the same
   work every time. `<out>/summary.json` holds the peak footprint, CPU and
   wall time. Heaptrack runs the binary the same way.
4. Adding messages after a sync (`fill-mailbox.py ... COUNT START`, START the
   number already there) and running again measures an incremental sync.

The harness prints `load: synced ... wall=` when `mail.sync()` returns,
counted from its start: connecting, signing in, listing folders, fetching
every header and storing it. The sampler's `wall_s` is the whole process,
including opening the store and closing it, which waits for rhypedb's
background cover refreshes. Compare `wall_s` between builds run in turn in
one sitting: the same build's time swings two-fold between sittings.

Storing each batch of 100 headers in one write (`Store::in_one_write`,
batch.rs) took the 6,000-message first sync from 126–272 s to 4.5–5.0 s
(2026-12-12, one sitting; develop with rhypedb 0.3.1 took 176–263 s). Each
commit costs an fsync, and storing one message takes 10 to 16 writes: one
commit per write made the sync wait on that many fsyncs per message.
