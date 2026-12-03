# Mail kept offline

Design for Overboard card `cmx7ypsvr0016kaf02ohc5hlv`: per account, and per
category, label or view, how much of an indexed account's mail stays on this
computer. Mockup: `design/mockups/offline-storage.html`. Nothing here is built
yet; the build waits for "Store each message's body once in MessageContent"
(branch `claude/single-body-text`, store format 6), which this design builds
on.

## What is kept, and what can go

On Joe's machine (2026-12-03) the store is about 9.8 GB: the database (`db/`)
2.2 GB and the blob directory (`blobs/`) 7.6 GB.

| What | Where | Size | After letting go |
|---|---|---|---|
| Subject, sender, date, flags, labels, snippet | `Message` | small | kept |
| Headers, attachment list (names, sizes, types) | `MessageContent.headers`, `.attachments` | small | kept |
| Body text, with subject and people: the full-text index's input and, from format 6, the only copy of the body text | `MessageContent.search_text` (`@fulltext`), split at `body_start` | in `db/` | kept |
| The raw RFC 5322 message: HTML, inline pictures, attachments | `blobs/ab/cdef….zst`, or a skeleton `.zsk` with each attachment of 64 KiB or more as a blob of its own; named by `Message.raw_sha256` | **7.6 GB** | let go |

So "headers only" in the card means: everything in `db/` stays, the stored
copy in `blobs/` goes. Search keeps finding everything, because its index and
its input never change. The reader can still show a let-go message's text at
once (it already shows `body_text` until the rendered HTML is ready,
`ui/reader.rs`). Only the formatting and the attachments need the server.

## The setting

Stored per account as `Account.offline` (Json, an `OfflinePolicy`; null means
today's behaviour, "All mail"):

- **Keep:** `All` | `Last(days)` | `HeadersOnly` (the same as `Last(0)`). Mail
  older than the window keeps its row, its headers, its text and its index
  entry; its stored copy goes.
- **Overrides:** a list of (category | label | view, Keep). Categories are
  Gmail's Promotions, Updates, Social and Forums; a label is any of the
  account's labels (an IMAP account's folders are its labels); a view is a
  saved view, applied to this account's messages only.
- **Attachments:** `All` | `Under(bytes)`. Within the window, attachments
  larger than this go and the rest of the message stays.
- **Mail you open:** keep a fetched copy for `days` (default 30), or not at
  all (memory only, gone when Postrinch closes).

The panel is part of the account's own page in Settings › Accounts, under the
"On this computer" fact, the one place for per-account options. Nothing is let
go until the person presses the confirm (rightmost: "Free 5.5 GB"; "Put back"
undoes the edit).

## Which rule a message follows

Rules are ordered by generosity: `All` > `Last(a)` > `Last(b)` when a > b >
`HeadersOnly`. A message's rule is the **most generous** of:

1. the override of each category, label or view it is in that has one;
2. the account's choice, once for each of its labels that has no override and
   *counts*: labels the person made, Sent, and an IMAP account's folders.
   Gmail's own Inbox, Important, Unread and category labels count only when
   given an override, because nearly every Promotions message is also in the
   Inbox, and "Promotions: headers only" would otherwise never apply;
3. the account's choice, if neither of the above gives any rule.

**Always kept, whatever the rules say:** starred messages, drafts (Gmail's
`DRAFT` label, an IMAP account's Drafts folder), a message with an
`OutboxEntry` not yet forgotten (a change on its way to the server), and any
message the server does not confirm it has (step 2 below), which covers sent
mail an IMAP server has not filed. A reply or forward being written needs
nothing kept: it copies the attachments it carries into blobs of its own when
it is written (`attachments.rs`, held by `garbage.rs`), and quotes the body
text, which stays.

So "a starred or labelled message is never dropped because it is also in
Promotions" holds by construction: a label of the person's own brings the
account's choice in, and the most generous wins. Tests cover each line of the
list above.

## Letting go never loses data

One background pass per account, after sync has caught up: at startup, once a
day, and when the setting is saved. It works through candidates in batches of
a few hundred at `Background` priority and stops for a quit.

1. **Candidates:** the account's messages with a stored copy (`raw_sha256`
   set) received before the *shortest* window anywhere in the policy, the
   account's or an override's (`Message.received` is indexed): with the
   account on `Last(365)` and Promotions on `Last(30)`, a 100-day-old message
   must be a candidate for the Promotions rule to apply. Messages whose rule
   keeps them are dropped from the batch, as is any copy fetched again within
   the "mail you open" period (`MessageOffline.fetched_again`).
