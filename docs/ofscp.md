# OFSCP: groups, channels, posts and private messages

**Status: planned, 2026-11-26.** Joe's decisions are recorded at the end of this file.

Postrinch becomes a client of OFSCP, the Open Federated Social Communications Protocol
(`~/dev/ofscp`, v0.1): forums, blogs, group chat and private messages, with one account usable
from any client. It sits beside mail and calendar as a third kind of account. It is
local-first like the rest: what Postrinch has seen is kept on the machine, searchable, and
reachable by agents. It is also meant to be **a first-class tool for writing memos and
articles**, with pictures and video from the first wave. Building it is also a way to push the
spec forward: where the spec falls short, the fix goes into the spec (below, "Working with the
spec").

Mockups:
- [ofscp-social.html](../design/mockups/ofscp-social.html): the window, views, media, threads,
  articles, Home, messages, editing a view, a picture at full size.
- [ofscp-authoring.html](../design/mockups/ofscp-authoring.html): the composer with pasted and
  dropped files, dragging files over the window, the article and memo editor, preview, the
  profile picture.
- [ofscp-add-account.html](../design/mockups/ofscp-add-account.html): adding an account.
- [ofscp-joining.html](../design/mockups/ofscp-joining.html): All channels, joining with a
  link, a group's invites and requests.

Spec questions: [docs/research/ofscp-spec-questions.md](research/ofscp-spec-questions.md).

## OFSCP in one page, as a client sees it

- **An account is a handle on a provider**, such as `joe@forumall.app`. The part after the @
  *is* the provider's address. Discovery is `GET https://{domain}/.well-known/ofscp-provider`.
- **There is no OAuth, and there are no access tokens.**
  - The client sends the handle and password to the home provider once (`/api/auth/login`)
    and gets back a one-use token valid for 300 s.
  - With that token it registers an Ed25519 public key it made for this device
    (`POST /api/auth/device-keys`), and the provider answers with a `key_id`.
  - From then on, **every request to every provider is signed with that key**, in custom
    `X-OFSCP-*` headers over a fixed seven-line string.
  - Keys never expire. Signing out means revoking your own key; a password reset revokes them
    all.
  - Providers refuse requests more than ±300 s off their clock. A `503` is retried with a
    fresh signature, and so is a `429`: a join, an invite's redemption or another group
    change is answered `429 too_many_requests` with `Retry-After: 1` while its caller has 16
    of that kind in flight (its provider's actors, 64). Both are bounded by the transport's
    `RetryPolicy`; what is still refused after it goes to the caller with its `Retry-After`.
- **Federation is driven by the client.** The home provider never relays anything.
  - The client talks straight to whichever provider holds a thing, with the same key: a
    group's channels on the group's provider (REST, plus that provider's own WebSocket); a
    private message on the *recipient's* provider, followed by a pointer at home.
  - Remote providers check a signature by fetching the user's keys from the user's home
    provider.
- **Real time** is one WebSocket per provider (`wss://{domain}/api/ws`), signed in by answering
  a challenge.
  - Channel events come by subscription. On reconnect the client subscribes again with each
    channel's last cursor. The provider replays what was missed, or answers `truncated`, and
    then the client backfills over REST.
  - Delivery is at-least-once, so the client deduplicates by id.
  - Private messages, notifications and read markers arrive on the home socket without a
    subscription. Private messages can still be subscribed by `dmId` with a `since` cursor
    (§7.4) and resume like channels; notifications and read markers have no cursor, so after
    a reconnect the client reads them again over REST.
- **Things in the protocol:**
  - Groups, each with a join policy, a tier, roles and a map of which roles may do which
    actions.
  - Channels, only `text` or `call`.
  - Messages of three types: `message` (a chat line), `memo` (a short post) and `article`
    (a long post). Content is `text/plain`, `text/markdown` or HTML.
  - One level of replies, edits, deletes left as tombstones, and reactions (the server keeps
    no counts).
  - Attachments, uploaded first to `/api/media`.
  - Private conversations between two people. A conversation's `dmId` is a hash of both
    handles.
  - Contacts, and follows. A follow is only a pointer, so the client builds the feed itself.
  - Notifications and read markers, both for channels on the home provider only.
  - Presence and profiles with avatars.
- **Forum and blog are not channel types.** They come from the message types and the
  channel's permissions: a blog is a channel where only some roles may post articles.
- **No end-to-end encryption** in v0.1, and the spec asks clients to say so (§8.3).
  Postrinch says it once, on the accounts list in Settings, under the social accounts.

There are two other implementations. Forumall (`~/dev/forumall`) is the reference provider
and web client, but it predates several spec changes. re-ofscp (`~/dev/re-ofscp`) is Joe's
Rust provider, on rhypedb, still being built. In both cases the spec decides behaviour.

## Working with the spec

- **The OFSCP oracle session owns the spec.** It works in `~/dev/ofscp` and writes the spec
  PRs; how to find it is in re-ofscp's CLAUDE.md, "Protocol questions". When a protocol
  question isn't answered by the spec plus its open PRs, ask the oracle. Each question gives
  the section, the concrete case, and the default Postrinch would pick. **Postrinch never
  ships a private guess.** Code that depends on an open spec PR names it in a comment.
- **The first round of spec work is merged** (2026-11-26) as
  [ofscp#23](https://github.com/lost-conn/ofscp/pull/23) (`message.create` over WS and REST,
  full messages in events, the `clientMessageId` echo, the avatar flow) and
  [ofscp#24](https://github.com/lost-conn/ofscp/pull/24) (article title, summary and cover;
  the Markdown baseline; mentions; `attachment:<id>` references; upload `target`; capability
  and short-lived media URLs; thumbnails; `/api/me/groups`; subscribing to a `dmId` on the
  other provider; edits without a time limit), with Forumall following in forumall#30 and #31.
  Also relevant: ofscp#26 (hidden channels answer 404; presence PUT replaces, privacy PUT
  merges), ofscp#28 (`public_key` is the raw 32-byte key, padded base64) and ofscp#59 (a
  signed request's target must be one URL parsing leaves unchanged, or providers answer
  `400 bad_request` before checking the signature. `Endpoint::https` checks every target
  with ofscp-core's `signing::target::is_conforming` and refuses, before sending, a `.` or
  `..` path segment such as a reaction key, any other target parsing would change (a `^`
  goes as `%5E`, a `'` in a query as `%27`), and a query parameter the spec defines for the
  endpoint given twice, which providers also answer `400` (§2.5; a parameter a provider
  defines itself may repeat, `Query::repeatable`)). Since re-ofscp v30 providers also
  refuse, with `400`, a C0, DEL or C1 control character in a name a local user sets
  (§5.1.1) and adding a reaction whose key is `.` or `..` (§7.1); the commands refuse both
  up front, with the reason.
  Every refusal by a provider's federation policy is `403 federation_denied`
  (`ErrorCode::FederationDenied`). Code cites the spec section it implements.
- **Where each question stands** is at the end of the questions file, "Oracle answers".
  Notifications for mentions in remote channels are deferred past v0.1 by the spec (§10.1,
  §13), so Postrinch marks them locally only.
- **Interop:** Forumall to start. re-ofscp, Joe's own provider, as it grows. And the spec
  itself, through shared vectors.

## Where it fits in Postrinch

### The window: a modes rail

The whole window gets **a narrow rail at the far left**: Mail, Calendar and Social, each an
icon with its name under it and a badge of what's unread, with Settings at its foot. It
replaces the Mail | Calendar switch at the top of the sidebar. It is its own PR, done early,
and it changes mail and calendar too.

### Accounts and sign-in

- **An OFSCP account is its own kind** (decided): a `SocialAccount`, keyed by the lower-cased
  handle. It is not a third `Provider` on mail's `Account`. Settings › Accounts lists both
  kinds together, and the agents file names either kind.
- **Adding one** is a fourth choice in Add account, "Groups and messages":
  1. Enter the handle.
  2. Postrinch shows what discovery found before it asks for the password.
  3. The password is sent once.
  4. Postrinch makes a key and registers it as "Postrinch on {hostname}".
  5. The first sync runs.

  Nothing is kept until every step passes. **The password is never stored.** The private key
  is, in the OS keychain (service `postrinch.ofscp`, keyed by handle), and the `key_id` goes in
  the store.
- **Needs to sign in** (the key was revoked: WebSocket close 4003, or a 401 on a fresh
  signature) is a state of the account, as it is for mail. Signing in again makes a new key.
- **Clock skew:** Postrinch learns each provider's offset from its `Date` header and signs
  with it. If the offset is past the limit anyway, the account says so plainly.
- **Making an account** happens on the provider's site, in the browser.
- **The profile** has a name, an about line and an avatar. The picture can be chosen,
  dropped or pasted, and is then cropped and uploaded.
- **Sign out and remove** revokes this computer's key, then deletes the keychain entry and
  everything stored for the account. What was being written as it goes from the composers,
  with its uploads; a view left with no places says so. Choosing another account in
  Settings drops what was said of the removal.
- **With no account**, every view but Messages says so, with **Add account…**; Messages
  says it its own way.

### Organizing: views, not providers

Places are organized the way mail is: **by the person's own views, across every account and
provider**, not by provider or group.

- **A place** is a channel or a private conversation.
- **A view** is a saved selection of places, with optional filters:
  - kinds (chat, memo, article);
  - words, `from:` and `tag:`;
  - how it reads (a stream, or a list with a reader);
  - its count.

  Notices are not a view setting: they belong to the channel or group (everything, mentions
  and replies, or nothing), as the spec keeps them (§10.2, synced with the home provider), so
  a place shown in two views can't disagree with itself. The view panel shows and changes its
  places' notices. Private conversations are outside §10.2: they always notify, unless muted
  locally.

  A group in a view means all of that group's channels, including ones made later.
- **Built-in views:** Home (posts from followed channels), Mentions, Messages (private
  conversations), Drafts, and, at the foot, All channels (every place Postrinch knows, to
  browse, join and follow from). Built-in views can be edited like any other.
- **Your views** come next, in your order. ✎ on a row opens the view's one panel, as in Mail
  (`design/mockups/`, "Social's editing panels"): in the right pane, with what it changes beside
  it at the list's width, as changed. It takes the place of a thread, a profile or, in
  Messages, the conversation, and of everything in a narrow window; what it hides isn't marked
  read. Opening any of them, another view, Done, ✎ again and Escape close it.
- **Changes keep themselves**, as Mail's do (`social_keep.rs`, `edit_saves.rs`): a moment after
  the last one, and at once when the panel or the window closes. Each time, the view is read
  again first and only what the panel changed is written (places and groups one by one, in the
  order the view has them, and never the views' order), so nothing an agent changed meanwhile
  is overwritten, and a view deleted elsewhere isn't made again. A place or group that is gone
  keeps no change from being kept: it stays if the view has it, and isn't put in one that
  hasn't. Undo changes takes back what the panel changed, and no one else's changes. A new view
  is made, and opens, once it has a name. Notices are set at once, being the places', and Undo leaves them.
- **Joining a group offers a view for it.** The person can keep it, or add the group to a view
  they already have.
- **A view with several places** shows them as tabs in its header, with "All" merging them.
  In "All", each message says where it comes from, and the composer says where it posts: the
  last place posted to, or the place of the message being answered. ▾ changes it.
- **A channel two accounts are in shows once.** Each account keeps its own copy of the channel
  and its messages (`postrinch-commands`, `social/twins.rs`). A view shows one copy, and one tab
  for it: the copy of the account the person last posted as there, else of the account added
  first, else the first by name. Reading or unreading a message there does the same to the
  other copies, and a notice tells of the message once. So does a read marker that moves by
  sync or a live event (read on another device): the other copies read up to the same message,
  and where their account's home holds the channel, their marker there moves too
  (`postrinch-social`, `live/twin_marks.rs`). A post as any of the person's accounts is their
  own in every place they are seen, a DM between two of them included: it comes read, and
  raises no notice.
- **One view type for both modes?** Not yet. Mail's `SavedView` is a query over mail; a social
  view is a selection of places plus filters. They share the panel's design and the sidebar
  behaviour, not the type. Merging them is a later question, once both are used.

### Reading

- **Streams** (chat), loosely after Slack and Discord without copying them:
  - messages grouped by author, with avatars;
  - a toolbar on hover: react, reply in a thread, edit (your own, until `editUntil`: ✎ goes
    when that time passes, `social_edit_window.rs`, and while the account is signed out in
    Messages, where the thread says "Sign in to write" as the stream does; Cancel or Escape on
    an edit that changed the text or files asks first, as the calendar does), and more: Delete… on your own, and on
    anyone's where the group lets you `moderate` (§5.2; never in a private conversation),
    after asking;
  - "N replies" opens the thread beside the stream. It counts every message under its
    message, replies to replies among them (§7.2 allows any parent); the thread shows them
    flat, oldest first, and one that answers a reply says whose ("↩ to Priya");
  - a reply whose thread begins further back than what is kept shows at its own time, sat
    in, under "↩ in a thread further back" (design/mockups/ofscp-unkept-replies.html). Its
    thread pane says "Started further back" above what is held, and "Look further back"
    fetches older pages of that place, at most 20 a press, until the start is here. Once
    it is, the reply goes under it the next time the view or tab is opened, never while it
    is read (`SocialListing::apart`);
  - **where replies show is the view's** ("Replies" under HOW IT SHOWS, offered while it reads
    as a stream; design/mockups/ofscp-reply-style.html). "In threads", what a new view
    starts with, is the above. "In the stream" lists every message at its own time
    (`SocialListing::replies`, the store's `newest_social_messages_all`). A reply carries
    one quoted line, the author and first line of the message it answers
    (`SocialItem::quote`); clicking it goes there, loading back to it if need be, and marks
    it, and "↓ Back to 10:15" returns (`social_stream_jump.rs`). A quoted message the
    view doesn't list opens in its thread instead, and one older than what is kept reads
    "↩ to a message further back", which opens what is held of its thread. ↩ replies in
    the stream's own composer under "Replying to …" (✕ stops), and ☰ opens the thread. No
    "N replies" shows, and showing a reply marks it read like any message;
  - your own message shows faded until the provider confirms it.
  - scrolled near its top, a stream shows more of what the store holds. Once that runs out
    it asks the provider for the next older page (*Scrolling back*, below). So does one too
    short to scroll. A page of replies alone is followed by the next.
    - **A view that shows its places whole asks by itself** (a tab, or "All" of a view
      without filters). Mentions, and a view with "Only" filters or kinds, ask a page at a
      time when the person presses "Look further back" at the top, once what is held has
      been shown: to find their rare matches by themselves, they would fetch the whole
      history of every place. They show every match held, with no floor: their matches
      are few, and one held shouldn't hide because another place goes less far back.
    - **"All" of a view shown whole shows no gaps.** The place that goes back the least far is asked first, and
      nothing older than where it goes back to shows until it has answered, or a busy
      channel's missing days would look like silence. A place nothing is kept of is asked
      first but hides nothing, and what is being read isn't hidden again.
    - One ask at a time. While it runs, a line at the top says "Getting older messages…". If it
      fails, "Couldn't get older messages." with "Try again", and nothing is asked until that
      is pressed. A place that can't be asked at all (gone, refused) hides nothing and isn't
      asked again until a view or tab is opened.
    - What is being read stays where it is, whatever comes above it or below, and new
      messages push nothing out while the person reads back. Only the person's own new
      message goes to the end, and only the first time it shows. Opening a view or choosing a
      tab shows its newest, also when it is the one open already. One that fails to load
      leaves what was open before showing, with the error; scrolling it loads the new one again.
    - An account that isn't signed in, and the demo, have nobody to ask.
- **Lists and a reader** (posts) read like mail. An article has its cover, its title,
  pictures and videos inline, and its replies below.
  - The reader (`social_reader*.rs`, `ui/social_reader*.rs`) shows one article or memo whole
    in the right pane, where a thread opens: its kind and place, title, byline with "N min
    read", tags, cover, body, the files the body doesn't place, its reactions and replies.
    Whatever lists posts opens one with `State::open_social_post`; in a stream an article is
    a card with its title and line, and a memo has an "Open" line.
  - A composer at its foot answers the post ("Reply to Tomás's article · as @account"): the
    thread's composer, writing for the post as its thread does, so a reply begun in either
    is the same draft. Files join its tray as in a channel (pasted, dropped on the reader, or
    ＋) and go up at once; the reply is a `message.create` with `reference` to the post
    (§7.1), and ✎ on one's own reply writes it again there.
  - The body places its attachments as §5.3 says: a picture inline, a video as a player,
    anything else as a file card. One inside a list, quote, table or link stays a link there;
    an id the message hasn't is its caption only, and nothing is fetched. An article without
    a `title` takes its leading level-1 heading.
  - Preview in the editor is the same reader, fed the draft made the message the outbox will
    send; files not yet uploaded show from their bytes here.
  - The list (`social_list*.rs`, `ui/social_list*.rs`) shows a view read as a list, and
    Home, at the list's width beside the reader: articles and memos only, newest first. Showing
    it marks nothing read; the reader marks the post it opens. A list is never shown whole, so
    unlike a stream it keeps no floor across its places: where they reach back unevenly, older
    posts of one place can show without another's of that time, and a list goes on at the
    providers only when the person asks ("Look further back").
- **Media:**
  - Pictures show large, and open full size over the window.
    - Every box has its size before its picture is here, so nothing moves: one alone is 220 px
      high, several are two to a row and 160 px. A message that is only files has no bubble.
    - What arrives is written by strangers (`social_media*.rs`, `received_name`). A picture is
      one by its bytes, decoded with limits on its sides and memory, off the window's thread,
      and only near the screen; the decoded ones are kept to a budget. Names are shown plainly
      and lead nowhere; a program, whatever type it claims, can only be saved; nothing opens
      without a click.
    - A message's own pictures load as they come near the screen, whichever provider they are
      from and whatever their size (up to 128 MB, which is as much as is read into memory). This
      departs, by Joe's decision, from §5.3's SHOULD NOT: the provider a picture comes from sees
      that it was loaded, and so about when the message was looked at. What §5.3 and §5.8 say
      MUST be done still is: GETs are unsigned, and what they give is untrusted. A picture that
      a body only names by a URL stays a link.
    - Loads that are no longer near the screen give way to those that are, and none lasts over
      five minutes, so a slow host holds nothing up for long. A picture that cannot be drawn is a
      file's card in its box.
    - One whose address stopped working is asked for once more from the message; gone then, it
      says so. One nothing could be reached for says it loads when you are online only while no
      account is connected to a provider, and is tried again as one comes back (any account,
      any provider not connected before); one still on its way as a provider came back is asked
      for again rather than believed. One whose host cannot be reached while Postrinch is
      online could not be loaded, and offers Try again. Whatever may pass (offline, could not
      be loaded) is asked for again too when its box is made anew and comes near the screen
      (`social_pictures_again.rs`).
    - Postrinch's own state drawings are `design/mockups/ofscp-media.html`.
  - A video plays in place through `rinch-video` (libmpv carried by Postrinch), in its box
    under the message with its file card below, after a click on Play and not before
    (DESIGN.md, "Video"). Where this copy has no library, a video is its card alone, which
    opens in the person's player.
  - Other files show as cards (name, size, Save…, Open), downloaded on a click.
  - Media is fetched by its URL, unsigned (attachment URLs are unguessable capability URLs,
    possibly on a CDN or object store, not the provider) and without a Referer, checked against the attachment's
    `hash` when it has one, and kept in the content-addressed blob store, as mail attachments
    are. A URL past its `expiresAt`, or one that stops working, is fetched again from the
    message, since providers may hand out short-lived URLs or revoke a deleted message's
    files.
  - A video shows its `thumbnail` as the poster until it plays, fetched as a picture is;
    nothing is read from the video itself.
- **Private messages** show presence on each avatar. Messages lists the people beside the
  conversation chosen, the latest first, and has no "All", so what is written always goes to
  the person its head names.
  - Names come from people's profiles (the handle until theirs is read). Profile, in the head,
    also shows the address, presence, about line and the groups shared.
  - The pen starts a conversation, in the conversation's place. It offers people talked with
    already, then those of the account's groups, asked of their providers when it opens; an
    address typed whole goes to exactly that address, which is looked up before anything starts.
    Nothing is sent by it.
  - Signed out, a conversation can be read and not written in. Below 740 px there is the list or
    the conversation, with ← between them.
- **Call channels** show who is in a call, and say that Postrinch can't join yet (calls come
  in a later wave).
- **Names are shown safely** (§5.1.1). A display name, a group's or channel's name, a handle,
  a role or a provider's software name is shown through `postrinch_model::name_for_window`
  (`safe_name.rs`): a control character shows as U+FFFD, and the name is wrapped in a first
  strong isolate (U+2068 … U+2069), its own isolates balanced, so a right-to-left name or an
  override such as U+202E can't reorder the text around it. Rinch lays text out with Parley,
  which follows Unicode's bidi algorithm with its isolates and draws no glyph for them. It is
  done where the name is shown, never where it is kept or compared: the stored names, the
  addresses copied or typed into To, and a name offered for the person's own view (which gets
  `plain_name`) stay without isolates. Cut a name short before isolating it, never after.

