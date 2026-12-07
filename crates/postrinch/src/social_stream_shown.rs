//! How a stream reads, after the Social mockup's stream and thread: the
//! messages oldest first under a line for each day, a run of one author's
//! messages under one name, the time each was written, "N replies", who
//! wrote it, and what the person may do to it. Pure, so it is tested
//! without a window (social_stream_shown_tests.rs).

use crate::social_said::sentence;
use crate::social_stream::MessageAt;
use jiff::Zoned;
use jiff::tz::TimeZone;
use postrinch_commands::SocialItem;
use postrinch_store::{ReactionSum, SocialMessage, social_account_key};

/// Messages by one author this close together read as one run.
const RUN_MS: i64 = 5 * 60_000;

/// A message as the loader hands it to the stream: its body cleaned and
/// ready to show, and, in a view's "All", the place it is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub item: SocialItem,
    /// The body as HTML (`postrinch-render`'s social `render`).
    pub html: String,
    /// "Group › # channel" in a view of several places; `None` otherwise.
    pub place: Option<String>,
    /// The pictures and files under the body.
    pub media: Vec<crate::social_media::Media>,
    /// In a thread, who wrote the reply it answers ("↩ to Priya"), when
    /// that is not the message the thread begins with.
    pub answering: Option<String>,
}

impl Shown {
    pub fn message(&self) -> &SocialMessage {
        &self.item.message
    }

    /// A key that changes whenever what the message shows does, so a
    /// keyed list draws it again then and only then.
    pub fn key(&self) -> String {
        let place = self.place.as_deref().unwrap_or_default();
        let answering = self.answering.as_deref().unwrap_or_default();
        format!(
            "{}|{}|{place}|{answering}",
            item_key(&self.item),
            hash(&self.html)
        )
    }
}

/// A key that changes whenever what `item` holds does, but not when it is
/// read: nothing shows whether it is, and showing it marks it so.
pub fn item_key(item: &SocialItem) -> String {
    let item = read_aside(item.clone());
    let m = &item.message;
    let all = serde_json::to_string(&item).unwrap_or_else(|_| format!("{item:?}"));
    format!("{}|{}|{}|{}", m.account, m.place, m.id, hash(&all))
}

/// `item` without whether it, or a reply to it, is read: for what shows it
/// without saying so. A keyed list draws a row again when its data changes
/// as well as its key, which would lose what the person was doing in it
/// (an open ☺) as it is marked read.
pub fn read_aside(mut item: SocialItem) -> SocialItem {
    item.message.unread = false;
    item.newest_unread_reply = None;
    item
}

/// One line of a stream: a day's heading, `label` saying which day `date`
/// is ("Today"), or a message, `cont` when it goes on a run of its
/// author's and so shows no name or face.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Day {
        date: jiff::civil::Date,
        label: String,
    },
    Message {
        shown: Box<Shown>,
        cont: bool,
    },
}

impl Row {
    /// A key that names what the row is, and changes when what it shows
    /// does. A day's heading is its date: keyed by its label alone, the
    /// heading that said "Today" last night is the one that says it this
    /// morning, further down, and the keyed list moves it there, which can
    /// leave later rows above it (rinch#2129). Named by its date, nothing
    /// in a stream ever moves: a row comes, goes, or is drawn again.
    pub fn key(&self) -> String {
        match self {
            Row::Day { date, label } => format!("day|{date}|{label}"),
            Row::Message { shown, cont } => format!("{}|{cont}", shown.key()),
        }
    }
}

/// The stream's rows for `shown`, oldest first: a day's heading before
/// the first message of each day, and each message marked as going on the
/// one before when the same author wrote both in the same place within a
/// few minutes.
pub fn rows(shown: &[Shown], now: &Zoned) -> Vec<Row> {
    let tz = now.time_zone();
    let mut out = Vec::with_capacity(shown.len() + 4);
    let mut last: Option<(&Shown, jiff::civil::Date)> = None;
    for s in shown {
        let m = s.message();
        let Some(day) = date_of(m.created, tz) else {
            continue;
        };
        let new_day = last.is_none_or(|(_, d)| d != day);
        if new_day {
            out.push(Row::Day {
                date: day,
                label: day_heading(day, now),
            });
        }
        let cont = !new_day
            // A reply listed apart shows by itself, under its own line.
            && !s.item.apart
            && last.is_some_and(|(prev, _)| {
                let (apart, prev) = (prev.item.apart, prev.message());
                !apart
                    && same_author(prev, m)
                    && prev.place == m.place
                    && !prev.deleted
                    && !m.deleted
                    && m.created.saturating_sub(prev.created) <= RUN_MS
            });
        out.push(Row::Message {
            shown: Box::new(s.clone()),
            cont,
        });
        last = Some((s, day));
    }
    out
}

