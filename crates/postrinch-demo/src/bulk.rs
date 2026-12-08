//! The bulk store: the demo store plus thousands of made-up conversations,
//! for measuring the window at the volume of a real mailbox (memory, list
//! and search speed) without anyone's real mail.
//!
//! `postrinch-demo --bulk N` adds N conversations over the last two years
//! to both demo accounts, in about these shares:
//!
//! - 40% conversations between people: 1 to 8 plain-text messages, some
//!   with a PDF or a photo attached;
//! - 35% newsletters: HTML in table layouts with inline styles, a logo
//!   sent inline (`cid:`) and 5 to 13 pictures from the web;
//! - 20% notifications: short HTML with an inline logo;
//! - 5% letters showing 1 to 4 photos inline, 1600×1200 JPEGs.
//!
//! Pictures from the web point at `--pictures-base` (by default
//! `https://pictures.example`, which never answers). With
//! `--pictures-dir`, every picture they name is also written there under
//! its path, so a local web server can serve them, and the senders whose
//! pictures should load go in the window's settings (`pictures_from`).
//! Everything comes from a fixed seed: two runs write the same mail.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::DemoResult;
use crate::accounts::{
    BILLS, INBOX, INVOICES, PRIMARY, PROMOTIONS, READ_LATER, SOCIAL, TO_REVIEW, UPDATES,
};
use crate::bulk_pictures::Pictures;
use crate::bulk_text::{self, Picture};
use crate::clock::ago;
use crate::people::{
    BANK, CASA_AZUL, DANA, DENTIST, FIELD_NOTES, FIGMENT, FOLIO, GROCER, INES, JONAH, LEDGERLY,
    LIBRARY, MARCUS, MAYA, NEIGHBORS, NURSERY, OLLIE, OUTFITTERS, PAPER_CRANE, PRIYA, Person, RAIL,
    RIDGELINE, RUTH, SAM_HOME, SAM_WORK, SOURDOUGH, THEO, TRACKLIGHT, TRAILMATES, TYPE_TALK, WATER,
};
use crate::threads::{Attachment, MessageSpec, ThreadSpec, msg, thread};

/// How a bulk store is made.
#[derive(Debug, Clone)]
pub struct Bulk {
    /// How many conversations to add.
    pub threads: usize,
    /// Where pictures from the web are, without a trailing `/`.
    pub pictures_base: String,
    /// Where to write the pictures from the web, if anywhere.
    pub pictures_dir: Option<PathBuf>,
}

impl Bulk {
    pub fn new(threads: usize) -> Self {
        Self {
            threads,
            pictures_base: "https://pictures.example".to_owned(),
            pictures_dir: None,
        }
    }
}

/// The people the bulk mail is between, and the senders of newsletters and
/// notifications, per account (home, work).
const FRIENDS: [&[Person]; 2] = [
    &[RUTH, JONAH, MAYA, DANA],
    &[THEO, INES, PRIYA, OLLIE, MARCUS],
];
const NEWSLETTERS: [&[Person]; 2] = [
    &[
        FIELD_NOTES,
        SOURDOUGH,
        GROCER,
        OUTFITTERS,
        NURSERY,
        TRAILMATES,
        NEIGHBORS,
    ],
    &[FIGMENT, TYPE_TALK, RIDGELINE, FOLIO],
];
const NOTIFIERS: [&[Person]; 2] = [
    &[BANK, WATER, RAIL, LIBRARY, PAPER_CRANE, CASA_AZUL, DENTIST],
    &[LEDGERLY, TRACKLIGHT],
];

/// Two years, in minutes.
const SPAN_MINUTES: u64 = 2 * 365 * 24 * 60;

/// How many different pictures the newsletters' web pictures are drawn
/// from, per size: enough that a day's reading rarely meets one twice.
const WEB_POOL: u64 = 1500;

/// A small, fixed pseudo-random sequence (SplitMix64): the bulk store must
/// come out the same on every run, and needs no better randomness.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (`n` > 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// A number in `[0, 1)`.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// Makes the bulk conversations one at a time, so a large store is never
/// held in memory at once.
pub struct Generator {
    bulk: Bulk,
    rng: Rng,
    pictures: Pictures,
    made: usize,
    /// Copies made so far, so each picture is a file of its own.
    copies: u64,
    written: HashSet<String>,
}

impl Generator {
    pub fn new(bulk: Bulk) -> Self {
        Self {
            bulk,
            rng: Rng::new(0x5eed_2026),
            pictures: Pictures::default(),
            made: 0,
            copies: 0,
            written: HashSet::new(),
        }
    }

