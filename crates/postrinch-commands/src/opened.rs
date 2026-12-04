//! The copies of mail given to other programs: an attachment opened in the
//! app the system has for it, a message opened in the browser. They are
//! kept in the cache, in a folder for the store and in it one for each
//! account, so they can go with the account.
//!
//! A copy may be open in the other program when its account is removed.
//! On Linux and macOS it is deleted all the same, and the program keeps
//! what it has open. Windows will not delete a file a program holds open:
//! that one stays, and goes at the next start, or the next removal, after
//! the program lets go of it.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use postrinch_model::{EmailAddress, ProviderMessageId};
use postrinch_store::{SocialAccount, Store, social_account_key};
use sha2::{Digest, Sha256};

use crate::{Commands, received_name};

/// Held while a copy is made, and while those of accounts that are gone
/// are deleted: none is made for an account between its removal and that.
static COPIES: Mutex<()> = Mutex::new(());

/// Where a store's copies are.
pub struct Opened {
    store: Store,
    /// `opened` in Postrinch's cache, shared by every store.
    cache: PathBuf,
    /// The store's own folder in it.
    folder: PathBuf,
}

impl Commands {
    /// Where the copies given to other programs are kept.
    pub fn opened(&self) -> io::Result<Opened> {
        Opened::of(&self.store)
    }
}

impl Opened {
    /// The store's copies, in this person's cache.
    pub fn of(store: &Store) -> io::Result<Self> {
        let cache = dirs::cache_dir()
            .ok_or_else(|| io::Error::other("this system has no cache folder"))?
            .join("postrinch")
            .join("opened");
        Self::within(store, cache)
    }

    /// The store's copies, in `cache`.
    pub fn within(store: &Store, cache: PathBuf) -> io::Result<Self> {
        let root = fs::canonicalize(store.root())?;
        let folder = cache.join(format!("s-{}", name_for(&root.to_string_lossy())));
        Ok(Self {
            store: store.clone(),
            cache,
            folder,
        })
    }

    /// Make a copy for another program to open, which it cannot change:
    /// what it changed would be lost with the cache. Refused once the
    /// account is removed.
    pub fn keep(
        &self,
        account: &EmailAddress,
        message: &ProviderMessageId,
        name: &str,
        bytes: &[u8],
    ) -> io::Result<PathBuf> {
        let _copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
        let here = self.store.account(account).map_err(io::Error::other)?;
        if here.is_none() {
            return Err(io::Error::other(format!("{account} is not here any more")));
        }
        let of = self.account_folder(account)?;
        self.write(&of, &folder_for(&message.0), name, bytes)
    }

    /// [`Opened::keep`], of a file a social message carries: the one its
    /// `issuer` knows as `id`.
    pub fn keep_social(
        &self,
        actor: &str,
        issuer: &str,
        id: &str,
        name: &str,
        bytes: &[u8],
    ) -> io::Result<PathBuf> {
        let _copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
        let account = self.store.social_account(actor).map_err(io::Error::other)?;
        let Some(account) = account else {
            return Err(io::Error::other(format!("{actor} is not here any more")));
        };
        // Ids are the sender's to choose, and tell files apart by case.
        let file = format!("f-{}", name_for(&format!("{issuer}\u{1f}{id}")));
        self.write(&social_folder(&account), &file, name, bytes)
    }

    /// The copy, in folder `file` of the account's folder `of`.
    fn write(&self, of: &str, file: &str, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let dir = self.folder.join(of).join(file);
        self.refuse_links(&dir)?;
        fs::create_dir_all(&dir)?;
        let path = dir.join(received_name(name));
        write_read_only(&path, bytes)?;
        Ok(path)
    }

    /// The folder of an account's copies: another one once it is removed
    /// and added again, so what was in use at the removal still goes.
    fn account_folder(&self, account: &EmailAddress) -> io::Result<String> {
        let mark = self.store.added_mark(account).map_err(io::Error::other)?;
        Ok(format!("a-{}-{mark:016x}", name_for(&account.key())))
    }

    /// An error if a folder of `dir`, from `opened` on, is a link to one
    /// elsewhere: what is there would not be ours to write or to delete.
    fn refuse_links(&self, dir: &Path) -> io::Result<()> {
        for folder in dir.ancestors() {
            match fs::symlink_metadata(folder) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    let what = format!("{} is not a folder of Postrinch's", folder.display());
                    return Err(io::Error::other(what));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            if folder == self.cache {
                break;
            }
        }
        Ok(())
    }

