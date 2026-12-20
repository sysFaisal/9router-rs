//! Port hermesProfiles.js (list profil dari direktori ~/.hermes/profiles).
#![allow(dead_code)]
use super::super::common::home;
use super::hermesYaml::*;
use std::path::PathBuf;
pub fn get_hermes_root(root: Option<&str>) -> PathBuf {
    root.map(PathBuf::from)
        .unwrap_or_else(|| home().join(".hermes"))
}
pub fn get_profiles_root(root: Option<&str>) -> PathBuf {
    get_hermes_root(root).join("profiles")
}
pub fn is_valid_profile_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
}
pub fn resolve_hermes_home(profile: &str, root: Option<&str>) -> PathBuf {
    get_profiles_root(root).join(profile)
}
pub fn dir_exists(dir: &std::path::Path) -> bool {
    dir.is_dir()
}
pub async fn is_profile_home(dir: &std::path::Path) -> bool {
    dir.join("config.yaml").exists()
}
pub fn list_profiles(root: Option<&str>) -> Vec<String> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(get_profiles_root(root)) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                v.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    v.sort();
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hermes_profile_name() {
        assert!(is_valid_profile_name("default"));
        assert!(!is_valid_profile_name("-bad"));
    }
}