### Writing

- **The composer:**
  - Markdown, with buttons for the common marks.
  - Pictures pasted with Ctrl+V (`rinch-clipboard`), files dropped onto the window
    (`ondropfiles`) or picked with ＋ all go to a tray above the text, each with ✕. A pasted
    bitmap arrives as raw RGBA and is encoded to PNG before upload. Pasting copied *files*
    (a video copied in a file manager) needs `rinch-clipboard` to offer file lists, which it
    doesn't yet ([rinch#3092](https://github.com/joeleaver/rinch/issues/3092)).
  - Uploads start at once, to the account's home provider with `target` set to the provider
    the message goes to (§5.8), and show their progress; Send waits for them. The provider's
    `maxUploadBytes` is checked before uploading. Attaching a file takes it as it is then:
    one edited on disk afterwards, at the same path, is sent as it was when attached. To
    send the edited file, take it off the tray and add it again. A video's poster frame, when Postrinch can
    take one, goes up with it as the `thumbnail` part.
  - Files are read, and a pasted picture encoded, off the window's thread. Each joins the
    message it was meant for, or none if that is gone; Send waits for those being read too.
    Ctrl+V with text on the clipboard pastes the text, and Ctrl+Shift+V pastes text only.
  - What is being written goes to the place it was begun for, whatever is opened or sent
    since; only "Posting to ▾" on that composer changes it. Where the view's places are
    several accounts', it says which posts (_as @account_), and so do ▾'s places and the view
    panel's: two accounts in one group see the same channels.
  - What a provider refused can be given up from the message's ⋯: a post goes, and an edit
    or a delete leaves the message as it was.
  - Enter in the text sends; Shift+Enter starts a new line.
