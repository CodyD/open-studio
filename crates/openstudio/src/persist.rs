//! Profile persistence: one JSON file per profile plus a small state file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AccessibilitySettings, Profile, ProfileId};

/// Where profiles are stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Keep everything in memory (tests, kiosk mode).
    Memory,
    /// Store under this directory.
    Directory(PathBuf),
    /// Store in the platform configuration directory for this application.
    Platform {
        /// Reverse domain qualifier, e.g. `"com"`.
        qualifier: String,
        /// Organization, e.g. `"Contoso"`.
        organization: String,
        /// Application name.
        application: String,
    },
}

impl Storage {
    /// Platform configuration directory storage.
    pub fn platform(qualifier: &str, organization: &str, application: &str) -> Self {
        Storage::Platform {
            qualifier: qualifier.to_owned(),
            organization: organization.to_owned(),
            application: application.to_owned(),
        }
    }

    /// Resolves the directory, if any.
    pub fn directory(&self) -> Option<PathBuf> {
        match self {
            Storage::Memory => None,
            Storage::Directory(path) => Some(path.clone()),
            Storage::Platform {
                qualifier,
                organization,
                application,
            } => directories::ProjectDirs::from(qualifier, organization, application)
                .map(|dirs| dirs.config_dir().to_path_buf()),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StoreState {
    #[serde(default)]
    last_profile: Option<ProfileId>,
    #[serde(default)]
    accessibility: AccessibilitySettings,
}

/// Loads and saves workspace profiles.
#[derive(Debug, Default)]
pub struct ProfileStore {
    dir: Option<PathBuf>,
    profiles: BTreeMap<ProfileId, Profile>,
    state: StoreState,
    problems: Vec<String>,
}

impl ProfileStore {
    /// Opens a store. Unreadable profile files are renamed to `*.bad` and reported through
    /// [`problems`](Self::problems).
    pub fn open(storage: &Storage) -> Self {
        let mut store = ProfileStore {
            dir: storage.directory(),
            ..Default::default()
        };
        let Some(dir) = store.dir.clone() else {
            return store;
        };
        let profiles_dir = dir.join("profiles");
        if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
            let mut paths: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                .collect();
            paths.sort();
            for path in paths {
                match read_profile(&path) {
                    Ok(mut profile) => {
                        profile.sanitize();
                        store.profiles.insert(profile.id.clone(), profile);
                    }
                    Err(error) => {
                        let bad = path.with_extension("json.bad");
                        let _ = std::fs::rename(&path, &bad);
                        store.problems.push(format!(
                            "Profile {} could not be read ({error}); it was moved to {}",
                            path.display(),
                            bad.display()
                        ));
                    }
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(dir.join("state.json")) {
            store.state = serde_json::from_str(&text).unwrap_or_default();
        }
        store
    }

    /// Problems found while loading.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Takes the problems found while loading.
    pub fn take_problems(&mut self) -> Vec<String> {
        std::mem::take(&mut self.problems)
    }

    /// The storage directory, if persistent.
    pub fn directory(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Whether a profile exists.
    pub fn contains(&self, id: &ProfileId) -> bool {
        self.profiles.contains_key(id)
    }

    /// A stored profile.
    pub fn get(&self, id: &ProfileId) -> Option<&Profile> {
        self.profiles.get(id)
    }

    /// All profiles sorted by name.
    pub fn list(&self) -> Vec<&Profile> {
        let mut list: Vec<&Profile> = self.profiles.values().collect();
        list.sort_by_key(|profile| profile.name.to_lowercase());
        list
    }

    /// Number of profiles.
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    /// Inserts or replaces a profile and writes it to disk.
    pub fn save(&mut self, profile: &Profile) -> std::io::Result<()> {
        self.profiles.insert(profile.id.clone(), profile.clone());
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let profiles_dir = dir.join("profiles");
        std::fs::create_dir_all(&profiles_dir)?;
        let json = serde_json::to_string_pretty(profile).map_err(std::io::Error::other)?;
        write_atomic(&profiles_dir.join(file_name(&profile.id)), json.as_bytes())
    }

    /// Deletes a profile.
    pub fn delete(&mut self, id: &ProfileId) -> std::io::Result<()> {
        self.profiles.remove(id);
        if let Some(dir) = &self.dir {
            let path = dir.join("profiles").join(file_name(id));
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// The profile that was active when the application last ran.
    pub fn last_profile(&self) -> Option<&ProfileId> {
        self.state.last_profile.as_ref()
    }

    /// Remembers the active profile.
    pub fn set_last_profile(&mut self, id: &ProfileId) -> std::io::Result<()> {
        if self.state.last_profile.as_ref() == Some(id) {
            return Ok(());
        }
        self.state.last_profile = Some(id.clone());
        self.write_state()
    }

    /// The user's accessibility preferences (shared by all workspaces).
    pub fn accessibility(&self) -> &AccessibilitySettings {
        &self.state.accessibility
    }

    /// Stores the accessibility preferences.
    pub fn set_accessibility(&mut self, settings: &AccessibilitySettings) -> std::io::Result<()> {
        if self.state.accessibility == *settings {
            return Ok(());
        }
        self.state.accessibility = settings.clone();
        self.write_state()
    }

    fn write_state(&self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_string_pretty(&self.state).map_err(std::io::Error::other)?;
        write_atomic(&dir.join("state.json"), json.as_bytes())
    }

    /// A profile id derived from `name` that is not used yet.
    pub fn unique_id(&self, name: &str) -> ProfileId {
        let base = Profile::slug(name);
        let mut candidate = ProfileId::new(base.clone());
        let mut n = 2;
        while self.profiles.contains_key(&candidate) {
            candidate = ProfileId::new(format!("{base}-{n}"));
            n += 1;
        }
        candidate
    }
}

fn file_name(id: &ProfileId) -> String {
    let safe: String = id
        .as_str()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.json")
}

fn read_profile(path: &Path) -> Result<Profile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutSnapshot, PaneRef};

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::Directory(dir.path().to_path_buf());
        let profile = Profile::new("sql", "SQL").enable(["sql"]).layout(
            LayoutSnapshot::builder()
                .left([PaneRef::tool("sql.explorer")])
                .build(),
        );
        {
            let mut store = ProfileStore::open(&storage);
            store.save(&profile).unwrap();
            store.set_last_profile(&profile.id).unwrap();
        }
        let store = ProfileStore::open(&storage);
        assert_eq!(store.get(&profile.id), Some(&profile));
        assert_eq!(store.last_profile(), Some(&profile.id));
        assert!(store.problems().is_empty());
    }

    #[test]
    fn corrupt_profiles_are_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = dir.path().join("profiles");
        std::fs::create_dir_all(&profiles).unwrap();
        std::fs::write(profiles.join("broken.json"), "{ not json").unwrap();
        let store = ProfileStore::open(&Storage::Directory(dir.path().to_path_buf()));
        assert!(store.is_empty());
        assert_eq!(store.problems().len(), 1);
        assert!(profiles.join("broken.json.bad").exists());
        assert!(!profiles.join("broken.json").exists());
    }

    #[test]
    fn unique_ids_and_delete() {
        let mut store = ProfileStore::open(&Storage::Memory);
        store
            .save(&Profile::new("my-profile", "My Profile"))
            .unwrap();
        assert_eq!(
            store.unique_id("My Profile"),
            ProfileId::new("my-profile-2")
        );
        store.delete(&ProfileId::new("my-profile")).unwrap();
        assert!(store.is_empty());
    }
}
