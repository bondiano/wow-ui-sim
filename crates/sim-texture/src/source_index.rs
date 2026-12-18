//! Reusable directory listings, scoped to one manager's ordered roots and binary profile.
//! Requests still run the original case-preserving exact probes before indexed CI probes.
//! Directory misses refresh per search; CPU negatives use validated SourceObservations.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct SourceIndex {
    directories: HashMap<PathBuf, DirectorySnapshot>,
    observation: SourceObservation,
}

/// A CPU negative decision is reusable only while all consulted paths are unchanged.
#[derive(Debug, Default, Clone)]
pub struct SourceObservation {
    stamps: HashMap<PathBuf, Option<DirectoryStamp>>,
    untracked_source: bool,
}

impl SourceObservation {
    pub fn is_current(&self) -> bool {
        if self.untracked_source || self.stamps.is_empty() {
            return false;
        }
        self.stamps
            .iter()
            .all(|(path, stamp)| read_source_stamp(path) == *stamp)
    }
}

#[derive(Debug)]
struct DirectorySnapshot {
    stamp: DirectoryStamp,
    complete: bool,
    // Preserve first read_dir match (including directories), just like paths.rs.
    entries: HashMap<String, PathBuf>,
    // Case-sensitive volumes can contain more than one spelling of a name.
    #[cfg(any(target_vendor = "apple", windows))]
    alternate_spellings: HashSet<std::ffi::OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DirectoryStamp {
    modified: Option<std::time::SystemTime>,
    length: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64, i64, i64),
}

impl SourceIndex {
    pub fn clear(&mut self) {
        self.directories.clear();
        self.begin_resolution();
    }

    pub fn begin_resolution(&mut self) {
        self.observation = SourceObservation::default();
    }

    pub fn observation(&self) -> SourceObservation {
        self.observation.clone()
    }

    pub fn observe_source(&mut self, base: &Path, relative: &str) {
        let mut current = base.to_path_buf();
        self.observe_entry(&current);
        if let Some(parent) = Path::new(relative).parent() {
            for component in parent.components() {
                current.push(component);
                self.observe_entry(&current);
            }
        }
    }

    pub fn observe_entry(&mut self, path: &Path) {
        self.observation
            .stamps
            .entry(path.to_path_buf())
            .or_insert_with(|| read_source_stamp(path));
    }

    pub fn disallow_negative_cache(&mut self) {
        self.observation.untracked_source = true;
    }

    pub fn search(&mut self) -> DirectorySearch<'_> {
        DirectorySearch {
            index: self,
            refreshed: HashSet::new(),
        }
    }
}

pub struct DirectorySearch<'a> {
    index: &'a mut SourceIndex,
    refreshed: HashSet<PathBuf>,
}

impl DirectorySearch<'_> {
    /// A successful metadata lookup can be case-insensitive. Check each
    /// requested component against the names stored on this volume.
    #[cfg(any(target_vendor = "apple", windows))]
    pub fn has_exact_spelling(&mut self, base: &Path, relative: &Path) -> bool {
        let mut dir = base.to_path_buf();
        for component in relative.components() {
            if let std::path::Component::Normal(name) = component {
                let Some(found) = self.read_match(&dir, &name.to_string_lossy()) else {
                    return false;
                };
                if found.file_name() != Some(name)
                    && !self.index.directories[&dir]
                        .alternate_spellings
                        .contains(name)
                {
                    return false;
                }
            }
            dir.push(component);
        }
        true
    }

    pub fn read_match(&mut self, dir: &Path, name: &str) -> Option<PathBuf> {
        self.index.observe_entry(dir);
        let stamp = read_source_stamp(dir)?;
        let stale = self
            .index
            .directories
            .get(dir)
            .is_none_or(|snapshot| !snapshot.complete || snapshot.stamp != stamp);
        if stale {
            self.refresh_directory(dir)?;
        }
        let key = name.to_lowercase();
        let found = self.lookup(dir, &key);
        // A missing name always refreshes once per resolution, even if timestamps
        // compare equal. Only this synchronous search can reuse negative evidence.
        let absent = found.as_ref().is_none_or(|path| !path.exists());
        if absent && !self.refreshed.contains(dir) {
            self.refresh_directory(dir)?;
        }
        self.lookup(dir, &key)
    }

    fn lookup(&self, dir: &Path, key: &str) -> Option<PathBuf> {
        self.index.directories.get(dir)?.entries.get(key).cloned()
    }

    fn refresh_directory(&mut self, dir: &Path) -> Option<()> {
        self.index.directories.remove(dir);
        self.refreshed.insert(dir.to_path_buf());
        let stamp = read_source_stamp(dir)?;
        let Some(snapshot) = read_directory_entries(dir, stamp) else {
            self.index.disallow_negative_cache();
            return None;
        };
        if !snapshot.complete {
            self.index.disallow_negative_cache();
        }
        if read_source_stamp(dir)? != snapshot.stamp {
            return None;
        }
        self.index.directories.insert(dir.to_path_buf(), snapshot);
        Some(())
    }
}

fn read_directory_entries(dir: &Path, stamp: DirectoryStamp) -> Option<DirectorySnapshot> {
    let mut entries = HashMap::new();
    #[cfg(any(target_vendor = "apple", windows))]
    let mut alternate_spellings = HashSet::new();
    let mut complete = true;
    for entry in std::fs::read_dir(dir).ok()? {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let key = entry.file_name().to_string_lossy().to_lowercase();
        if let std::collections::hash_map::Entry::Vacant(slot) = entries.entry(key) {
            slot.insert(entry.path());
        } else {
            #[cfg(any(target_vendor = "apple", windows))]
            alternate_spellings.insert(entry.file_name());
        }
    }
    Some(DirectorySnapshot {
        stamp,
        complete,
        entries,
        #[cfg(any(target_vendor = "apple", windows))]
        alternate_spellings,
    })
}

fn read_source_stamp(path: &Path) -> Option<DirectoryStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Some(DirectoryStamp {
        modified: metadata.modified().ok(),
        length: metadata.len(),
        #[cfg(unix)]
        identity: (
            metadata.dev(),
            metadata.ino(),
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ),
    })
}