- **The article and memo editor** opens in the main pane:
  - Article or Memo, and where it goes (▾ lists the places that allow that kind).
  - Article: a cover, a title, tags, and the body in rinch's rich-text editor
    (`rinch-editor-core` already reads and writes Markdown), with pictures and videos placed
    at the caret. The editor has an image node but no video node, and Markdown has no video
    syntax: the node is [rinch#3091](https://github.com/joeleaver/rinch/issues/3091), and how inline media is referenced in a body goes into
    spec question 14.
  - Memo: plain text, sent as `text/plain`, with pictures and files under it. A memo carries
    no title (spec §5.3, re-ofscp#68) and the editor gives it no tags.
  - Drafts save as you type and are listed in Drafts (`social_drafts.rs`,
    `ui/social_drafts.rs`): articles and memos, and replies and messages left unsent in a
    composer, newest first, each with its kind, where it goes (or "no place yet"), when it
    was saved, its title and first words ("Reply · Rust Audio › # general · to Mira" for a
    reply), and an article's cover drawn small (64×48) from the draft's kept bytes.
    Choosing an article or memo opens it in the editor beside the list; one emptied is
    deleted as it saves, and leaves the list. Choosing a reply or message opens its place
    (and the thread or post a reply answers) with the composer there holding it
    (`social_drafts_open.rs`); what was being written there is kept as a draft of its own.
    ✕ on a row (shown while it is hovered or chosen, where its date is) asks in the row,
    Discard rightmost with Keep to its left, then deletes the draft and its uploads, also
    one that can no longer be opened (its place left, or the message it answers gone), and
    empties the editor or composer holding it.
    ✎ New post in Drafts starts one with where it goes still to choose. Preview shows the
    post exactly as a reader will see it.
  - Publish is the rightmost button.
- **Editing a published post** uses the same editor (`social_writer_edit.rs`): ✎ on one's
  own article or memo opens it with its kind and place fixed ("Editing your article in
  <place> as @account · published <when>"). Changes are kept in the store as they are
  typed ("Changes kept HH:MM"), as a draft naming the post (`SocialDraft::edits`), so ✎ on
  the post brings them back, also after the window was closed. Drafts does not list them:
  they are the post's, not something new. Readers see them only once Save (rightmost, with
  Discard changes to its left, which asks first) queues them as an edit through the outbox,
  which takes the draft and its uploads; Discard changes deletes the draft, and so does the
  post being deleted or its place going. Changes to a post that can no longer be edited are
  not kept again (`CommandError::NotEditable`): the editor closes and the window says so. Its files already up are drawn from their provider
  (`social_writer_posted.rs`); files added upload as they are added, as a new post's do.

### Crates

| Crate | Holds | New? |
|---|---|---|
| `postrinch-sync-core` | What every sync engine shares, moved out of `postrinch-sync` unchanged: `SecretStore`, `Keychain`, `MemorySecrets`, the Linux default-keyring step, `Backoff`. | new (extracted) |
| `ofscp-core` (re-ofscp repo) | The protocol with no I/O, shared with the re-ofscp server: identifiers and dmId, the canonical string and Ed25519 signing (client side too), the WS-auth string, serde wire types, and the WebSocket frames. A pinned git dependency; see *Shared with re-ofscp*. | dependency |
| `postrinch-ofscp` | The transport on top of `ofscp-core`, with no store and no Postrinch types. `http/`: a signed reqwest client per provider (discovery, sign-in and device keys, endpoints, media upload with progress, problem-details errors, 503 retry, clock offset); `ws/`: the socket (challenge auth, ping, close codes, subscribe/resume, correlation). | new |
| `postrinch-ofscp-fake` | A fake provider on loopback for tests, like `postrinch-mailtest`: several providers at once, signatures checked as the spec says, switchable faults. | new, tests only |
| `postrinch-social` | The sync engine: accounts and sign-in, a session per (account, provider), first sync, live events, resume and backfill, scrolling back, the outbox, media upload and fetch, private-message merging, mention scanning. | new |
| `postrinch-store` | New types (below), a format bump, and the reads and writes. | changed |
| `postrinch-render` | `social.rs`: plain text linkified; Markdown through `pulldown-cmark`; HTML through `rinch_html::clean` and the picture policy, as mail is; mentions marked. | changed |
| `postrinch-commands` | `social/`: views, places, pages, threads, search, drafts, posting and changes (into the outbox), read markers, follows, the profile. | changed |
| `postrinch-agents`, `postrinch-mcp` | `social_tools.rs` and its wire calls. | changed |
| `postrinch` | The modes rail, the Social mode, the composer and editor, the add-account steps, the settings page, notices. | changed |
| `postrinch-cli` | `add-ofscp`, `ofscp sync`, `ofscp post`, for development. | changed |

- **Why a separate engine crate:** `postrinch-sync` is shaped by mail (passes on a timer,
  IMAP IDLE) and is already large, while OFSCP keeps sockets open to many providers. The two
  share only the keychain and backoff, hence `postrinch-sync-core`. The app starts
  `Social::keep_connected` on the same sync thread and tokio runtime as `keep_in_sync`.
- **Shared with re-ofscp (agreed 2026-11-26):** one I/O-free, wasm-safe crate, `ofscp-core`,
  lives in the re-ofscp repo (`crates/ofscp-core`) and serves both the server and Postrinch.
  Postrinch keeps no copy of it. New protocol wire types go into it, through re-ofscp's own
  sessions: Postrinch sessions never edit re-ofscp, but hand over a patch or file an issue.
  - Postrinch pins it by rev:
    `ofscp-core = { git = "https://github.com/joeleaver/re-ofscp", rev = "0abac08cb91f6baa3b8430aaf2dd7a67e0181d39" }`
    (re-ofscp main 0abac08, v34).
  - That commit holds:
    - identifiers, dmId and signing, with conforming request targets
      (`signing::target`);
    - the REST wire types, the bodies of spec #48 to #50 included, and the registry's
      nineteen error codes, `federation_denied` and `recovery_token_invalid` among them;
    - the WebSocket frames, `ofscp_core::ws`.
  - New since v30 (ad3f34c):
    - calls (§9): the call object, its summary on a channel, now `{state, id?, startedAt?,
      participants?}` (it was `{active, participants}`), `capabilities.calls`, a channel's
      `callLimit`, the signalling types, and the `call.*` commands and events, typed in
      `Command` and `Event` (they came as `Other` before);
    - a notification's message ids moved into its `subject`, which may instead name a missed
      direct call; push data and the notification counts can carry a missed call;
    - blocking and consent to private messages: `capabilities.blocking` and `dmConsent`, and a
      conversation's `consent`;
    - account recovery: `authentication.recoveryEndpoint` and its request bodies.
  - New in v32 (f5ed13e):
    - the error codes `contact_refused`, `dm_refused` and `dm_request_pending` (403) and
      `call_full` and `video_limit` (409). `ErrorCode` is an open enum, so a code newer than
      the pin still reads (as `Other`, its status's code standing in). `said` tells each new
      one in words, and never says why a person refused;
    - blocks and DM settings: `Block`, `BlocksResponse` and `DmSettings`. The live provider
      advertises `capabilities.blocking` but answers `/api/me/dm-settings` 404, with
      `dmConsent` off; the fake serves neither.
  - New in v34 (0abac08):
    - a notification reads its subject by its `type`, and an entry whose fields do not fit
      (a type newer than the pin, say) reads as `NotificationSubject::Other` rather than
      failing its page. Postrinch keeps every entry whole, so such an entry is kept and told
      like any other;
    - a call summary of the shape before v31 (`{active, participants}`) reads again, as its
      state with no participants;
    - `said` words `recovery_token_invalid` without saying why, as the provider does not;
    - `call.participant` carries `resumed` on the `updated` a resume sends. It is a join like
      any `updated`: it replaces the participant kept;
    - a group's `avatar` (and on its create and update requests; an update leaves it out
      unless it changes it, as `null` clears it), and `ProviderInfo.icon`. Postrinch shows
      neither yet, and blocks no one, so a block's `409` on racing an unblock does not arise.
  - Postrinch's engine takes part in calls with these (below, "Taking part in calls"); the
    window doesn't yet. Blocking and consent it uses none of. Its fake provider advertises no
    calls, blocking or consent unless a test asks (`FakeProvider::host_calls`, which hosts
    `mesh` or `sfu` calls, rings direct calls and serves §9.6's moderation); otherwise it
    answers every call command `bad_request`, as a provider hosting no calls.
  - Frame rules (spec #27, merged as spec main 24af593; re-ofscp decision 0016):
    - Sending: every frame is written with `id`, `type`, `ts` and `data`. A command needs a
      `ts`, which the caller supplies; `encode` refuses a frame without one.
    - Receiving: a client that gets a malformed known event treats it as a local error and
      never replies. A standard type with missing or non-object `data`, `ping` and `pong`
      included, is such an error, so always send `data: {}`. A `ts` that is not a valid time
      decodes as absent.
  - `ofscp-core` needs rustc 1.99 (`rust-version`); the local stable toolchain is 1.98.1, so
    update it before PR 5.

### Storage (rhypedb)

The same pattern as the calendar: indexed fields for whatever is filtered or sorted on, the
protocol object kept whole as JSON, keys of the form `"<account>\u001f<id>"`, and cascades
when an account is deleted.

| Type | Key | Indexed / linked | JSON |
|---|---|---|---|
| `SocialAccount` | handle | state | profile, settings, `key_id` |
| `SocialProvider` | domain | — | discovery document, capabilities, clock offset, whether it has sent `federation_denied` |
| `SocialGroup` | acct + group URI | account, provider | group, my role, how it was found, notices |
| `SocialPlace` | acct + channel URI or dmId | account, group (optional), kind, followed, last activity | channel or conversation, resume cursors, read marker, notices (channels) |
| `SocialView` | view id | order | name, places and groups, filters, read as, where replies show, count |
| `SocialMessage` | acct + place + message id | place, author, type, created, parent, deleted, `mentions_me`, unread | — (small scalars only) |
| `SocialMessageContent` | as message | `search_text @fulltext` | the message whole, reactions summed |
| `SocialLastPosted` | as place | — (scalars: when the account last posted there, and that message's key) | — |
| `SocialMedia` | acct + provider + attachment id | URL, blob hash, fetched | mime, size, width, height, duration, poster |
| `SocialDraft` | draft id | account, place, updated | kind, title, Markdown body, tags, cover, attachments (local files and uploaded ones) |
| `SocialDraftUpload` | draft id + file | account, draft | the file, the place it was uploaded for, when, and the Attachment or why it failed |
| `SocialNotification` | acct + id | account, created, read | the notification |
| `SocialOutbox` | acct + client id | account, place, seq | the change (post, reply, edit, delete, react, read marker, follow, DM pointer, group pointer, profile), whether tried, attempts, last error, whether refused |

- Messages stay small (mail's rule, and the same guard test). Media bytes live in the blob
  store.
- **History:** a place keeps the newest page when first seen, everything live after that, and
  older pages when you scroll (decided; see *Scrolling back*). Its cursors say where the next
  older page starts (`older`), or that the beginning is here (`complete`), for each provider
  that holds messages of it. Both go with the place when it is left, and with the last of its
  messages when they are forgotten.
- Presence and typing indicators are kept in memory only.
- The pending outbox is laid over every read, so a message being sent shows up, and sync never
  undoes a pending change.

### Sync engine (`postrinch-social`)

- **Sessions:** one per (account, provider) that hosts something the account keeps. The home
  provider always has one, and so does every provider with a joined group or a followed
  channel.
  - Reconnects back off from 0.5 s, doubling to 30 s, with jitter.
  - Close code 4003 marks the account as needing to sign in. Close code 4001 retries.
- **After every reconnect:** subscribe each place with its stored cursor. A `truncated`
  answer means a REST backfill. The home session also reads private conversations,
  notifications, read markers and follows again.
  - **A place's run:** what ids are here doesn't say where a gap is. A post of the person's own
    is kept from its answer, whatever was missed before it; a newest page may be above a gap;
    an edit may be of a message never read. So each provider's side of a place is one small state
    machine (`postrinch_store::Side`), the only owner of what is known: nothing; that the
    provider knows nothing of it (`404`); that it was read and is empty; or its *run*, the
    newest and oldest message of what is here with none missing between, with the cursor events
    resume from and what is below. Callers tell it what happened (a page, a walk, an event, a
    refusal), each with the side as it was when asked, and it decides what counts. Its *stamp*
    changes whenever what followed on from it no longer does. A session follows on from a stamp
    once a replay is whole or its backfill counted, for as long as its subscription lasts, and
    an event of a side that has that stamp raises the run's top (a private message comes
    subscribed or not, so one from before its place's `subscribed` doesn't: the replay may have
    yet to close a gap before it). Pages scrolled back to lower the bottom; a newest page or a
    backfill that meets the run joins it. Any other message is a stray: shown, and passed over.
    A side of which nothing is known begins again from its newest page; what was here is fetched
    again on scrolling. (Store format 5. From format 4 no run is kept: 0.1.39 could begin one
    above messages it was missing, which nothing kept tells from a whole run, so every side with
    one begins again, as does one that may have missed messages since, one that says it is empty
    or not there while a message of the place is here, and a place whose cursors don't read.
    Only a side found empty, or not there, with none of the place's messages here is kept. A
    place whose whole record doesn't read is left untouched with its messages: passed over by
    lists, search, syncs and events, and never written over by a sync. Its scalar fields still
    say its kind, group and whether it is followed, so it goes by its id wherever one that reads
    would: leaving its group, unfollowing it, removing it or its account; one listed is not
    taken for gone. Starting the conversation again, or a private message or `dm.conversation`
    coming to it, repairs it: the provider's record is written in its place, both sides begin
    again, and it is read up to the newest of its messages read (with none read, the oldest), so
    nothing counts as read that wasn't. Format 9 forgets every run once more, as 0.1.40 to
    0.1.42 kept those of 0.1.39 when they upgraded its stores: each side with one begins again
    from its newest page, and all else stays. A view showing several places then shows nothing
    older than the most recent of their newest pages until scrolling back fetches it again, as
    after a first sync.) Removing messages forgets how far the place was
    read before the first of them goes, and the place's record goes last, so an interrupted
    removal leaves nothing that claims what is gone.
    A page read before events came to a side with no run begins none, and a newest page or a
    walk has to have a message in common with the run to join it (but for a walk to the run it
    started from): the run may have been begun meanwhile, or the place left and joined again. A
    side whose pages had no messages has an empty run, which the first new message or the first
    page with messages below begins.
  - A place with no cursor is backfilled too. A backfill walks pages newest first until it
    reaches the run, so nothing missed is left out. It keeps them once it got there. One that
    failed part-way, or went out of reach there, keeps nothing and is tried again; the place's
    cursor doesn't move meanwhile. A place out of reach from the first page isn't tried
    again by itself: the next refresh or connection does, and until then its cursor waits too,
    as does a place known to be empty. A conversation nothing is kept of that answers `404` is
    taken for one nothing was written in, and has all from its first message on; as it may also
    have been out of reach, only a page says that nothing is below that message.
  - A newest page read above a gap sets no cursor, so that the gap is backfilled.
  - Pages are read again only for places with no cursor. The rest resume from it.
  - A 4003 from a provider other than home is checked with home, the only judge of the key.
    While home still accepts the key, the session retries.
- **Calls:** a call channel's call is kept live
  (`live/calls.rs` reads the events, `live/call_record.rs` keeps them). `call.started`,
  `call.participant` and `call.ended` (§9.8), typed in ofscp-core's `Event`, change the
  `call` of the channel's kept record, the channel's call summary `{state, id?, startedAt?,
  participants?}` (§9.1), and tell `LiveEvent::Place`, which the window reloads on. A call
  started replaces the call kept, unless it is that same call, whose participants are then
  kept as they are; a join (or a participant's media changing) to a
  call other than the one kept is of a new call, its start missed; a participant leaving, or a
  call ending, that is not of the call kept is late word of one already over, and changes
  nothing; nor does a participant leaving `ended`, as the `call.ended` that follows clears
  the call (§9.8). `call.started` also keeps who began the call, as `startedBy` in that `call` (no
  summary says it), until the call ends. A channel read again whose summary names the same
  call keeps it. Direct calls (§9.7) are not kept. A summary of the older protocol
  (`{active, participants}`, before re-ofscp a537abd) has no `state` and counts as no call
  known, until the channel is read again. A call event is kept holding the account, as a sync
  is, so a sync running meanwhile cannot write the channel as it was over it. Call events have
  no cursor, so what a socket misses is never replayed: home's
  session reads every place again when it reconnects (its refresh), and any other provider's
  session `GET`s that provider's call channels kept here once it has subscribed them.
- **Taking part in calls** (`postrinch-social/src/calls/`; the media, which flows outside
  OFSCP, is `postrinch-calls`, below):
  - Where: a call channel's call is hosted by the channel's provider; a private
    conversation's direct call by the callee's home (§9.7). Either person may be the callee, so
    for a conversation on two providers both homes are read (`GET /api/dms/{dm}/call`): the call
    is the one going at either, joined there (at one's own home without `to`); with none, a call
    anew rings the other person at theirs; with one at each (both called at once), the active
    one, else the one glare keeps. A home that cannot be read gives way to the other when that
    has the call; with no call at the other, the read fails. `Social::call_place` reads the host's `capabilities.calls`
    from its discovery document each time, and `join_call` refuses a host without calls, or
    without `directCalls` for a conversation (`SocialError::NoCalls`).
  - The line: each participation has a socket of its own to the host (`calls/line.rs`), not
    the account's live session, so joining a call on another provider needs no session there,
    and a drop of one never disturbs the other. `call.join` is acknowledged before the call's
    events (§9.3); the line reads its socket up to that acknowledgement, so nothing before it
    is taken for this participation. A pure model (`calls/model.rs`) applies each
    `call.participant` and `call.ended` to the snapshot `call.joined` carried, and tells
    `CallNews`. A participant's own `left` with `ended` waits for the call's `call.ended`,
    which says why and who; its own `left` with `moved` waits for `call.moved`.
  - Drops: the host suspends the participation for its grace (§9.3, at most 30 s). The line
    tells `Dropped` and comes back with backoff (`calls/line/comeback.rs`) to the same
    participation, and only that: a `resume` naming an ended session joins anew (§9.3), which
    would start a call in an empty channel, ring the other person of a direct call again
    (§9.7), answer a ring that is not this call, switch out the user's other device that took
    the call over, or put back a user a moderator removed (§9.6). Each try connects and
    authenticates first, then reads the call over REST and joins at once, so little can change
    between the two. The rule (`comeback/rule.rs`), in order: no call or another call ends the
    participation `CallEnd::NotBack(CallEnded)`; the call holding the session is resumed; the
    call holding the user under another session ends it `NotBack(Elsewhere)`; otherwise
    (removed, or past the host's grace, which the host does not tell apart) `NotBack(Out)`.
    After the join: one that came to another call is left at once (`CallEnded`); a new session
    in a channel's call is left (`Out`); a new session in the same direct call is kept
    (`Resumed { kept: false }`), as there only another device of the user's ends the session
    while the call goes on, the join took the call back in one swap that keeps role and state,
    and leaving would end the call for the other person too. The media layer then reads `me()`
    again before sending a camera (§9.5). Otherwise `Resumed { kept: true }`. A host busy or
    unavailable (`too_many_requests`, `service_unavailable`) is tried again after its
    `retryAfter`; any other refusal ends `Lost`, and so does 30 s without coming back. What is
    left of the race between the read and the join needs a join that only resumes, which OFSCP
    does not have yet.
  - `CallHandle`: `update` (deafening sends `muted` too, and unmuting while deafened
    undeafens, as a host refuses `deafened` without `muted`, §9.5), `signal` (no answer on
    success; a refusal arrives as `CallNews::SignalRefused`, known by its `correlationId`
    among the signals sent: the line takes each signal's frame id before sending it,
    `Connection::next_id`/`send_as`, and an `error` for anything else is not a signal's),
    `leave` (should the connection fail before `call.left`, the line still stops, and the host
    ends the participation after its grace). Dropping the last handle leaves.
  - Rings: home's live session holds each `call.ring` (`live/ringing.rs`, `calls/rings.rs`)
    and tells `LiveEvent::Ringing`; the callee joining on any device, or the call's
    `call.ended`, tell `LiveEvent::RingEnded` (answered, declined, cancelled, missed, gone).
    Rings are replayed on authenticate (§9.7), and each held ring is read again after a
    reconnect; one that cannot be read is let go, as the host's replay of what still rings
    is read after it. `answer_call` reads the ring's call at its host and joins it there, and
    refuses (`CallOver`) a ring that is over, leaving at once should the join come to another
    call begun since; `decline_call` sends `call.decline` on
    a socket of its own. Glare (§9.7) is the caller's: `yields_to_ring` says which side
    gives way.
  - Moderation (§9.6) is over REST: `moderate_call` (server mute or deafen, remove, move) and
    `end_call`. A refusal on a call's socket reads as the same refusal over REST would
    (`Problem::from_ws`), so `said` words `call_full`, `video_limit`, `dm_refused`,
    `dm_request_pending`, `too_many_requests` and the rest as it does for REST.
  - The media (`postrinch-calls/src/call/`, on rinch-rtc): `CallMedia::start` takes a
    joined call's handle and news and keeps its peer connections, on the window's thread,
    where rinch-rtc's peers live. A task on sync's runtime reads the news and hands each to
    that thread (`run_on_main_thread`); what the media sends goes back through one ordered
    channel to a task holding the handle (`bridge.rs`). The window reads a `CallView` (one's
    own state, each participant's state, tracks, speaking and connection, the line, notices)
    whenever `on_change` says it changed, and acts with `set_muted`, `set_deafened`,
    `set_camera`, `switch_microphone`, `dismiss` and `leave`.
    - Roles (§9.4): in `mesh` a connection per other participant, the newcomer offering and
      the earlier joiner polite; in `sfu` one to `"sfu"`, the client offering first and
      polite, each track it receives someone's by its section's `session` label. Perfect
      negotiation, with §9.3's rules on initial offers, rollbacks and answers from a closed
      connection (`negotiate.rs`). Candidates wait for the description they follow.
    - Recovery (§9.3): while the line is down the media is kept. On one's own resume each pair
      is led back (an ICE restart on a stable connection, otherwise a new one); on a peer's, it
      follows. A connection whose ICE fails restarts ICE, and shows as reconnecting.
    - Own state (§9.5): mute switches the microphone to silence before `call.update`; deafen
      plays no one and mutes. The camera goes out only after the host's yes to `camera: true`
      (409 `video_limit` is told, and the cap `maxVideoTracks` is checked first), and stops
      before `camera: false`, which a line that comes back meanwhile does not send early
      either. A device switch replaces the track, without renegotiating. In
      `mesh`, `serverMuted` and `serverDeafened` are enforced here: one's own microphone
      stops, and nothing plays from a participant a moderator silenced.
    - What native rinch-rtc can't use: `turns:` and TCP TURN servers are left out of its ICE
      configuration (UDP only), and a candidate's `usernameFragment` is dropped (it has none;
      a pair's signals are applied in order). Video's codecs, H.264 and VP8, are built in
      (`docs/calls-codecs.md`). A media failure rinch-rtc reports (`RtcError::Media`) is told
      as `Notice::MediaFailed`.
    - Tests (`postrinch-calls/tests/calls/`) run real rinch-rtc peers on loopback with fake
      devices, signalled through the fake provider, headless: `mesh` with three people, glare,
      a leave, `sfu` against a rinch-rtc peer standing in for the forwarding unit (answer,
      re-offer, crossing offers), own and moderated state, a resume after a dropped socket,
      and video: a drawn camera decoded on the far side in `mesh` and at the unit in `sfu`,
      and a camera turned off while its attach is held (`postrinch_calls::testing`),
      released before `camera: false`. The video tests run twice, each checking the codec the
      camera was sent in: VP8 in `calls`, as rinch-rtc prefers, and H.264 alone in
      `tests/calls_h264` (`rinch_rtc::testing::h264_only`).
- **Duplicates:** delivery is at least once (§7.1). An event that changes nothing that is kept
  is neither written nor reported. A reaction event refetches the message's reactions in
  full, so a repeated one changes nothing.
- **Scrolling back** (`history/`): `Social::fetch_older(actor, place)` fetches the page older
  than what is kept of a channel or a private conversation and keeps it, and says how many
  messages were new, how many of them aren't replies, when the newest was made, and whether
  more may exist. `LiveEvent::Older` tells the same to every window. `has_older` says from the
  store whether to ask at all, and `older_below` the time below which a place's messages may
  be missing, which a list of several places asks for first.
  - **What older means:** below the run, at the cursor kept with it. The page's messages, the next
    cursor and the run's new bottom are written in one step, and nothing is written if the
    place is gone, or its cursor or the run's bottom is no longer what was asked with. The cursor
    events resume from isn't touched, so a gap a backfill has yet to fill is never taken for
    older messages.
  - **No news:** messages scrolled back to are read, move no last activity, and are told only
    by `LiveEvent::Older`. Old mentions are marked but not counted. (A place nothing is kept
    of gets its newest page, unread after its read marker, all of it where it has none.)
  - **One ask for a place at a time.** One made meanwhile gives the same answer; if the one it
    waits for fails or is given up, it goes itself. A failed page leaves the store as it was,
    and `SocialError::worth_retrying` says whether to offer it again. Going offline doesn't
    stop an ask; signing out or leaving the place means its page isn't kept.
  - **Events for messages not here** are dropped, as the page will have the change; so is a
    `dm.message` that is an edit or a delete of one older than the run. While a
    page is on its way they are noted, and written with it, in the same step. A page (older, newest or
    a backfill's) never undoes a newer edit, a delete or the reactions kept.
  - **The end is remembered.** A page without a next cursor is the last. So is a conversation's side that answers `404`, where nothing
    was sent yet, until its first message comes: below that is asked once more. A page with no
    messages but a next cursor is gone past.
  - **Pages without end are no end.** A walk through a place's pages (an ask, a backfill, the
    walk back to a lost cursor, a message read again) that is given a cursor it went on from
    already goes round in a circle, and one past 2,000 pages goes on for ever: neither says
    where the history ends, so the walk fails with `SocialError::EndlessPages` and keeps
    nothing, rather than taking where it stopped for the beginning or walking on. A backfill
    that fails so is tried again later, like any other.
  - **A lost cursor** (none kept, or one the provider answers `400` to) is found again by
    walking back from the newest page to the run's bottom (by `createdAt` alone, if the
    provider no longer has that message). What is in a gap on the way isn't kept.
  - **Replies** are in their place's timeline after what they answer (§7.2), so a thread is
    whole once what it answers is here, and has no paging of its own.
  - **A private conversation across providers** has two histories (§7.4). Each ask goes to the one
    that goes back the least far.
  - **Reactions** of messages scrolled back to aren't fetched, as pages carry messages alone
    (§7.2) and each message's are a request of their own. The same is true of newest pages.
- **Presence** is kept in memory only. It covers the people the account has private
  conversations with and anyone the window asks for. It is watched on the providers the
  account has sessions with, and forgotten when a session ends.
- **Writes are idempotent** (upserts by id).
- **The outbox:**
  - Sends in order, per place. A change that fails for now (the provider can't be reached,
    a `5xx`, a `429`, a `401` from a provider other than home) is tried again with backoff,
    no sooner than a `Retry-After`. The changes after it in its place wait; other places
    go on. Profile changes keep their order the same way, among themselves.
  - A change refused for good (another `4xx`) is kept with the reason, for the person to
    give up. It isn't tried again and holds nothing back.
  - Survives dropped sockets and restarts: the queue is in the store. A change is marked
    tried before its request goes, and every request is signed afresh. A live account
    sends when it goes live, when told there's more, after each session catches up, and on
    its backoff timer.
  - Matches a sent message to the provider's copy by `clientMessageId`. A repeat is answered
    `200` with the first copy, and keeping a copy (the answer, or one arriving on a socket,
    a sync or a backfill first) settles the queued post. Whichever write settles it tells
    `LiveEvent::Sent`, so a post is told sent once. The other changes are idempotent by nature: an edit sets
    the same content, a repeated delete or reaction removal succeeds, a repeated reaction is
    answered unchanged.
  - What the provider answers is kept as live events are: the sent or edited message, the
    tombstone, the message's reactions read again in full. A change the provider has is
    done even when reading back fails: the next live event or sync reads it again.
  - What moves a read marker is under Reading, Unread; moving one asks the outbox to send
    it at once. It is sent only for a place home keeps markers for: a home channel, or a
    conversation up to a message home holds. A follow names a home channel by local id and
    any other by URI; an unfollow names the ref exactly as home lists it.
  - Media is uploaded before the message that carries it (PR 11), to the home provider,
    with `target` naming the provider that will hold the message when that isn't home (a
    remote channel's host, a DM recipient's provider). Each file's Attachment is kept with
    the queued change as it comes back (the change keeps the files as picked), so a retry
    uploads only what isn't up yet; the
    spec's upload is one request, so a file cut off part-way starts again. A failed upload
    holds back its place but isn't an attempt: the change stays untried and can be taken
    back. A file that is gone or may not be read is refused; another read failure is
    tried again. Progress is told as `LiveEvent::Uploading` (each whole percent) and kept
    while it runs (`Social::uploads`). A provider keeps an upload nothing posted for at
    least 24 hours (§5.8), so an upload older than `MediaOptions::upload_fresh` (20 h) is
    made again before the change goes.
  - A draft's files go up as they join the composer's tray, before Send
    (`Social::upload_draft_media`), by the same path, with the same progress events (the
    client id being the draft's id). What came of each is kept with the draft
    (`SocialDraftUpload`), so it survives a restart, and told as `LiveEvent::DraftUpload`;
    `Social::draft_uploads` says how each file stands. Send (`Store::queue_social_draft`)
    hands the files up for the draft's place to the queued post in the same step as the
    draft goes; a file still going up lands on the post when it is up. Each file of a
    change goes up under its own lock, so the outbox waits for a draft's upload still
    running rather than uploading the file again. Taking a file off the tray
    (`Social::cancel_draft_upload`) or discarding the draft (`Social::cancel_draft_uploads`)
    stops its upload and forgets what came of it, unless the draft was sent with the file:
    the upload is then the queued post's, and goes on. An upload is for one account and one
    place: a draft saved for another has the file uploaded again when asked, the one running
    stopped. Saving a draft without a file, or as another account, or removing the draft,
    forgets its uploads in the store as well; removing the account stops them.
- **Media cache:** attachments, thumbnails and avatars are fetched unsigned by their URL,
  checked against a `sha-256` hash when they carry one, and kept in `social-media/`, a blob
  directory of their own beside the main `blobs/` (picked and pasted files to upload stay
  there). The cache is kept to `MediaOptions::cache_bytes` (1 GiB by default), evicting
  what was used longest ago; bytes no record names go at once. A record is keyed by its
  issuer (the author's home, which took the upload) and id; a hit by record or by hash is
  served without fetching, and concurrent asks fetch once. An avatar is kept as the user's
  `@handle` at their home and served for `MediaOptions::avatar_ttl` (24 h) before the
  profile is read again; the picture is fetched again only when the profile names
  another. The window asks for a person's picture as it shows them (`social_faces.rs`):
  the engine reads it as one of the accounts here, one at the person's own provider
  first (`Social::fetch_avatar_seen`), and the window draws it at face size, keeping
  the letter on their colour until it comes and where there is none.
  `postrinch-cli ofscp send` and `ofscp avatar` drive both from the command line.
  - The profile is sent home, its new picture uploaded first (row 14). Notices settings are queued but not sent yet (row 22).
- **Private messages:** sending goes to the recipient's provider, then the pointer is written
  at home (best effort). A reply whose parent is held by the other side names that provider
  in `reference.provider`, as parents are keyed by (provider, id); one held by the
  recipient's provider leaves it out. Edits and deletes go to the provider holding the
  message by its federation path, reactions to its `/api/dms` path. Reading merges both providers by `createdAt`. Each message lives only with its
  recipient (§7.4), and ids are unique only per provider (§2.2), so one held at the other
  person's provider is stored under its URL there (`https://{provider}/api/dms/{dmId}/messages/{id}`,
  its reply parent likewise); one held at home keeps its id, which home's read marker names.
  The holder is always the recipient's home, the participant who isn't `author`. A page's
  messages are held by the provider that served it. A copy served by another provider (a
  live `dm.message`, a `DmConversation.lastMessage` preview) is keyed by the holder derived
  from its author. A Web Push DM's `messageId` is in the pushing provider's id space, which is
  the holder's. Reactions and edits on messages sent to another provider come from subscribing to the `dmId`
  there.
- **Mentions:** the home provider's notifications cover home channels. For every place,
  Postrinch also marks `mentions_me` from the messages it syncs, using the spec's mention
  syntax (§10.1). That is the design, not a stopgap: it is local and needs nothing from the
  provider. What the spec lacks (question 8) is a notification for a remote mention that
  reaches the person's other clients.
- **Unread:** the provider's read markers at home; local markers elsewhere.
  - A place with no marker has nothing read: what comes there, live, by a sync or by
    scrolling to its newest page, is unread, but for the person's own messages.
  - What a place has when first seen counts as read only for a channel elsewhere, which has no
    read state but the one kept here (§7.7), and, when the account is added, for a place at a
    home provider that keeps no markers. A channel elsewhere is first seen when its newest page
    is first reached, not when it is kept: one kept while its provider was out of reach has
    its history read once reached. One reached empty, or with a message of it here, was seen.
  - Read markers and notification settings are optional (§7.7, §10.2, §12). A home without
    them answers `404`, and the account is added and synced all the same: places read by their
    own markers, a marker moved here is done once kept here, and settings kept before stay.
  - Once home has given markers to a sync, or taken one moved, the account remembers that it
    keeps them (`SocialAccount::keeps_read_markers`, never taken back). A place or message
    gone is answered `200` (§7.7), so from such a home a `404` to moving a marker is a fault
    of the moment: a move that has not failed before is tried again, holding back the place's
    later changes. A `404` to a move that has failed before (for any reason) gives it up as
    done, so a home that stopped keeping markers holds nothing back for long.
  - A `404` can also be a fault of the moment. So the places where adding the account took
    what was there as read are kept as guesses (`SocialAccount::read_guessed`). Once home gives
    markers, each guessed place reads as its marker says, whatever was read here meanwhile, and
    one home lists no marker for reads as nothing read. This happens after the place's newest
    page is kept, so a marker naming a message not yet here is never taken as older than all
    of it; a place out of reach stays a guess until a sync reaches it. It errs toward unread.
  Showing a place's messages whole marks them read: a tab, or "All" of a view without
  filters. A message shown with "N replies" stands for the replies under it, so their
  newest unread is marked too. As the marker is up to a time, that also marks the place's
  older unread messages, replies in other threads among them, as showing the newest
  message does. Mentions, and a view with "Only" filters or kinds, mark nothing, since a marker
  is per place and up to a time, and would take the messages they don't show with it. A
  thread open beside a stream marks only where its view does.
- **Groups on other providers** are kept as pointers at home (`/api/me/groups`, updated live
  by `groups.updated`), so a new computer finds them.
- **When a group is the person's no longer (§5.7).** A sync forgets a group, its pointer at
  home, its channels and their messages only on:
  - a 404 whose `errorCode` is `not_found`, to `GET /api/groups/{id}`;
  - a 403 whose `errorCode` is `forbidden` there, from a provider this client has received
    `federation_denied` from, in answer to a signed request or an `authenticate`. Before
    that it may be the provider's federation policy, which says nothing of the membership.
    That it was received is kept with the provider in the store (`sends_federation_denied`);
  - the person missing from the complete member list, read for a group home doesn't list
    whose provider sends no `membership`. A list without an end (a cursor that comes back,
    pages past the most a walk follows, `LiveOptions::walk_pages`, or a walk longer than
    `LiveOptions::member_walk_time`) isn't complete, and leaves the group as it is. The walk
    holds the account's sync, so that group's list isn't walked again for
    `LiveOptions::walk_backoff` (remembered while the app runs), a sync the person starts
    included. So a list too long to walk in that time never shows the person gone from it:
    the group stays, unconfirmed, until its provider sends `membership` or home lists it;
  - for a group at home that home's list leaves out: `forbidden` or `not_found` from the
    group or its member list. Home lists every member it has, and its policy isn't for its
    own users, so the answer only agrees with the list.

  Anything else keeps the group as it is, pointer and messages included: a 403 or 404 with no
  code (a proxy's) or another one, `federation_denied`, and any refusal from another route.
  The code is the answer's own (`Problem::says`), never the one the status stands for
  (`Problem::is`). So a channel list that can't be read leaves the channels kept, a followed
  channel goes only on its own 404 `not_found`, and neither that nor `access_revoked` touches
  the group. A 404 `not_found` to our own `leave` means the person has left.
- **A group that can't be confirmed.** A group kept as joined that a sync had to keep without
  reading it (a refusal other than those above, to the group or its member list, for a group
  home doesn't list by membership) is marked `unconfirmed` in the store. All channels shows it
  as Not confirmed, and its panel offers Remove from list alone, never Leave: the provider
  can't be asked. The next sync that reads it clears the mark. A group home lists is never
  marked, as home's list is the answer.
- **Leaving and removing (§5.7, `joining/leave.rs`).** `Social::leave_group` sends
  `POST /api/groups/{id}/leave` directly, as a join is sent, not through the outbox: a
  refusal is always the person's to read. A 409 is the owner's (`OwnerCannotLeave`), said in a
  sentence of its own with the provider's words. Once left, home's pointer is dropped (for a
  group elsewhere), then the group and its channels are forgotten here as a sync forgets them
  (`forget_group`); followed channels stay, apart from it. Each view drops the group and the
  forgotten channels, and stays, even empty. If home won't drop the pointer, the group is kept
  and the person is told to leave again (`LeftButListed`): a second leave is answered 404
  `not_found`, which counts as left, and finishes it. `Social::remove_group` tells no one: it
  drops home's pointer and forgets the group the same way. If home refuses, nothing is
  forgotten.
- **Joining (PR 24):** an invite link is `https://{provider}/invite/{token}` (§5.6), so it
  names the provider holding the group and redeeming needs nothing else; the window shows that
  provider before anything is sent. A group joined, by link or by asking an open group, is
  kept at once as the person's (`GroupFound::Member`) and the account synced; it is kept even
  when reading the group fails, with nothing more known of it until the next sync reads it.
  The sync writes the pointer at home for a group elsewhere, and writes it again whenever a
  group kept as joined is missing from home's list but its own provider still says the person
  is a member: a pointer that fails to go is never lost, and redeeming again isn't needed (a
  single-use invite answers 409 even to a member). The provider says so by the group's
  `membership`, or, when it leaves that out (it need not send it, §5.5), by listing the person
  among the members. A group asked to join is kept as `Asked`; the sync asks its provider each
  time and keeps it as joined once the person is let in. Where `membership` is left out, a
  request to a public group elsewhere reads one page of the members a sync, going on from there
  the next time, so being let in is found within about as many syncs as the list has pages (the
  place is kept with the group, so a restart doesn't lose it); one at home reads none, as home
  lists every group it has the person in. A join answered 403 is `InviteOnly` only when the
  group can be read and takes members by invite; otherwise it is `JoinRefused`, with the
  provider's words. A 403 on reading the group leaves it asked (a group closed to outsiders
  keeps its pending requests, §5.7); only a 404 `not_found` drops it, keeping the channels of
  it followed, which go only on their own 404. A group of a channel followed without
  joining is kept as `Followed`, so All channels can name it and offer Join. Neither has a
  session of its own. Making, listing and revoking invites and answering requests ask the
  group's provider and keep nothing. The invite and request lists are paged per §7.2, newest
  first (re-ofscp#43, settled 2026-11-27). `Social::join_group` takes an optional message for the
  managers (`JoinCreate`). Its longest length is the provider's to set (§5.7), so none is kept
  here: one too long is the provider's 400, with its reason, and asks nothing.
  What the person reads of any failure is `postrinch_social::said` (said.rs): a plain sentence by
  what it means, never a status, a code or the HTTP library's text. A refusal (a `4xx` but 401,
  408 and 429) says what was refused, the provider's own words after it in quotes: "<provider>
  does not allow this: “<its words>”." `federation_denied` says the provider does not take
  requests from the person's provider; a `429` or `503` says it is busy and, from its
  `Retry-After`, when to try again. The outbox keeps that sentence for a change not sent; the
  error itself (`Display`, with status and code) goes to the log. The window's own failures (the
  commands', files') read the same way (`social_said.rs`).
- **Joining in the window:** All channels lists every group the accounts know, with Join, Ask
  to join, or what there is to say; a channel opens there, in place of the list, and All
  channels in the sidebar goes back to it. "Join with a link…" shows the link's provider, and
  the account it joins as, before anything is sent. Once in, a banner offers the channel and
  "Add to a view…", which opens the view panel with the group in it, kept at once. Ask to
  join opens an optional note to the managers in the group's row (`social_ask.rs`), kept with
  the provider's reason when it is refused. While a request (or a link) is on its way, Cancel is
  Close: it cannot be taken back, and a refusal after that shows in the title bar until it is
  settled (DESIGN.md, "What the window says of an action"); a link's is kept by its account
  alone, and never with the link. ✎ on a
  group the person is in, or is kept as in, opens its panel, in the right pane where the view panel opens: requests
  to join for those who manage or moderate it, invites for managers alone, and Revoke asks first; for anyone
  else, where they stand. At its foot, in red, Leave group, or Remove from list for a group not
  confirmed (design/mockups/ofscp-leave-group.html). Either asks first, at the foot, with Cancel and the
  confirming button rightmost; while a leave is sent Cancel is Close, and a refusal after that shows in the
  title bar. Once done the panel closes and a banner says so once. The panel asks the provider each time it
  opens, and so is the count of people asking, when All channels opens; nothing of either is
  kept, and an invite's link is shown once. The roles an invite may give are member, admin and
  the group's own `roles`: a provider refuses any other (§5.6).

### Agents (MCP)

**Every action in Social is an agent tool (Joe: "everything"):**
- Reads: views, places, pages, threads, search, conversations, mentions, drafts.
- Writing: drafts, posts, replies, private messages, reactions, edits, deletes.
- Read markers, follows, joining, and the views themselves.

Everything a third party wrote goes under `untrusted`. A name from a provider goes out through
`postrinch_model::plain_name`: control characters as U+FFFD and no bidi controls, since an
agent reads it as data and does not lay it out.

**Anything that speaks for the person to others is a proposal** (decided), as with mail's
`propose_message`: posts, replies, private messages, reactions, edits and deletes of
published messages, joining, and follows. Each opens in Postrinch with the agent's reason
and goes out only when the person presses its button. Local changes apply at once: drafts,
read markers, and the person's views.

**What is built (step 23).** In `postrinch-agents` (`social*.rs`) and `postrinch-mcp`
(`social_tools.rs`, `social_write_tools.rs`):
- **Reads:** `list_social_accounts`, `list_social_views`, `list_social_places`,
  `list_social_conversations`, `list_social_messages` (a page of a view or a place, with an
  `older` cursor), `read_social_thread`, `search_social` and `list_social_drafts`.
- **Proposals:** `save_social_draft` writes a post, reply or private message as a social
  draft carrying `proposal {agent, reason}`. It waits in Drafts, a notice says "<agent>
  proposed a post", and it opens in the editor or composer under a banner naming the
  agent, with its reason (`ui/social_proposal_banner.rs`). Nothing goes until the person
  presses Publish or Send. An agent changes or discards (`discard_social_draft`) only its
  own proposals, and only until the person saves one: the person's save marks it taken over,
  and from then its words are theirs (judged in the store in one step with each write). The
  proposal still names the agent, so the banner stays.
- **Local changes:** `mark_social_read` (with the channel's twins), `save_social_view` and
  `delete_social_view`.
- **Scoping:** an agent sees the social accounts Settings › Agents gives it ("Only these
  accounts" lists social accounts apart from mail ones). Another account, and its places,
  views and drafts, answers exactly as one that does not exist. A removed social account
  is taken from every agent: when it is removed, when it is added again, and at start.
- **Not yet:** reactions, edits and deletes of published messages, follows and joining.
  Each needs a Confirm surface of its own, as they are not drafts (Overboard, backlog).

## Build order: one PR each

Each PR is a reviewable unit with its tests, and merges after an independent review and green
CI. Rows marked *spec* depend on the spec changes above, all merged on 2026-11-26.

| # | PR | Needs |
|---|---|---|
| 1 | Modes rail for the whole window; the sidebar's Mail \| Calendar switch removed | — |
| 2 | `postrinch-sync-core` extracted (no behaviour change) | — |
| 3 | ~~`postrinch-ofscp` core~~: done in re-ofscp as `ofscp-core` (*Shared with re-ofscp*); Postrinch's copy (#42) closed unmerged | — |
| 4 | `postrinch-ofscp-fake`, on `ofscp-core` | 3 |
| 5 | `postrinch-ofscp` transport on `ofscp-core`: signed HTTP, discovery, sign-in and device keys, media upload (*spec*, question 16), WebSocket | 3, 4 |
| 6 | Store: the social types, a format bump | — |
| 7 | Render: social content (plain, Markdown, HTML), mentions (*spec*, question 14) | — |
| 8 | Engine I: add, sign in again, sign out; first sync; CLI | 2, 5, 6 |
| 9 | Engine II: live sessions, resume and backfill, read markers, notifications, mentions, presence | 8 |
| 10 | Engine III: the outbox (chat messages, edits, deletes, reactions, read, follow) (*spec*, question 28) | 9 |
| 11 | Engine IV: media, both ways (upload with progress, fetch and cache, avatars) (*spec*, question 16) | 10 |
| 12 | Engine V: private messages (live reactions and edits on sent ones: *spec*, question 6) | 10 |
| 13 | Commands: `social/` (views, places, pages, threads, search, drafts, changes, profile) | 6, 7 |
| 14 | Window: add account, settings page, profile and avatar | 8, 11, 13 |
| 15 | Window: Social mode, views in the sidebar, the view panel, tabs | 1, 13 |
| 16 | Window: streams (older pages on scroll), threads, the composer (paste, drop, tray, uploads) (uploads: *spec*, question 16) | 10, 11, 15 |
| 17 | Window: pictures and video (inline, full size, rinch-video), file cards | 11, 16 |
| 18 | Window: lists and the reader, Home | 15, 17 |
| 19 | Window: private messages | 12, 16 |
| 20 | Editor: articles and memos, drafts, preview, publishing (*spec*, question 1) | 13, 17 |
| 21 | Replies and attachments on posts sent (*spec*, question 1) | 16 |
| 22 | Notices and unread counts, on the rail too | 9, 15 |
| 23 | Agents: the social tools (proposals open in the composer, editor and private messages) | 13, 16, 19, 20 |
| 24 | Joining: invite links, join requests, All channels | 10, 15 |
| 25 | Demo seed, visual tests, interop CI, DESIGN.md | 17, 19, 20 |

- **In parallel from the start:** 1, 2, 3, 6 and 7, plus any further spec questions with the oracle.
- **After 15:** 22 and 24 (once 9 and 10 are in); 18 once 17 is in. 23 comes after the
  composer, editor and private messages (16, 19, 20).
- **In no row yet:** the profile mockup's presence select and "Privacy…" button. Row 14 sends
  the name, the about line and the picture; those two first need the engine to set presence
  and to read and write the privacy settings.
- **Packaging:** libmpv is built by Postrinch (`tools/libmpv/`) for Linux and Windows and
  carried inside the window's program, so updates bring it (DESIGN.md, "Video"). macOS has
  none yet, as it has no release.
- **Rinch issues** (rinch is a git dependency, never edited here): a video node in
  `rinch-editor-core`, and file lists in `rinch-clipboard`.

## Tests

- **Protocol:** tested in `ofscp-core`, not here. Its tests check the spec's signing vectors and
  dmId example, and that every REST and WebSocket sample round-trips. Postrinch adds tests
  for its own transport and for the fake provider, below. A protocol case Postrinch finds
  missing goes to re-ofscp as a patch or an issue.
- **Against the fake provider:**
  - sign-in and key registration, with signatures checked by the fake;
  - reconnect and resume; `truncated` followed by a backfill; duplicate events;
  - a `503`, and a group change's `429`, retried with a fresh signature; close 4003; clock
    skew;
  - a signed target URL parsing would change, sent as written, refused `400` before the
    signature is checked;
  - two providers, for a remote group and for a private conversation;
  - the outbox retried after a dropped socket and after a restart;
  - an upload interrupted part-way; media fetched once and then served from the cache.
- **Store and commands:** like the mail tests, including the guard that keeps messages small,
  cascades, and drafts surviving a restart.
- **Window:** social accounts in the demo seed, and visual tests for the rail, streams, the
  editor and media (`ui/social_visual_tests.rs`, `ui/social_visual_media_tests.rs`, in the
  per-PR tier). rinch's headless harness keeps no pixels (rinch#3200), so they check what is
  laid out and drawn: each part inside the window at a size, not hidden by its style or an
  ancestor's, apart from its neighbours, and its text in a visible colour with ink in its
  face (`ui/social_visual_checks.rs`). To try the window by hand,
  `cargo run -p postrinch-ofscp-fake --example serve -- <dir>` runs a fake provider with Ada and a group, writes its certificate
  to `<dir>/root.pem` and prints Ada's actor; a window started with `SSL_CERT_FILE` naming the
  system's roots plus that certificate adds Ada as any account is added.
- **Interop:** `#[ignore]`d tests (`crates/postrinch-ofscp/tests/interop`) against real
  providers, run by `tools/ofscp-interop.sh` in the landing tier (docs/merging.md): Forumall,
  two instances, for one provider and for federation between them (joining, the socket,
  posting and a private message at the other provider), and re-ofscp, for one provider, with
  an account invite made for the run. The providers' revs are pinned in
  `tools/ofscp-interop.pin`.

## Decisions (Joe, 2026-11-26)

1. **v1 scope:** as proposed, but organized by the person's views across providers, like
   mail, not by provider or group. Also in the first wave: full multimedia (pictures, videos,
   drag and drop, pasting pictures and videos, avatars), and writing memos, articles, replies
   and attachments, pushed through the spec with the oracle.
2. **Calls:** a later wave (rinch already has WebRTC: `rinch-rtc`, `rinch-av`).
3. **Postrinch is a first-class tool for writing memos and articles.** Replies and attachments
   too. The spec gets fixed for them; the client doesn't work around it.
4. **The mode is called Social.** A modes rail at the far left replaces the Mail | Calendar
   switch.
5. **A separate account type.**
6. **Agents: everything**, with anything that speaks for the person to others as a
   proposal the person sends, as mail does.
7. **Forumall is a start, not the interop target;** the spec is pushed as Postrinch is built.
8. **History:** the newest page, then live, with older pages on scroll (a stream's window:
   *Reading*; the engine: *Scrolling back*).

Slack and Discord are the inspiration for the window, not something to copy.