    /// Delete the copies of accounts that are not here. Returns how many
    /// files stayed, as a program on Windows had them open.
    pub fn sweep(&self) -> io::Result<usize> {
        let _copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
        let mut here: HashSet<String> = self
            .store
            .accounts()
            .map_err(io::Error::other)?
            .iter()
            .map(|a| self.account_folder(&a.address))
            .collect::<io::Result<_>>()?;
        let social = self.store.social_accounts().map_err(io::Error::other)?;
        here.extend(social.iter().map(social_folder));
        self.refuse_links(&self.folder)?;
        let mut left = 0;
        for entry in entries(&self.folder)? {
            if !here.contains(&*entry.file_name().to_string_lossy()) {
                left += remove(&entry.path());
            }
        }
        Ok(left)
    }

    /// Delete the copies versions of Postrinch before this module made,
    /// which do not say whose they are: the folders beside the stores', and
    /// the pages in `temp`. Returns how many files stayed, as for
    /// [`Opened::sweep`].
    pub fn sweep_old(&self, temp: &Path) -> io::Result<usize> {
        let _copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
        self.refuse_links(&self.cache)?;
        let mut left = 0;
        for entry in entries(&self.cache)? {
            // They were named by a message id's letters and digits, as no
            // store's folder is.
            if is_old_name(&entry.file_name().to_string_lossy()) {
                left += remove(&entry.path());
            }
        }
        for entry in entries(temp)? {
            let name = entry.file_name();
            let old = name
                .to_str()
                .and_then(|n| n.strip_prefix("postrinch-"))
                .and_then(|n| n.strip_suffix(".html"))
                .is_some_and(is_old_name);
            if !old || !entry.file_type()?.is_file() || !is_old_page(&entry.path()) {
                continue;
            }
            match fs::remove_file(entry.path()) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                // Another person's, in a temporary folder all share.
                #[cfg(unix)]
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                Err(_) => left += 1,
            }
        }
        Ok(left)
    }
}

/// What is in a folder; nothing if it is not there.
fn entries(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Delete a file, or a folder with what is in it. Returns how many files
/// could not be deleted.
fn remove(path: &Path) -> usize {
    match try_remove(path) {
        Ok(left) => left,
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        Err(e) => {
            tracing::warn!("{} stays for now: {e}", path.display());
            1
        }
    }
}

fn try_remove(path: &Path) -> io::Result<usize> {
    // Never through a link.
    if !fs::symlink_metadata(path)?.is_dir() {
        writable(path)?;
        return fs::remove_file(path).map(|()| 0);
    }
    let mut left = 0;
    for entry in entries(path)? {
        left += remove(&entry.path());
    }
    if left == 0 {
        fs::remove_dir(path)?;
    }
    Ok(left)
}

/// Let a copy be replaced, or on Windows deleted.
fn writable(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_file() && metadata.permissions().readonly() {
        let mut permissions = metadata.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

fn write_read_only(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if path.exists() {
        writable(path)?;
    }
    fs::write(path, bytes)?;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions)
}

/// A name that stands for `text`, without saying it.
fn name_for(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The folder of a social account's copies: another one once it is removed
/// and added again (by when it was added), so what was in use at the
/// removal still goes, as of a mail account ([`Opened::account_folder`]).
fn social_folder(account: &SocialAccount) -> String {
    let name = name_for(&social_account_key(&account.actor));
    // One added before that was kept has always had the one folder.
    match account.added {
        Some(added) => format!("o-{name}-{added:016x}"),
        None => format!("o-{name}"),
    }
}

/// A folder name for a message's id: its letters and digits.
fn folder_for(message: &str) -> String {
    let name: String = message
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(64)
        .collect();
    if name.is_empty() {
        "message".into()
    } else {
        name
    }
}

/// Whether the file begins as every page those versions made did.
fn is_old_page(path: &Path) -> bool {
    const BEGINS: &[u8] = b"<!doctype html><html><head><meta charset=\"utf-8\"><title>";
    let mut begins = [0; BEGINS.len()];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut begins))
        .is_ok_and(|()| begins == BEGINS)
}

fn is_old_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
#[path = "opened_tests.rs"]
mod tests;