2. **Confirm the server has it**, for the whole batch, just before letting go:
   Gmail `messages.get?format=minimal` per message (5 quota units, against 60
   for the raw get backfill makes; `google/quota.rs` gains that cost); IMAP
   `UID FETCH <set> (UID)` in the message's folder, under the UIDVALIDITY the
   message was stored with. A message the server does not return is skipped
   (sync will remove it, or it is not there yet).
3. **Under the letting-go lock**, which `change_messages` (outbox, starring
   among its changes) and `keep_raw_again` also take, check the always-kept
   list again on the message as it is now, then:
   1. write the message's `MessageOffline` record with `let_go = now`;
   2. set `Message.raw_sha256` to null.
4. **Garbage collection deletes the file** later, as it does today: it keeps
   every blob a message's `raw_sha256` names, so a blob shared with a kept
   message (a skeleton part quoted down a thread) stays. GC needs no change.

Order makes every crash safe: a crash after 3.1 leaves the copy in place
(readers prefer a stored copy over `let_go`) and the next pass finishes; a
crash after 3.2 leaves an orphan blob that the next collection removes. The
row, the index and the text are never written by the pass.

A message starred, drafted or changed *after* it was let go was kept by nobody
at the time; from then on its rule keeps it, so it joins the **bring-back**
queue: messages whose rule now keeps them but whose copy is gone. The same
queue serves a widened window ("gets 1.2 GB back from Gmail"): it fetches at
`Background` priority, as backfill does, and stores each copy with
`keep_raw_again`.

`MessageOffline` is a small type of its own: `key` (the message's), a to-one
`message` link with `@on_delete(cascade)`, `let_go` and `fetched_again`. Like
`MessageContent` it has one relation and no indexed field, so rhypedb copies
it nowhere; and it is apart from `MessageContent` because rhypedb rewrites an
object whole on update, and the content record carries the whole body text
from format 6: a pass over 50k messages would rewrite nearly all of `db/`'s
text. Writing `MessageOffline` is one small object per message.

`let_go` makes the state explicit. `downloaded` stays true (so backfill never
fetches the message again and headers-only syncs leave it alone, as
`put_message` already does). A message with no copy and no `let_go` is what it
is today: not downloaded, or damaged.

## Opening a message that was let go

Every reader of the raw message goes through one call,
`Commands::raw_message_or_fetch(account, id, priority)`: the reader's render,
`message_text` (agents' `read_thread`, quoting in a reply), attachments (open,
save, forward) and invitations. Reparse does not: it runs over every
downloaded message, so it parses stored copies only and leaves let-go messages
as they are (their headers and text were parsed when they were stored). It
returns the stored copy, or fetches one when `let_go` is set:

- Gmail: `messages.get?format=raw` at `Foreground` priority (the call sync
  already makes, `google/api`).
- IMAP: `UID FETCH <uid> BODY.PEEK[]`, which does not mark the message read.

A reader that read `raw_sha256` just before a pass nulled it, and then finds
the file already collected, reads the row again: if `let_go` is now set it
fetches, and only a missing file with no `let_go` is damage.

What comes back is checked to be that message (its Message-ID and date match
the row) and then:

- **Keep for N days:** `Store::keep_raw_again`, holding the letting-go lock
  and, as `put_message` does, the `referring` lock (so no collection takes the
  new file before the row names it; always in that order, and collection never
  takes the letting-go lock), writes the blob (split into a skeleton as usual,
  so its attachments dedupe again), sets `raw_sha256`, sets `fetched_again =
  now` and clears `let_go`. It does not rewrite the content or the index.
- **Don't keep:** held in an in-memory cache (bounded, 64 MB, least recently
  used) until Postrinch closes.