/// A day's heading: Today, Yesterday, the weekday and date this year, and
/// with the year before that.
pub fn day_heading(day: jiff::civil::Date, now: &Zoned) -> String {
    let today = now.date();
    if day == today {
        "Today".into()
    } else if today.yesterday().is_ok_and(|y| y == day) {
        "Yesterday".into()
    } else if day.year() == today.year() {
        day.strftime("%A %-d %B").to_string()
    } else {
        day.strftime("%A %-d %B %Y").to_string()
    }
}

/// When a message was written, as a stream shows it under its day: the
/// time alone.
pub fn time_of(created: i64, tz: &TimeZone) -> String {
    zoned(created, tz)
        .map(|at| at.strftime("%H:%M").to_string())
        .unwrap_or_default()
}

/// When a message was written, where no day's heading says which day: a
/// thread's first message. "16:10" today, "Yesterday 16:10", "Mon 16:10"
/// this week, then the date.
pub fn when_of(created: i64, now: &Zoned) -> String {
    let Some(at) = zoned(created, now.time_zone()) else {
        return String::new();
    };
    let (day, today) = (at.date(), now.date());
    let time = at.strftime("%H:%M");
    if day == today {
        time.to_string()
    } else if today.yesterday().is_ok_and(|y| y == day) {
        format!("Yesterday {time}")
    } else if day < today && today.since(day).is_ok_and(|s| s.get_days() < 7) {
        format!("{} {time}", at.strftime("%a"))
    } else if day.year() == today.year() {
        format!("{} {time}", at.strftime("%-d %b"))
    } else {
        format!("{} {time}", at.strftime("%-d %b %Y"))
    }
}

/// A message's author as a stream names them: the handle, bold, then the
/// whole address (`@handle@domain`). Without a profile to give a display
/// name, the handle is the name.
pub fn author_names(actor: &str) -> (String, String) {
    let actor = actor.trim_start_matches('@');
    let handle = actor.split_once('@').map_or(actor, |(h, _)| h);
    (handle.to_owned(), format!("@{actor}"))
}

/// The letter on an author's face where it shows no picture
/// (ui/social_face.rs).
pub fn initial(actor: &str) -> String {
    author_names(actor)
        .0
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

/// One of the window's avatar colours for an author, the same each time.
pub fn face_color(actor: &str) -> &'static str {
    const COLORS: [&str; 6] = [
        "#2456b8", "#2f8a55", "#7a4fc2", "#c2621a", "#c2417a", "#1d7f8c",
    ];
    let key = social_account_key(actor);
    let n = key
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    COLORS[n % COLORS.len()]
}

/// "N replies" under a message that has some; nothing for none.
pub fn replies_line(replies: usize) -> Option<String> {
    match replies {
        0 => None,
        1 => Some("1 reply".into()),
        n => Some(format!("{n} replies")),
    }
}

/// Whether the account wrote the message.
pub fn is_mine(m: &SocialMessage) -> bool {
    social_account_key(&m.author) == social_account_key(&m.account)
}

/// Whether ✎ is offered for the message while its edit window is open
/// (§7.1: until `editUntil`, or always when it has none; see
/// social_edit_window.rs): the person's own message, article or memo, sent
/// and not deleted. A message is written again in its composer, a post in
/// the editor (social_writer_edit.rs).
pub fn may_ever_edit(item: &SocialItem) -> bool {
    let m = &item.message;
    let kind = matches!(m.kind.as_str(), "message" | "article" | "memo");
    item.posted && !m.deleted && is_mine(m) && kind
}

/// When the message's provider stops taking edits to it, in milliseconds
/// since the epoch by this computer's clock; `None` when it never does.
/// Its `editUntil` is the provider's time, so it is moved by how far that
/// provider's clock is from this one's (the commands'
/// `social_clock_offset_ms`): a computer whose clock is fast doesn't take
/// ✎ away before the provider stops taking edits.
pub fn edit_until(m: &SocialMessage) -> Option<i64> {
    let until = providers_edit_until(m)?;
    let offset =
        crate::actions::commands().map_or(0, |c| c.social_clock_offset_ms(&m.account, &m.place));
    Some(until.saturating_sub(offset))
}

/// The message's `editUntil`, on its provider's clock.
pub fn providers_edit_until(m: &SocialMessage) -> Option<i64> {
    m.message
        .pointer("/permissions/editUntil")
        .and_then(serde_json::Value::as_str)
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .map(|t| t.as_millisecond())
}

/// Whether the message was changed after it was written.
pub fn edited(m: &SocialMessage) -> bool {
    m.message.get("editedAt").is_some_and(|v| !v.is_null())
}

