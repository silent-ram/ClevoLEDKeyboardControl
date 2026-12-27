//! Remove the classic program and stop its service before registering Klyra.
//! No registry command is executed. Only exact paths from the original installer
//! are touched. Settings, custom files and other products are never uninstalled.
use super::*;
const KEY_OLD: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ClevoLEDKeyboardControl");
pub(super) const UNINSTALL: &str = "ClevoLEDKeyboardControlUninstall.exe";
const SERVICE: &str = r"Service\ColorfulLedKeyboard.Service.exe";
const TRAY: &str = r"Tray\ColorfulLedKeyboard.Tray.exe";
const ORIGINAL: &str = "ClevoLEDKeyboardControl";
const SHARED: &[&str] = &[
    "ColorfulLedKeyboard.Core.pdb",
    "D3DCompiler_47_cor3.dll",
    "PenImc_cor3.dll",
    "PresentationNative_cor3.dll",
    "vcruntime140_cor3.dll",
    "wpfgfx_cor3.dll",
    "clevo_engine.dll",
];

fn root() -> Outcome<PathBuf> {
    Ok(known(&FOLDERID_ProgramFiles)?.join(ORIGINAL))
}
pub(super) fn registered() -> bool {
    get_value(HKEY_LOCAL_MACHINE, KEY_OLD, w!("InstallLocation")).is_some()
}
fn service_matches(path: &Path, command: &str) -> bool {
    let text = command.trim();
    text.eq_ignore_ascii_case(&path.to_string_lossy()) || text.eq_ignore_ascii_case(&quoted(path))
}
fn owned_install(dir: &Path, location: &str, uninstall: &str, service: &str) -> bool {
    location.eq_ignore_ascii_case(&dir.to_string_lossy())
        && service_matches(&dir.join(UNINSTALL), uninstall)
        && service_matches(&dir.join(SERVICE), service)
}
fn inventory(dir: &Path) -> Outcome<Vec<PathBuf>> {
    ensure_plain(dir)?;
    let mut paths = vec![
        dir.join(UNINSTALL),
        dir.join("ClevoLEDKeyboardControlSetup.exe"),
        dir.join(SERVICE),
        dir.join(TRAY),
    ];
    for sub in ["Service", "Tray"] {
        let path = dir.join(sub);
        ensure_plain(&path)?;
        paths.extend(SHARED.iter().map(|name| path.join(name)));
        paths.push(path.join(format!("ColorfulLedKeyboard.{sub}.pdb")));
    }
    for name in ["appsettings.Development.json", "appsettings.json", DRIVER] {
        paths.push(dir.join("Service").join(name));
    }
    for file in &paths {
        ensure_plain(file)?;
        if file.exists() && !file.is_file() {
            return Err("原版安装目录中有同名文件夹，请检查后重试。".into());
        }
    }
    paths.retain(|p| p.is_file());
    Ok(paths)
}
pub(super) struct Plan {
    dir: PathBuf,
    files: Vec<PathBuf>,
}
impl Plan {
    pub(super) fn inspect(old: Option<&scm::Handle>, confirmed: bool) -> Outcome<Option<Self>> {
        if old.is_none() && !registered() {
            return Ok(None);
        }
        if !confirmed {
            return Err("检测到经典版，请双击 Klyra 安装包确认升级。".into());
        }
        let dir = root()?;
        let service = old.ok_or("经典版服务缺失，请修复经典版或先手动卸载并保留设置。")?;
        let location =
            get_value(HKEY_LOCAL_MACHINE, KEY_OLD, w!("InstallLocation")).unwrap_or_default();
        let uninstall =
            get_value(HKEY_LOCAL_MACHINE, KEY_OLD, w!("UninstallString")).unwrap_or_default();
        let command = service.config()?.1;
        if !owned_install(&dir, &location, &uninstall, &command)
            || !dir.join(TRAY).is_file()
            || !dir.join(UNINSTALL).is_file()
            || !dir.join(SERVICE).is_file()
        {
            return Err(
                "无法核对经典版的安装路径，未改动原程序。请先修复经典版或手动卸载并保留设置。"
                    .into(),
            );
        }
        let files = inventory(&dir)?;
        Ok(Some(Self { dir, files }))
    }
    pub(super) fn close(&self) -> Outcome<()> {
        restart::close_installed(&self.dir.join(TRAY))
            .map_err(|_| "请从托盘退出经典版，再重新安装。".into())
    }
    // Stage exact owned paths on the same volume. If deleting the old service
    // fails, rollback must put its executable back before restarting it.
    pub(super) fn retire(self, service: &scm::Handle) -> Outcome<Removed> {
        let mut files = self.files;
        let start = known(&FOLDERID_CommonPrograms)?;
        let desktop = known(&FOLDERID_PublicDesktop)?;
        for (link, target) in [
            (start.join("ClevoLEDKeyboardControl.lnk"), TRAY),
            (desktop.join("ClevoLEDKeyboardControl.lnk"), TRAY),
            (
                start.join("Uninstall ClevoLEDKeyboardControl.lnk"),
                UNINSTALL,
            ),
        ] {
            if owns_shortcut(&link, &self.dir.join(target)).unwrap_or(false) {
                files.push(link);
            }
        }
        let stash = install_root()?.join(format!("migration-{:?}", GUID::new()?));
        let registration = Registration::read();
        let staged = Parked::stage(&files, &stash)?;
        if let Err(e) = registration.remove() {
            staged.restore()?;
            return Err(e);
        }
        if let Err(err) = service.remove() {
            let restored = staged.restore();
            registration.restore()?;
            restored?;
            return Err(err);
        }
        Ok(Removed {
            dir: self.dir,
            staged,
            registration,
        })
    }
}
struct Registration(Vec<(PCWSTR, String)>);
impl Registration {
    fn read() -> Self {
        Self(
            [
                w!("DisplayName"),
                w!("DisplayVersion"),
                w!("Publisher"),
                w!("InstallLocation"),
                w!("DisplayIcon"),
                w!("UninstallString"),
                w!("QuietUninstallString"),
            ]
            .into_iter()
            .filter_map(|name| get_value(HKEY_LOCAL_MACHINE, KEY_OLD, name).map(|v| (name, v)))
            .collect(),
        )
    }
    fn remove(&self) -> Outcome<()> {
        unsafe {
            RegDeleteKeyW(HKEY_LOCAL_MACHINE, KEY_OLD).ok()?;
        }
        Ok(())
    }
    fn restore(&self) -> Outcome<()> {
        for (name, value) in &self.0 {
            set_value(HKEY_LOCAL_MACHINE, KEY_OLD, *name, value)?;
        }
        for name in [w!("NoModify"), w!("NoRepair")] {
            unsafe {
                RegSetKeyValueW(
                    HKEY_LOCAL_MACHINE,
                    KEY_OLD,
                    name,
                    REG_DWORD.0,
                    Some(std::ptr::from_ref(&1u32).cast()),
                    4,
                )
                .ok()?;
            }
        }
        Ok(())
    }
}
pub(super) struct Removed {
    dir: PathBuf,
    staged: Parked,
    registration: Registration,
}
impl Removed {
    pub(super) fn finish(self) {
        self.staged.finish();
        for name in ["Tray", "Service", "Experimental", ""] {
            let _ = fs::remove_dir(self.dir.join(name));
        }
    }
    pub(super) fn restore(self, manager: &scm::Handle, original: Former) -> Outcome<()> {
        self.staged.restore()?;
        let registration = self.registration.restore();
        let service = manager.recreate_classic(
            &self.dir.join(SERVICE),
            original.mode.ok_or("缺少原服务状态")?,
        )?;
        original.restore(Some(&service))?;
        registration
    }
}
struct Parked {
    stash: PathBuf,
    moved: Vec<(PathBuf, PathBuf)>,
}
impl Parked {
    fn stage(files: &[PathBuf], stash: &Path) -> Outcome<Self> {
        fs::create_dir(stash)?;
        let mut parked = Self {
            stash: stash.into(),
            moved: Vec::new(),
        };
        for (n, file) in files.iter().enumerate() {
            let target = stash.join(format!("{n}.old"));
            let move_one = || -> Outcome<()> {
                ensure_plain(file)?;
                fs::rename(file, &target)?;
                Ok(())
            };
            if let Err(e) = move_one() {
                parked.restore()?;
                return Err(e);
            }
            parked.moved.push((file.clone(), target));
        }
        Ok(parked)
    }
    fn restore(self) -> Outcome<()> {
        let mut failed = false;
        for (path, parked) in self.moved.iter().rev() {
            if path.exists() || fs::rename(parked, path).is_err() {
                failed = true
            }
        }
        if failed {
            return Err(format!(
                "原程序未完全恢复，请保留 {} 并重新运行安装程序。",
                self.stash.display()
            )
            .into());
        }
        let _ = fs::remove_dir(self.stash);
        Ok(())
    }
    fn finish(self) {
        let fallback = self.stash.clone();
        self.finish_into(&install_root().unwrap_or(fallback))
    }
    fn finish_into(self, root: &Path) {
        // The old service has just been deleted, so its image and the driver
        // it loaded can still be mapped for a moment. Retry briefly, then
        // park whatever is still held under a retired name the next install
        // or uninstall recognises. A mapped image can be renamed but not
        // deleted; an open handle allows neither, so the stash is kept
        // rather than reporting a cleanup that did not happen.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        for (original, parked) in self.moved {
            while fs::remove_file(&parked).is_err() {
                if std::time::Instant::now() >= deadline {
                    // Keep the original file name so is_retired() recognises it.
                    let name = format!(
                        "retired-{}-{}",
                        std::process::id(),
                        original.file_name().unwrap_or_default().to_string_lossy()
                    );
                    // A mapped image renames; an open handle does not, and
                    // then the stash is kept rather than reporting a cleanup
                    // that did not happen. Either way this file is done.
                    let _ = fs::rename(&parked, root.join(name));
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let _ = fs::remove_dir(&self.stash);
    }
}
#[cfg(test)]
fn stage_and_commit(
    files: &[PathBuf],
    stash: &Path,
    commit: impl FnOnce() -> Outcome<()>,
) -> Outcome<()> {
    let parked = Parked::stage(files, stash)?;
    if let Err(e) = commit() {
        parked.restore()?;
        return Err(e);
    }
    parked.finish();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_matching_classic_installation_can_be_retired() {
        let root = Path::new(r"C:\Program Files\ClevoLEDKeyboardControl");
        let path = root.to_str().unwrap();
        let un = quoted(&root.join(UNINSTALL));
        let command = quoted(&root.join(SERVICE));
        assert!(owned_install(root, path, &un, &command));
        for invalid in [
            format!("{command} --other"),
            command.replace("Service.exe", "Other.exe"),
            "".into(),
        ] {
            assert!(!owned_install(root, path, &un, &invalid));
        }
        assert!(!owned_install(
            root,
            path,
            "C:\\Other\\cleanup.exe",
            &command
        ));
        assert!(!owned_install(root, "C:\\Other", &un, &command));
    }
    #[test]
    fn a_still_held_classic_file_is_never_silently_lost_and_free_ones_are_removed() -> Outcome<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let base = env::temp_dir().join(format!("klyra-parked-{:?}", GUID::new()?));
        let (dir, root, stash) = (base.join("classic"), base.join("Klyra"), base.join("stash"));
        fs::create_dir_all(dir.join("Service"))?;
        fs::create_dir_all(dir.join("Tray"))?;
        fs::create_dir(&root)?;
        fs::write(dir.join(SERVICE), b"mapped image")?;
        fs::write(dir.join(TRAY), b"closed tray")?;
        let inv = inventory(&dir)?;
        let parked = Parked::stage(&inv, &stash)?;
        let service = parked
            .moved
            .iter()
            .find(|(original, _)| original == &dir.join(SERVICE))
            .map(|(_, parked)| parked.clone())
            .ok_or("service not staged")?;
        // Read sharing only: the file can be neither deleted nor renamed,
        // which is the strictest holder Windows allows.
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&service)?;
        let began = std::time::Instant::now();
        parked.finish_into(&root);
        drop(held);
        // The retry is bounded...
        assert!(began.elapsed() < std::time::Duration::from_secs(8));
        // ...the released files are gone, and the held one is still in place
        // with its stash instead of vanishing.
        let left: Vec<_> = fs::read_dir(&stash)?.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(fs::read_dir(&root)?.next().is_none(), "root: {:?}", fs::read_dir(&root)?.map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
        // Once released, a second pass removes everything, stash included.
        let again = Parked {
            stash: stash.clone(),
            moved: vec![(dir.join(SERVICE), stash.join(left[0].to_string_lossy().as_ref()))],
        };
        again.finish_into(&root);
        assert!(!stash.exists(), "stash still: {:?}", fs::read_dir(&stash).map(|d| d.map(|e| e.unwrap().file_name()).collect::<Vec<_>>()));
        assert!(fs::read_dir(&root)?.next().is_none());
        fs::remove_dir_all(base)?;
        Ok(())
    }
    #[test]
    fn rollback_and_success_leave_settings_and_unknown_files_intact() -> Outcome<()> {
        let dir = env::temp_dir().join(format!("klyra-classic-{:?}", GUID::new()?));
        fs::create_dir_all(dir.join("Service"))?;
        fs::create_dir(dir.join("Tray"))?;
        for path in [
            SERVICE,
            TRAY,
            UNINSTALL,
            r"Service\my-own.dll",
            "settings.json",
        ] {
            fs::write(dir.join(path), path)?;
        }
        let inv = inventory(&dir)?;
        assert_eq!(inv.len(), 3);
        let stash = dir.join("temporary");
        let initial = fs::read(dir.join(SERVICE))?;
        assert!(stage_and_commit(&inv, &stash, || Err("service removal refused".into())).is_err());
        assert_eq!(fs::read(dir.join(SERVICE))?, initial);
        assert!(!stash.exists());
        let mut missing = inv.clone();
        missing.push(dir.join("gone.exe"));
        assert!(stage_and_commit(&missing, &stash, || panic!("not reached")).is_err());
        assert!(inv.iter().all(|p| p.is_file()));
        stage_and_commit(&inv, &stash, || Ok(()))?;
        assert!(!stash.exists() && inv.iter().all(|p| !p.exists()));
        for path in [r"Service\my-own.dll", "settings.json"] {
            assert_eq!(fs::read_to_string(dir.join(path))?, path);
            fs::remove_file(dir.join(path))?;
        }
        fs::remove_dir(dir.join("Service"))?;
        fs::remove_dir(dir.join("Tray"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