    /// The senders whose pictures from the web the window should load.
    pub fn picture_senders() -> Vec<&'static str> {
        NEWSLETTERS
            .iter()
            .flat_map(|s| s.iter().map(|p| p.address))
            .collect()
    }

    fn copy(&mut self) -> u64 {
        self.copies += 1;
        self.copies
    }

    /// A web picture's URL, written to the pictures folder when there is one.
    fn web_picture(&mut self, width: u32, height: u32) -> DemoResult<Picture> {
        let n = self.rng.next() % WEB_POOL;
        let path = format!("p/{width}x{height}/{n}.jpg");
        if let Some(dir) = &self.bulk.pictures_dir
            && self.written.insert(path.clone())
        {
            let bytes = self.pictures.photo(width, height, n, n);
            write_file(&dir.join(&path), &bytes)?;
        }
        Ok(Picture::Web(format!("{}/{path}", self.bulk.pictures_base)))
    }

    fn next_thread(&mut self) -> DemoResult<ThreadSpec> {
        let side = self.rng.below(2);
        let account = if side == 0 { SAM_HOME } else { SAM_WORK };
        let start = self.rng.next() % SPAN_MINUTES + 60;
        let roll = self.rng.below(100);
        let spec = if roll < 40 {
            self.conversation(side, account, start)
        } else if roll < 75 {
            self.newsletter(side, account, start)?
        } else if roll < 95 {
            self.notification(side, account, start)
        } else {
            self.photo_letter(side, account, start)
        };
        Ok(spec)
    }

    /// Whether a thread is still in the inbox: about half are archived.
    fn labels(&mut self, category: &'static str, extra: Option<&'static str>) -> Vec<&'static str> {
        let mut labels = Vec::new();
        if self.rng.chance(50) {
            labels.extend([INBOX, category]);
        }
        labels.extend(extra);
        labels
    }

    fn conversation(&mut self, side: usize, account: Person, start: u64) -> ThreadSpec {
        let friend = self.rng.pick(FRIENDS[side]);
        let extra = self.rng.chance(10).then_some([READ_LATER, TO_REVIEW][side]);
        let labels = self.labels(PRIMARY, extra);
        let mut spec = thread(account, &bulk_text::subject(&mut self.rng), &labels);
        let count = 1 + self.rng.below(8);
        let mut at = start;
        for n in 0..count {
            let (from, to) = if n % 2 == 0 {
                (friend, account)
            } else {
                (account, friend)
            };
            let text = bulk_text::letter(&mut self.rng, to.name, from.name);
            let mut m = msg(from, &[to], ago(at as i64), &text);
            if self.rng.chance(8) {
                m = m.attach(Attachment::new(
                    "notes.pdf",
                    "application/pdf",
                    &crate::pdf::document(&["Notes", "From the meeting."]),
                ));
            } else if self.rng.chance(5) {
                let copy = self.copy();
                let photo = self.pictures.photo(1600, 1200, self.rng.next(), copy);
                m = m.attach(Attachment::new("photo.jpg", "image/jpeg", &photo));
            }
            if n + 1 == count && self.rng.chance(20) {
                m = m.unread();
            }
            spec = spec.msg(m);
            at = at.saturating_sub(5 + self.rng.next() % 600).max(1);
        }
        spec
    }

    fn newsletter(&mut self, side: usize, account: Person, start: u64) -> DemoResult<ThreadSpec> {
        let sender = self.rng.pick(NEWSLETTERS[side]);
        let category = if self.rng.chance(60) {
            PROMOTIONS
        } else {
            UPDATES
        };
        let labels = self.labels(category, None);
        let logo_cid = format!("logo{}@bulk.demo", self.copy());
        let logo = self.pictures.logo(seed_of(sender.address));
        let hero = self.web_picture(600, 300)?;
        let articles = (0..4 + self.rng.below(9))
            .map(|_| self.web_picture(184, 184))
            .collect::<DemoResult<Vec<_>>>()?;
        let (html, text) = bulk_text::newsletter(
            &mut self.rng,
            sender.name,
            &Picture::Inline(logo_cid.clone()),
            &hero,
            &articles,
        );
        let mut m = msg(sender, &[account], ago(start as i64), &text)
            .html(&html)
            .attach(Attachment::inline("logo.png", "image/png", logo, &logo_cid));
        if self.rng.chance(30) {
            m = m.unread();
        }
        Ok(thread(account, &bulk_text::subject(&mut self.rng), &labels).msg(m))
    }

    fn notification(&mut self, side: usize, account: Person, start: u64) -> ThreadSpec {
        let sender = self.rng.pick(NOTIFIERS[side]);
        let extra = self.rng.chance(30).then_some([BILLS, INVOICES][side]);
        let labels = self.labels(UPDATES, extra);
        let cid = format!("logo{}@bulk.demo", self.copy());
        let logo = self.pictures.logo(seed_of(sender.address));
        let (html, text) = bulk_text::notification(&mut self.rng, &Picture::Inline(cid.clone()));
        let m = msg(sender, &[account], ago(start as i64), &text)
            .html(&html)
            .attach(Attachment::inline("logo.png", "image/png", logo, &cid));
        thread(account, &bulk_text::subject(&mut self.rng), &labels).msg(m)
    }

    fn photo_letter(&mut self, side: usize, account: Person, start: u64) -> ThreadSpec {
        let friend = self.rng.pick(FRIENDS[side]);
        let labels = self.labels(SOCIAL, None);
        let text = bulk_text::letter(&mut self.rng, account.name, friend.name);
        let mut files = Vec::new();
        let mut cids = Vec::new();
        for i in 0..1 + self.rng.below(4) {
            let copy = self.copy();
            let cid = format!("photo{copy}@bulk.demo");
            let bytes = self.pictures.photo(1600, 1200, self.rng.next(), copy);
            files.push(Attachment::inline(
                &format!("IMG_{i:04}.jpg"),
                "image/jpeg",
                bytes,
                &cid,
            ));
            cids.push(cid);
        }
        let html = bulk_text::photo_letter(&mut self.rng, &text, &cids);
        let mut m: MessageSpec = msg(friend, &[account], ago(start as i64), &text).html(&html);
        for file in files {
            m = m.attach(file);
        }
        thread(account, &bulk_text::subject(&mut self.rng), &labels).msg(m)
    }
}

