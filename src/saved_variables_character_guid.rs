//! Stable IDs for named Forever logins in the writable simulator session.
use super::WtfConfig;
use crate::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CharacterKey {
    account: String,
    realm: String,
    name: String,
}

impl WtfConfig {
    /// Resolve this login's player GUID before add-ons initialize. Existing session WTFs
    /// acquire the registry on their first named login without changing their saved data.
    pub fn forever_player_guid(&self, session: &Path) -> crate::Result<String> {
        let key = CharacterKey {
            account: self.account.to_lowercase(),
            realm: self
                .realm
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .collect::<String>()
                .to_lowercase(),
            name: self.character.to_lowercase(),
        };
        resolve(session, key)
            .map_err(|error| crate::Error::Other(format!("Forever character identity: {error}")))
    }
}

fn resolve(session: &Path, key: CharacterKey) -> io::Result<String> {
    fs::create_dir_all(session)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(session.join("forever-characters.lock"))?;
    lock.lock()?;
    let path = session.join("forever-characters.json");
    // Append-only slots keep every assignment stable, including across simultaneous first logins.
    let mut characters: Vec<CharacterKey> = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let index = characters
        .iter()
        .position(|character| character == &key)
        .unwrap_or(characters.len());
    // Reserve the low range for supplied/seeded roster characters.
    let id = u32::try_from(index)
        .ok()
        .and_then(|i| 0x8000_0000u32.checked_add(i))
        .ok_or_else(|| io::Error::other("character identifiers exhausted"))?;
    if index == characters.len() {
        characters.push(key);
        write_atomic(&path, &serde_json::to_vec(&characters)?)?;
    }
    Ok(format!("Player-1-{id:08X}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn concurrent_logins_resolve_each_character_once_and_retain_assignments() {
        let session = tempfile::tempdir().unwrap();
        let root = session.path();
        let logins = [
            ("A", "Home Realm", "Ada"),
            ("a", "Home-Realm", "ada"),
            ("A", "Other", "Ada"),
            ("B", "Home Realm", "Ada"),
            ("A", "Home Realm", "Ada-Family"),
        ];
        let saved = std::thread::scope(|scope| {
            let jobs: Vec<_> = logins
                .iter()
                .map(|&(account, realm, name)| {
                    scope.spawn(move || {
                        WtfConfig::new(root, account, realm, name)
                            .forever_player_guid(root)
                            .unwrap()
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(saved[0], saved[1]);
        assert_eq!(saved.iter().collect::<BTreeSet<_>>().len(), 4);
        for ((account, realm, name), expected) in logins.into_iter().zip(saved).rev() {
            assert_eq!(
                WtfConfig::new(root, account, realm, name)
                    .forever_player_guid(root)
                    .unwrap(),
                expected
            );
        }
    }
}
