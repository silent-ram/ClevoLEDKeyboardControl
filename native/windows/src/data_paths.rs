//! Active Klyra files live in a per-user folder. The classic app still owns
//! its UI, update and usage records. Only the normal desktop migrates files.
//! Setup preflight, preview and --check are read-only.
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Win32::Storage::FileSystem::{
        MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_WRITE_THROUGH,
    },
};

pub const ROOT: &str = "Klyra";
pub const CLASSIC: &str = "ClevoLEDKeyboardControl";
pub const PROFILE: &str = "profile.json";
pub const RENDER: &str = "rendering.json";
pub const UI: &str = "interface.json";
pub const ONLINE: &str = "online.json";
pub const SETUP_LOG: &str = "setup.log";
// An explicit "delete personal settings" must survive a reinstall. No user
// data is written to this marker and the Classic files remain untouched.
pub const CLEAN_START: &str = "skip-classic-import";
pub fn clean_start(root: &Path) -> bool {
    root.join(CLEAN_START).is_file()
}
pub const MOVES: &[(&str, &str)] = &[
    ("flow-render.json", RENDER),
    ("klyra-interface.json", UI),
    ("klyra-online.json", ONLINE),
    ("flow-v1.json.damaged", "profile.json.damaged"),
    ("flow-v1.json.bak", "profile.json.bak"),
    ("flow-v1.json", PROFILE),
];

