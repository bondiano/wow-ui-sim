//! Identify a reusable Forever UI cache by the source and manifest of this build.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

const PIN: &str = include_str!("../../data/blizzard-ui-builds/wowforever.json");

#[derive(Deserialize)]
pub(super) struct SourcePin {
    pub(super) version: String,
    pub(super) gethe_revision: String,
}

pub(super) fn read_source_pin() -> crate::Result<SourcePin> {
    let pin: SourcePin = serde_json::from_str(PIN)
        .map_err(|cause| crate::Error::Other(format!("read Forever source pin: {cause}")))?;
    let revision = &pin.gethe_revision;
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(crate::Error::Other("invalid Forever Gethe revision".into()));
    }
    Ok(pin)
}

pub(super) fn cache_matches(provenance: &str, allow_mismatch: bool) -> bool {
    static MANIFEST_HASH: LazyLock<String> = LazyLock::new(|| {
        format!(
            "{:x}",
            Sha256::digest(super::WOWFOREVER_BLIZZARD_UI_MANIFEST)
        )
    });
    let field = |key| {
        provenance
            .lines()
            .filter_map(|line| line.split_once('='))
            .find_map(|(name, value)| (name == key).then_some(value))
    };
    let Ok(pin) = read_source_pin() else {
        return false;
    };
    let is_installed_override = field("gethe_fallback") == Some("disabled-version-mismatch")
        && allow_mismatch
        && field("version").is_some_and(|version| !version.is_empty());
    field("profile") == Some("wowforever")
        && field("product") == Some("wowf")
        && field("manifest_sha256") == Some(MANIFEST_HASH.as_str())
        && field("gethe_revision") == Some(pin.gethe_revision.as_str())
        && (field("version") == Some(pin.version.as_str()) || is_installed_override)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "client-wowforever")]
    #[test]
    fn package_falls_back_to_bundled_ui_unless_the_cache_was_explicit() {
        use super::super::{COMPLETE_MARKER, PROVENANCE_FILE, forever_runtime_cache};
        use std::fs;

        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let bundled = tmp.path().join("installed");
        let pin = read_source_pin().unwrap();
        let provenance = format!(
            "profile=wowforever\nproduct=wowf\nmanifest_sha256={:x}\ngethe_revision={}\nversion={}",
            Sha256::digest(super::super::WOWFOREVER_BLIZZARD_UI_MANIFEST),
            pin.gethe_revision,
            pin.version
        );
        for root in [&user, &bundled] {
            fs::create_dir(root).unwrap();
            fs::write(root.join(COMPLETE_MARKER), "ok").unwrap();
            fs::write(root.join(PROVENANCE_FILE), &provenance).unwrap();
        }
        let lookup =
            |explicit| forever_runtime_cache(user.clone(), Some(bundled.clone()), explicit);
        assert_eq!(lookup(false), Some(user.clone()));
        fs::write(user.join(PROVENANCE_FILE), "version=obsolete").unwrap();
        assert_eq!(lookup(false), Some(bundled.clone()));
        assert_eq!(lookup(true), None);
        fs::remove_file(bundled.join(COMPLETE_MARKER)).unwrap();
        assert_eq!(lookup(false), None);
    }

    #[test]
    fn old_or_mismatched_caches_cannot_claim_current_ui_coverage() {
        let pin = read_source_pin().unwrap();
        let marker = format!(
            "profile=wowforever\nproduct=wowf\nmanifest_sha256={:x}\ngethe_revision={}\nversion={}",
            Sha256::digest(super::super::WOWFOREVER_BLIZZARD_UI_MANIFEST),
            pin.gethe_revision,
            pin.version
        );
        assert!(cache_matches(&marker, false));
        assert!(!cache_matches(
            &marker.replace("manifest_sha256=", "obsolete="),
            true
        ));
        let other = marker.replace(&pin.version, "1.60.1.00000");
        assert!(!cache_matches(&other, false));
        let reported = format!("{other}\ngethe_fallback=disabled-version-mismatch");
        assert!(cache_matches(&reported, true));
        assert!(!cache_matches(&reported, false));
    }
}