/// A body with "(edited)" after its last words, as the mockup shows it: in
/// the last paragraph when the body ends with one, else on its own line.
pub fn with_edited(html: String) -> String {
    const NOTE: &str = "<span class=\"smsg-edited\">(edited)</span>";
    let body = html.trim_end();
    for end in ["</p>", "</div>"] {
        if let Some(inside) = body.strip_suffix(end) {
            return format!("{inside} {NOTE}{end}");
        }
    }
    format!("{body}<p>{NOTE}</p>")
}

/// The text a message was written in, to edit it: its content as sent.
pub fn written_text(m: &SocialMessage) -> String {
    m.message
        .pointer("/content/text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// What a message or change still on its way says beside the time: that
/// it is being sent, or why its provider refused it.
pub fn pending_line(item: &SocialItem) -> Option<String> {
    let pending = item.pending.as_ref()?;
    if pending.refused {
        return Some(match &pending.error {
            Some(why) => format!("Not sent. {}", sentence(why)),
            None => "Not sent.".into(),
        });
    }
    if !item.posted {
        return Some(match pending.attempts {
            0 => "Sending…".into(),
            _ => "Sending… (trying again)".into(),
        });
    }
    None
}

/// The change that its provider refused, to give it up.
pub fn refused_change(item: &SocialItem) -> Option<&str> {
    item.pending
        .as_ref()
        .filter(|p| p.refused)
        .map(|p| p.client_id.as_str())
}

/// Whether Delete… is offered: the person's own message, unless it is gone
/// or a post its provider refused, which is given up instead; and, where
/// they `moderate` (§5.2), anyone else's that is not gone.
pub fn may_delete(item: &SocialItem, moderate: bool) -> bool {
    let m = &item.message;
    if m.deleted {
        return false;
    }
    if is_mine(m) {
        item.posted || refused_change(item).is_none()
    } else {
        moderate && item.posted
    }
}

/// A message by what stays the same from its sending on: the person's own
/// by the id it was queued with, as its provider gives it another.
pub fn lasting(item: &SocialItem) -> MessageAt {
    let m = &item.message;
    let mut at = MessageAt::of(item);
    if is_mine(m)
        && let Some(id) = m.message.get("clientMessageId").and_then(|v| v.as_str())
    {
        at.id = id.to_owned();
    }
    at
}

/// The newest message shown in each place that is still unread: what
/// showing them marks read, by account, place and message. A message shown
/// with "N replies" shows the messages under it too.
pub fn to_mark<'a>(
    shown: impl IntoIterator<Item = &'a SocialItem>,
    kept_unread: &[MessageAt],
) -> Vec<(String, String, String)> {
    // Each by where it comes in its place: of one instant, the later by
    // `seq`, not the greater id ("9" is greater than "10" as text).
    let mut newest: Vec<(String, String, (i64, i64, &str))> = Vec::new();
    for item in shown {
        let m = &item.message;
        if !item.posted {
            continue;
        }
        let mut unread = Vec::with_capacity(2);
        if m.unread {
            unread.push((m.created, m.seq, m.id.as_str()));
        }
        if let Some(reply) = &item.newest_unread_reply {
            unread.push((reply.created, reply.seq, reply.id.as_str()));
        }
        let account = social_account_key(&m.account);
        // A place's marker takes everything before it with it, so one
        // message kept unread keeps its place as it is.
        if unread.is_empty()
            || kept_unread
                .iter()
                .any(|k| k.place == m.place && social_account_key(&k.account) == account)
        {
            continue;
        }
        for at in unread {
            match newest
                .iter_mut()
                .find(|(a, p, _)| *a == account && *p == m.place)
            {
                Some((_, _, kept)) => *kept = (*kept).max(at),
                None => newest.push((account.clone(), m.place.clone(), at)),
            }
        }
    }
    newest
        .into_iter()
        .map(|(a, p, (_, _, id))| (a, p, id.to_owned()))
        .collect()
}

/// A reaction's chip: its emoji and count.
pub fn reaction_text(r: &ReactionSum) -> String {
    format!("{} {}", r.key, r.count)
}

/// The reactions offered by ☺: the common ones, as a chat offers first.
pub const QUICK_REACTIONS: [&str; 6] = ["👍", "❤", "😂", "🎉", "🔥", "👀"];

fn same_author(a: &SocialMessage, b: &SocialMessage) -> bool {
    social_account_key(&a.author) == social_account_key(&b.author)
}

fn zoned(ms: i64, tz: &TimeZone) -> Option<Zoned> {
    jiff::Timestamp::from_millisecond(ms)
        .ok()
        .map(|t| t.to_zoned(tz.clone()))
}

fn date_of(ms: i64, tz: &TimeZone) -> Option<jiff::civil::Date> {
    zoned(ms, tz).map(|z| z.date())
}

pub(crate) fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

#[cfg(test)]
#[path = "social_stream_shown_tests.rs"]
mod tests;
