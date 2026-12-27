//! Choices that belong to the signed-in user. They never become privileged
//! command-line arguments and only take effect after a successful helper exit.
use super::*;
use crate::data_paths::{self, PROFILE, RENDER, UI};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Choices {
    pub desktop: bool,
    pub startup: bool,
    pub open: bool,
    pub cache: bool,
    pub erase: bool,
}

impl Choices {
    pub fn install(existing: Option<(bool, bool)>, classic: Option<bool>) -> Self {
        let (desktop, startup) = existing.unwrap_or((true, classic.unwrap_or(true)));
        Self {
            desktop,
            startup,
            open: true,
            ..Self::default()
        }
    }
    pub fn remove(cache: Cache) -> Self {
        Self {
            cache: cache.files > 0,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cache {
    pub files: usize,
    pub bytes: u64,
}

impl Cache {
    pub fn size(self) -> String {
        match self.bytes {
            0..=1023 => format!("{} B", self.bytes),
            1024..=1_048_575 => format!("{:.1} KB", self.bytes as f64 / 1024.),
            _ => format!("{:.1} MB", self.bytes as f64 / 1_048_576.),
        }
    }
}

// The downloader only creates these two file names under rust-v<semver>.
// Never follow directory junctions, including those at the root of the cache.
// Use the same allowlist for the size calculation and the actual removal.
pub(super) fn cache(root: &Path, clear: bool) -> Outcome<Cache> {
    let mut result = Cache::default();
    let updates = root.join("updates");
    ensure_plain(root)?;
    ensure_plain(&updates)?;
    if !updates.try_exists()? {
        return Ok(result);
    }
    for entry in fs::read_dir(&updates)? {
        let entry = entry?;
        let name = entry.file_name();
        if !name
            .to_str()
            .and_then(|s| s.strip_prefix("rust-v"))
            .is_some_and(|s| semver::Version::parse(s).is_ok())
        {
            continue;
        }
        let dir = entry.path();
        if ensure_plain(&dir).is_err() || !entry.file_type()?.is_dir() {
            continue;
        }
        let before = result.files;
        for filename in ["KlyraSetup.exe", "ClevoFlowSetup.exe"] {
            let file = dir.join(filename);
            if ensure_plain(&file).is_err() || !file.try_exists()? {
                continue;
            }
            let meta = fs::symlink_metadata(&file)?;
            if !meta.is_file() {
                continue;
            }
            if clear {
                remove_known(&file)?;
            }
            result.files += 1;
            result.bytes = result.bytes.saturating_add(meta.len());
        }
        if clear && result.files > before {
            let _ = fs::remove_dir(dir); // succeeds only if empty
        }
    }
    if clear && result.files > 0 {
        let _ = fs::remove_dir(updates);
    }
    Ok(result)
}

const PERSONAL_FILES: &[&str] = &[
    PROFILE,
    "profile.json.bak",
    "profile.json.damaged",
    "profile.json.new",
    "profile.bak.new",
    RENDER,
    UI,
];

// This deliberately preserves online.json (including the privacy opt-out),
// installer diagnostics, manually exported files and all Classic user data.
fn erase_preferences(root: &Path) -> Outcome<()> {
    ensure_plain(root)?;
    for name in PERSONAL_FILES {
        let file = root.join(name);
        ensure_plain(&file)?;
        if file.try_exists()? && !fs::symlink_metadata(file)?.is_file() {
            return Err("设置路径包含同名文件夹，未执行清理。".into());
        }
    }
    // Without this marker a reinstall would silently import the settings we
    // just cleared from Classic's machine-wide file or an older Rust build.
    fs::create_dir_all(root)?;
    ensure_plain(root)?;
    let marker = root.join(data_paths::CLEAN_START);
    ensure_plain(&marker)?;
    if !marker.try_exists()? {
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&marker)?;
    } else if !marker.is_file() {
        return Err("无法保存重装偏好。".into());
    }
    for name in PERSONAL_FILES {
        let path = root.join(name);
        ensure_plain(&path)?;
        remove_known(&path)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Finish {
    pub deferred: bool,
    pub startup_failed: bool,
    pub shortcut_failed: bool,
    pub cache_failed: bool,
    pub settings_failed: bool,
    pub open_failed: bool,
}
impl Finish {
    pub fn ok(self) -> bool {
        self == Self::default()
    }
}

fn failed(result: Outcome<()>, remove: bool, what: &str) -> bool {
    if let Err(e) = result {
        record_result(remove, &Err(format!("后续步骤未完成。{what}。{e}").into()));
        true
    } else {
        false
    }
}

pub(super) fn finish(
    choices: Choices,
    remove: bool,
    upgrade: bool,
    classic: Option<bool>,
    confirmed: bool,
) -> Finish {
    let startup = (!confirmed).then_some(choices.startup);
    let desktop = (!confirmed).then_some(choices.desktop);
    let mut status = Finish {
        startup_failed: failed(
            update_user(remove, upgrade, classic, startup),
            remove,
            "登录启动项",
        ),
        shortcut_failed: failed(sync_user_links(remove, desktop), remove, "快捷方式"),
        ..Finish::default()
    };
    if remove {
        if choices.cache {
            let result = (|| {
                let root = crate::profile::Store::user()?.local_dir();
                cache(&root, true).map(|_| ())
            })();
            status.cache_failed = failed(result, true, "更新缓存");
        }
        if choices.erase {
            let result = (|| erase_preferences(&crate::profile::Store::user()?.local_dir()))();
            status.settings_failed = failed(result, true, "个人设置");
        }
    } else if choices.open {
        status.open_failed = failed(reopen(), false, "打开 Klyra");
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_respect_previous_startup_and_desktop_choices() {
        let fresh = Choices::install(None, None);
        assert!(fresh.open && fresh.startup && fresh.desktop);
        assert!(!Choices::install(None, Some(false)).startup);
        for pair in [(true, true), (true, false), (false, true), (false, false)] {
            let c = Choices::install(Some(pair), Some(!pair.1));
            assert_eq!((c.desktop, c.startup), pair);
            assert!(c.open && !c.erase && !c.cache);
        }
        let empty = Choices::remove(Cache::default());
        assert!(!empty.cache && !empty.erase && !empty.open);
        let cached = Choices::remove(Cache {
            files: 1,
            bytes: 1234,
        });
        assert!(cached.cache && !cached.erase);
    }
    #[test]
    fn cache_counts_only_klyra_downloads_and_leaves_adjacent_files() -> Outcome<()> {
        let root = env::temp_dir().join(format!("klyra-cache-{:?}", GUID::new()?));
        let dir = root.join("updates");
        let v1 = dir.join("rust-v4.0.0-preview.5");
        let v2 = dir.join("rust-v4.0.0");
        let other = dir.join("rust-vnot-a-version");
        for d in [&v1, &v2, &other] {
            fs::create_dir_all(d)?;
        }
        let a = v1.join("KlyraSetup.exe");
        let b = v2.join("ClevoFlowSetup.exe");
        fs::write(&a, [7; 1024])?;
        fs::write(&b, [8; 512])?;
        let kept = [
            v1.join("notes.txt"),
            other.join("KlyraSetup.exe"),
            dir.join("KlyraSetup.exe"),
        ];
        for p in &kept {
            fs::write(p, b"mine")?;
        }
        let summary = cache(&root, false)?;
        assert_eq!(
            summary,
            Cache {
                files: 2,
                bytes: 1536
            }
        );
        assert_eq!(summary.size(), "1.5 KB");
        assert!(a.is_file() && b.is_file());
        assert_eq!(cache(&root, true)?, summary);
        assert!(!a.exists() && !v2.exists());
        assert_eq!(cache(&root, true)?, Cache::default());
        for p in kept {
            assert_eq!(fs::read(&p)?, b"mine");
            fs::remove_file(p)?;
        }
        for d in [v1, other, dir, root] {
            fs::remove_dir(d)?;
        }
        Ok(())
    }
    #[test]
    fn erase_is_local_reinstall_does_not_resurrect_classic_or_reset_consent() -> Outcome<()> {
        let base = env::temp_dir().join(format!("klyra-erase-{:?}", GUID::new()?));
        let root = base.join(data_paths::ROOT);
        let legacy = data_paths::old_root(&root);
        fs::create_dir_all(&root)?;
        fs::create_dir(&legacy)?;
        for name in PERSONAL_FILES {
            fs::write(root.join(name), b"user")?;
        }
        let kept = [
            root.join(data_paths::ONLINE),
            root.join("my-export.json"),
            root.join(data_paths::SETUP_LOG),
            legacy.join("flow-v1.json"),
            legacy.join("ui-state.json"),
            legacy.join("flow-render.json"),
        ];
        for p in &kept {
            fs::write(p, b"mine")?;
        }
        erase_preferences(&root)?;
        erase_preferences(&root)?;
        data_paths::migrate(&root)?;
        for n in PERSONAL_FILES {
            assert!(!root.join(n).exists());
        }
        assert_eq!(data_paths::read_path(&root, PROFILE), root.join(PROFILE));
        for p in kept {
            assert_eq!(fs::read(&p)?, b"mine");
            fs::remove_file(p)?;
        }
        fs::remove_file(root.join(data_paths::CLEAN_START))?;
        for d in [legacy, root, base] {
            fs::remove_dir(d)?;
        }
        Ok(())
    }
    #[test]
    fn an_unexpected_directory_stops_erase_before_any_file_is_removed() -> Outcome<()> {
        let root = env::temp_dir().join(format!("klyra-protected-{:?}", GUID::new()?));
        fs::create_dir_all(root.join(UI))?;
        fs::write(root.join(PROFILE), b"mine")?;
        assert!(erase_preferences(&root).is_err());
        assert_eq!(fs::read(root.join(PROFILE))?, b"mine");
        assert!(!root.join(data_paths::CLEAN_START).exists());
        fs::remove_file(root.join(PROFILE))?;
        fs::remove_dir(root.join(UI))?;
        fs::remove_dir(root)?;
        Ok(())
    }
}