impl Iterator for Generator {
    type Item = DemoResult<ThreadSpec>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.made == self.bulk.threads {
            return None;
        }
        self.made += 1;
        Some(self.next_thread())
    }
}

/// A seed from a sender's address, so each sender keeps its own logo.
fn seed_of(address: &str) -> u64 {
    address.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn write_file(path: &Path, bytes: &[u8]) -> DemoResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_as_many_as_asked_and_the_same_each_time() {
        // All of each thread: its words, people, dates, labels and the
        // bytes of its files (by a checksum, as photos are large).
        let threads = |n| {
            Generator::new(Bulk::new(n))
                .map(|t| {
                    let t = t.unwrap();
                    let messages: Vec<_> = t
                        .messages
                        .iter()
                        .map(|m| {
                            let files: Vec<_> = m
                                .attachments
                                .iter()
                                .map(|f| (&f.name, f.mime, &f.content_id, fnv(&f.bytes)))
                                .collect();
                            format!(
                                "{:?}",
                                (&m.from, &m.to, &m.cc, &m.at, &m.body, m.unread, files)
                            )
                        })
                        .collect();
                    format!(
                        "{:?}",
                        (&t.account, &t.subject, &t.labels, t.starred, messages)
                    )
                })
                .collect::<Vec<_>>()
        };
        let a = threads(40);
        assert_eq!(a.len(), 40);
        assert_eq!(a, threads(40));
    }

    /// FNV-1a of `bytes`.
    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    #[test]
    fn a_bulk_store_seeds() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("postrinch");
        let plain = crate::seed(&dir.path().join("plain"), &jiff::Zoned::now()).unwrap();
        let seeded = crate::seed_with(&root, &jiff::Zoned::now(), Some(Bulk::new(60))).unwrap();
        assert_eq!(seeded.threads, plain.threads + 60);
        assert!(seeded.messages > plain.messages + 60);
        // And they are in the store: the inboxes hold the ones not archived.
        let inbox = |root: &std::path::Path| {
            let commands =
                postrinch_commands::Commands::new(postrinch_store::Store::open(root).unwrap());
            let inbox = postrinch_commands::Folder::Everywhere(postrinch_model::SystemLabel::Inbox);
            commands.list_threads(&inbox, None, 0, 1).unwrap().total
        };
        assert!(inbox(&root) > inbox(&dir.path().join("plain")) + 10);
    }

    #[test]
    fn writes_the_web_pictures_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut bulk = Bulk::new(30);
        bulk.pictures_base = "http://127.0.0.1:9/".trim_end_matches('/').to_owned();
        bulk.pictures_dir = Some(dir.path().to_owned());
        for spec in Generator::new(bulk) {
            let spec = spec.unwrap();
            for m in &spec.messages {
                if let crate::threads::Body::Html { html, .. } = &m.body {
                    for url in html.split("src=\"http://127.0.0.1:9/").skip(1) {
                        let path = &url[..url.find('"').unwrap()];
                        assert!(dir.path().join(path).is_file(), "{path} not written");
                    }
                }
            }
        }
    }
}
