//! A small in-memory archive provider for the search's tests, beside the
//! fake place ([`crate::fake`]): the members of each archive, and the
//! error a listing or a read answers with, so the walk and the skips are
//! tested without the archive crate, which this crate may not know. It
//! never touches a disk.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex};

use diroxide_core::{Entry, EntryKind, Place};
use diroxide_vfs::{
    AttributeChange, Capabilities, FileWriter, OpContext, Provider, Registry, VfsError, WriteMode,
};

use crate::fake::{Fake, WHEN};

/// The archives by place text, their members, and the errors asked for.
#[derive(Debug, Default)]
pub struct FakeArchives {
    members: Mutex<BTreeMap<String, BTreeMap<String, Vec<u8>>>>,
    list_errors: Mutex<BTreeMap<String, VfsError>>,
    read_errors: Mutex<BTreeMap<String, VfsError>>,
    listed: Mutex<Vec<String>>,
}

impl FakeArchives {
    /// No archives yet.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The registry of `fake` with these archives serving the places
    /// inside its `.zip` files.
    pub fn registry(self: &Arc<Self>, fake: &Arc<Fake>) -> Registry {
        let mut registry = fake.registry();
        registry.set_archive(Arc::clone(self) as Arc<dyn Provider>);
        registry
    }

    /// Puts a member into the archive at `archive`: "week1/notes.txt".
    pub fn member(&self, archive: &Place, path: &str, bytes: &[u8]) {
        self.members
            .lock()
            .unwrap()
            .entry(archive.to_string())
            .or_default()
            .insert(path.to_owned(), bytes.to_vec());
    }

    /// Makes every listing inside the archive answer with an error.
    pub fn refuse_list(&self, archive: &Place, error: VfsError) {
        self.list_errors
            .lock()
            .unwrap()
            .insert(archive.to_string(), error);
    }

    /// Makes reading one member answer with an error.
    pub fn refuse_read(&self, archive: &Place, path: &str, error: VfsError) {
        self.read_errors
            .lock()
            .unwrap()
            .insert(format!("{archive}!{path}"), error);
    }

    /// The archives listed so far, by place text.
    pub fn listed(&self) -> Vec<String> {
        self.listed.lock().unwrap().clone()
    }

    fn split(place: &Place) -> Result<(String, String), VfsError> {
        place
            .archive()
            .map(|(archive, member)| (archive.to_string(), member.to_owned()))
            .ok_or(VfsError::NotFound)
    }
}

fn file(name: &str, bytes: &[u8]) -> Entry {
    let kind = if name.ends_with(".zip") {
        EntryKind::Archive
    } else {
        EntryKind::File
    };
    Entry::new(name, kind)
        .with_size(bytes.len() as u64)
        .with_modified(WHEN)
}

impl Provider for FakeArchives {
    fn scheme(&self) -> &str {
        "archive"
    }

    fn capabilities(&self, _: &Place) -> Capabilities {
        Capabilities::read_only()
    }

    fn list(&self, place: &Place, ctx: &OpContext) -> Result<Vec<Entry>, VfsError> {
        ctx.check()?;
        let (archive, folder) = Self::split(place)?;
        self.listed.lock().unwrap().push(archive.clone());
        if let Some(error) = self.list_errors.lock().unwrap().get(&archive) {
            return Err(error.clone());
        }
        let members = self.members.lock().unwrap();
        let members = members.get(&archive).ok_or(VfsError::NotFound)?;
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let mut folders = BTreeSet::new();
        let mut entries = Vec::new();
        for (path, bytes) in members {
            let Some(rest) = path.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((name, _)) => {
                    if folders.insert(name.to_owned()) {
                        entries.push(Entry::new(name, EntryKind::Folder));
                    }
                }
                None => entries.push(file(rest, bytes)),
            }
        }
        Ok(entries)
    }

    fn stat(&self, place: &Place, ctx: &OpContext) -> Result<Entry, VfsError> {
        ctx.check()?;
        let (archive, member) = Self::split(place)?;
        let members = self.members.lock().unwrap();
        let members = members.get(&archive).ok_or(VfsError::NotFound)?;
        match members.get(&member) {
            Some(bytes) => Ok(file(place.name().unwrap_or_default(), bytes)),
            None => Ok(Entry::new(
                place.name().unwrap_or_default(),
                EntryKind::Folder,
            )),
        }
    }

    fn read(&self, place: &Place, ctx: &OpContext) -> Result<Box<dyn Read + Send>, VfsError> {
        ctx.check()?;
        let (archive, member) = Self::split(place)?;
        if let Some(error) = self.read_errors.lock().unwrap().get(&place.to_string()) {
            return Err(error.clone());
        }
        self.members
            .lock()
            .unwrap()
            .get(&archive)
            .and_then(|members| members.get(&member))
            .map(|bytes| Box::new(Cursor::new(bytes.clone())) as Box<dyn Read + Send>)
            .ok_or(VfsError::NotFound)
    }

    fn write(
        &self,
        _: &Place,
        _: WriteMode,
        _: &OpContext,
    ) -> Result<Box<dyn FileWriter>, VfsError> {
        Err(VfsError::unsupported("archive", "write"))
    }

    fn create_dir(&self, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::unsupported("archive", "make folders"))
    }

    fn rename(&self, _: &Place, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::unsupported("archive", "rename"))
    }

    fn remove(&self, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::unsupported("archive", "remove"))
    }

    fn set_attributes(
        &self,
        _: &Place,
        _: &AttributeChange,
        _: &OpContext,
    ) -> Result<AttributeChange, VfsError> {
        Err(VfsError::unsupported("archive", "change attributes"))
    }
}