The reader shows the text at once, with a strip "Getting the whole message
from Gmail…"; then draws it as usual. If the fetch fails it says Gmail can't
be reached and shows the text only, with "Try again"; attachments are listed
as "on Gmail". Agents get the text with `stored: false`; a forward whose
attachments can't be fetched is refused with a sentence, never sent without
them.

## Attachments over a size

Within the window, an attachment larger than the limit is already a blob of
its own (anything 64 KiB or more is split out). Letting it go keeps the
skeleton and drops that part: the message's `attachments` entry says `here:
false`, and reading the skeleton gives the message with that part empty, which
the reader draws with the attachment "on Gmail". The whole-message hash can't
be checked then; each part present and the skeleton are. GC must learn that a
part is kept only while some message keeps it. This is its own PR (5), after
the rest works.

## Estimates

The panel counts, in the background while it is open and after each change,
what saving would free or fetch per row: for each message whose rule changes,
the size on disk of its blob (or skeleton plus the parts no kept message
shares), attributed to the row whose rule decides it ("Everything else" for
the account's choice). A message is counted once. Rows say "Counting…" until
done. On a 60k-message account this is a stat per message and a read of each
skeleton's part list: well under a second of CPU, off the UI thread.

## Read time: measured, and nothing gets slower

Nothing a listing or a search reads changes: `Message` gains no field and
loses only the hash's value when let go; `search_text` is untouched. That is
the claim; the build measures it.

- A probe kept in the repo, `crates/postrinch-store/examples/read_times.rs`,
  times on a store copy: opening the inbox (Joe's 18.7k-thread inbox), the
  sidebar's counts, search for words alone, `from:` with words, `is:unread`,
  `in:inbox`, and opening a kept message (read the blob, render).
- Each read is timed on its own: the probe reads the process CPU clock
  (`CLOCK_PROCESS_CPUTIME_ID`) around each operation, repeats each one ten
  times, and prints the median per read; it opens the store with its
  background work (upkeep, compaction) off, so the clock counts only the read,
  so a read that slows by 30% shows as 30% whatever share of the run it is.
  CPU time, not wall clock, which is noise on this machine.
- Runs, each on a fresh copy of the same store (the new build upgrades a copy
  to format 7, which develop's build cannot open): develop's build; the new
  build before any letting go; the new build after letting go everything older
  than a year. The PR records all three, with `db/` and `blobs/` sizes before
  and after.
- Acceptance: every read within 3% of develop's. The pass itself is measured
  too (CPU per thousand messages let go), and its database writes are checked
  not to grow `db/` past a compaction.

## Build plan

Each PR goes into `develop`, reviewed, with its tests.

1. **Policy and format 7** (after format 6 lands). `OfflinePolicy` in
   `postrinch-model`; `Account.offline`; the `MessageOffline` type; the
   resolver (`keep_rule`) with tests for each line of "Which rule a message
   follows", including a message in a kept category and a dropped one; the
   read-time probe and develop's numbers.
2. **Fetch on demand.** `raw_message_or_fetch` and every caller moved to it;
   reparse skipping let-go messages; the Gmail and IMAP fetchers;
   `keep_raw_again`; the in-memory cache; the reader's loading and offline
   strips. Tests: a let-go message opens from the server and is kept again or
   not as chosen; offline shows the text; an agent's `read_thread` gets the
   text. Lands before anything is let go, so there is always a way back.
3. **Letting go.** The background pass, server confirmation, the letting-go
   lock, bring-back. Tests: nothing pending, starred or drafted is let go; a
   message the server doesn't return is kept; a short override applies under a
   longer account window; a star during the pass keeps the message; a crash
   between the two writes loses nothing; a let-go message is still found by
   search; saving a narrower setting frees the space (blob gone after
   collection); widening brings copies back. Measured with the probe.
4. **The settings panel**, from the signed-off mockup, with the estimates and
   the confirm. Measured again.
5. **Attachments over a size**: partial skeletons, GC per part.