pub fn old_root(root: &Path) -> PathBuf {
    if root
        .file_name()
        .is_some_and(|v| v.eq_ignore_ascii_case(std::ffi::OsStr::new(ROOT)))
    {
        root.with_file_name(CLASSIC)
    } else {
        // An isolated custom store (e.g. in tests) has no sibling directory.
        root.to_path_buf()
    }
}
pub fn read_path(root: &Path, name: &str) -> PathBuf {
    let target = root.join(name);
    if target.try_exists().unwrap_or(true) || (name != ONLINE && clean_start(root)) {
        return target;
    }
    if let Some(&(old, _)) = MOVES.iter().find(|(_, new)| *new == name) {
        let source = old_root(root).join(old);
        if source.is_file() {
            return source;
        }
    }
    target
}
fn plain(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m)
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
                || (directory && !m.is_dir())
                || (!directory && !m.is_file()) =>
        {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unexpected Klyra data path",
            ))
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn transfer(from: &Path, to: &Path) -> io::Result<()> {
    // No REPLACE_EXISTING. Retain both copies if the destination appears after preflight.
    unsafe {
        MoveFileExW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
            MOVEFILE_WRITE_THROUGH,
        )
        .map_err(io::Error::other)
    }
}
fn apply(plan: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    for (i, (from, to)) in plan.iter().enumerate() {
        if let Err(e) = transfer(from, to) {
            // Reverse only successful, fixed-path moves. A subsequent start can
            // resume a split migration without replacing any existing file.
            for (source, dest) in plan[..i].iter().rev() {
                let _ = transfer(dest, source);
            }
            return Err(e);
        }
    }
    Ok(())
}
pub fn migrate(root: &Path) -> io::Result<()> {
    let old = old_root(root);
    plain(root, true)?;
    if old == root || !plain(&old, true)? {
        return Ok(());
    }
    let mut plan = Vec::new();
    let have_profile = plain(&root.join(PROFILE), false)?;
    let skip_settings = clean_start(root);
    for &(prior, name) in MOVES {
        if skip_settings && name != ONLINE {
            continue;
        }
        if have_profile && prior.starts_with("flow-v1.") {
            continue;
        }
        let (from, to) = (old.join(prior), root.join(name));
        if !plain(&to, false)? && plain(&from, false)? {
            plan.push((from, to));
        }
    }
    if !plan.is_empty() {
        fs::create_dir_all(root)?;
        plain(root, true)?;
        apply(&plan)?;
    }
    // Caches and previous logs are optional. A locked setup executable must
    // never prevent the user from opening the newly installed application.
    if root.is_dir() {
        let log = old.join("flow-setup.log");
        if plain(&log, false).unwrap_or(false) {
            let dest = if root.join(SETUP_LOG).exists() {
                "previous-setup.log"
            } else {
                SETUP_LOG
            };
            let _ = transfer(&log, &root.join(dest));
        }
        let _ = migrate_cache(&old.join("updates"), &root.join("updates"));
    }
    Ok(())
}
fn migrate_cache(from: &Path, to: &Path) -> io::Result<()> {
    if !plain(from, true)? {
        return Ok(());
    }
    plain(to, true)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dir = entry.path();
        let name = entry.file_name();
        let Some(v) = name.to_str().and_then(|s| s.strip_prefix("rust-v")) else {
            continue;
        };
        if semver::Version::parse(v).is_err() || !plain(&dir, true).unwrap_or(false) {
            continue;
        }
        let mut content = fs::read_dir(&dir)?;
        let Some(Ok(file)) = content.next() else {
            continue;
        };
        if content.next().is_some()
            || !matches!(
                file.file_name().to_str(),
                Some("KlyraSetup.exe" | "ClevoFlowSetup.exe")
            )
            || !plain(&file.path(), false).unwrap_or(false)
        {
            continue;
        }
        drop(content);
        fs::create_dir_all(to)?;
        plain(to, true)?;
        let _ = transfer(&dir, &to.join(name));
    }
    // This succeeds only if the cache is empty. Leave all unrelated content.
    let _ = fs::remove_dir(from);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Profile, Store};
    use windows::core::GUID;

    fn dirs() -> io::Result<(PathBuf, PathBuf, PathBuf)> {
        let base = std::env::temp_dir().join(format!("klyra-move-{:?}", GUID::new().unwrap()));
        let old = base.join(CLASSIC);
        let new = base.join(ROOT);
        fs::create_dir_all(&old)?;
        Ok((base, old, new))
    }
    #[test]
    fn upgrade_moves_only_owned_files_and_preserves_every_byte() -> io::Result<()> {
        let (base, old, new) = dirs()?;
        let mut p = Profile::default();
        p.lights.brightness = 43;
        Store::export(&old.join("flow-v1.json"), &p)?;
        let src = fs::read(old.join("flow-v1.json"))?;
        for &(a, _) in &MOVES[..MOVES.len() - 1] {
            fs::write(old.join(a), a)?;
        }
        fs::write(old.join("ui-state.json"), b"classic")?;
        fs::write(old.join("usage-telemetry.json"), b"previous")?;
        fs::create_dir(old.join("backups"))?;
        let cache = Path::new("updates").join("rust-v4.0.0-preview.3");
        fs::create_dir_all(old.join(&cache))?;
        fs::write(old.join(&cache).join("KlyraSetup.exe"), b"fixture")?;
        let unrelated = old.join("updates").join("other");
        fs::write(&unrelated, b"untouched")?;
        assert_eq!(read_path(&new, PROFILE), old.join("flow-v1.json"));
        assert!(!new.exists());
        migrate(&new)?;
        migrate(&new)?;
        assert_eq!(Store::read(&new.join(PROFILE))?, p);
        assert_eq!(fs::read(new.join(PROFILE))?, src);
        for &(a, b) in &MOVES[..MOVES.len() - 1] {
            assert_eq!(fs::read(new.join(b))?, a.as_bytes());
            assert!(!old.join(a).exists());
        }
        assert_eq!(fs::read(old.join("ui-state.json"))?, b"classic");
        assert_eq!(fs::read(old.join("usage-telemetry.json"))?, b"previous");
        assert_eq!(fs::read(&unrelated)?, b"untouched");
        assert_eq!(
            fs::read(new.join(cache).join("KlyraSetup.exe"))?,
            b"fixture"
        );
        assert!(old.join("backups").is_dir());
        fs::remove_dir_all(base)
    }
    #[test]
    fn existing_new_profile_wins_and_old_backups_are_not_mixed_in() -> io::Result<()> {
        let (base, old, new) = dirs()?;
        fs::create_dir(&new)?;
        fs::write(new.join(PROFILE), b"current")?;
        fs::write(old.join("flow-v1.json"), b"old")?;
        fs::write(old.join("flow-v1.json.bak"), b"prior")?;
        fs::write(new.join(ONLINE), b"disabled")?;
        fs::write(old.join("klyra-online.json"), b"enabled")?;
        migrate(&new)?;
        assert_eq!(fs::read(new.join(PROFILE))?, b"current");
        assert_eq!(fs::read(new.join(ONLINE))?, b"disabled");
        assert_eq!(fs::read(old.join("flow-v1.json"))?, b"old");
        assert!(!new.join("profile.json.bak").exists());
        fs::remove_dir_all(base)
    }
    #[test]
    fn failed_move_rolls_back_and_never_replaces_existing_files() -> io::Result<()> {
        let (base, old, new) = dirs()?;
        fs::create_dir(&new)?;
        fs::write(old.join("one"), b"a")?;
        fs::write(old.join("two"), b"b")?;
        fs::write(new.join("two"), b"keep")?;
        assert!(apply(&[
            (old.join("one"), new.join("one")),
            (old.join("two"), new.join("two"))
        ])
        .is_err());
        assert_eq!(fs::read(old.join("one"))?, b"a");
        assert_eq!(fs::read(old.join("two"))?, b"b");
        assert_eq!(fs::read(new.join("two"))?, b"keep");
        fs::remove_dir_all(base)
    }
}
