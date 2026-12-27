//! Optional, explicitly confirmed installation. This file is also compiled
//! into the portable binary. No installer action is taken on normal launch.
mod classic;
mod options;
mod restart;
mod scm;
mod wizard;

use crate::{bridge, device, Outcome};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    core::{w, Interface, GUID, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{Com::*, Registry::*, Services::SERVICE_DISABLED, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const REMOVE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ClevoLightingFlow");
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const KEY: PCWSTR = w!("ClevoLightingFlow");
const OLD: PCWSTR = w!("ClevoLEDKeyboardControl");
const SAVED: PCWSTR = w!(r"Software\ClevoLightingFlow");
const SAVE_RUN: PCWSTR = w!("FormerTray");
const EXE: &str = "Klyra.exe";
const FORMER_EXE: &str = "clevo-rgb.exe";
const FORMER_FOLDER: &str = "ClevoLightingFlow";
const RECORD: &str = "migration-v1.json";
const DRIVER: &str = "InsydeDCHU.dll";

// Local diagnostics for the elevated action. Do not store audio, keyboard
// data, or the contents of either product's settings file.
fn record_result(remove: bool, result: &Outcome<()>) {
    let Ok(folder) = known(&FOLDERID_LocalAppData) else {
        return;
    };
    let folder = folder.join(crate::data_paths::ROOT);
    if ensure_plain(&folder).is_err() {
        return;
    }
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let file = folder.join(crate::data_paths::SETUP_LOG);
    if ensure_plain(&file).is_err() {
        return;
    }
    if let Ok(mut log) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let action = if remove { "卸载" } else { "安装" };
        let status = match result {
            Ok(()) => "完成".into(),
            Err(e) => format!("失败。{e}"),
        };
        let _ = writeln!(
            log,
            "{:?}  {}  {action}  {status}",
            std::time::SystemTime::now(),
            env!("CARGO_PKG_VERSION")
        );
    }
}

trait Service {
    fn set_mode(&self, mode: u32) -> Outcome<()>;
    fn start(&self) -> Outcome<()>;
    fn stop(&self) -> Outcome<()>;
}

impl Service for scm::Handle {
    fn set_mode(&self, mode: u32) -> Outcome<()> {
        self.mode(mode)
    }
    fn start(&self) -> Outcome<()> {
        self.start()
    }
    fn stop(&self) -> Outcome<()> {
        self.stop()
    }
}

fn switch_services(
    old: Option<&impl Service>,
    flow: &impl Service,
    probe: impl FnOnce() -> Outcome<()>,
) -> Outcome<()> {
    if let Some(old) = old {
        old.set_mode(SERVICE_DISABLED.0)
            .map_err(|e| format!("停用旧键盘服务失败。{e}"))?;
        old.stop().map_err(|e| format!("停止旧键盘服务失败。{e}"))?;
    }
    flow.start()
        .map_err(|e| format!("启动 Klyra 服务失败。{e}"))?;
    probe().map_err(|e| format!("连接 Klyra 服务失败。{e}").into())
}

fn verify_pipe() -> Outcome<()> {
    let pid = bridge::running_pid()?.ok_or("新服务尚未就绪")?;
    let start = std::time::Instant::now();
    loop {
        match bridge::Client::open(pid) {
            Ok(_) => return Ok(()),
            Err(e)
                if start.elapsed() < std::time::Duration::from_secs(2)
                    && e.code() == ERROR_PIPE_BUSY.to_hresult() =>
            {
                std::thread::sleep(std::time::Duration::from_millis(40))
            }
            Err(e) => return Err(e.into()),
        }
    }
}

fn known(id: &GUID) -> Outcome<PathBuf> {
    unsafe {
        let value = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = value.to_string();
        CoTaskMemFree(Some(value.0.cast()));
        Ok(PathBuf::from(path?))
    }
}

fn install_root() -> Outcome<PathBuf> {
    Ok(known(&FOLDERID_ProgramFiles)?.join(crate::data_paths::ROOT))
}
fn earlier_paths(root: &Path) -> [PathBuf; 3] {
    let old = root.with_file_name(FORMER_FOLDER);
    [old.join(EXE), old.join(FORMER_EXE), root.join(FORMER_EXE)]
}
fn earlier_shortcut(item: &Path) -> Outcome<bool> {
    for path in earlier_paths(&install_root()?) {
        if owns_shortcut(item, &path)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn has_earlier_installation(root: &Path) -> bool {
    let prior = root.with_file_name(FORMER_FOLDER);
    prior.join(RECORD).is_file() && [EXE, FORMER_EXE].iter().any(|n| prior.join(n).is_file())
}
fn shortcut() -> Outcome<PathBuf> {
    Ok(known(&FOLDERID_CommonPrograms)?.join("Klyra.lnk"))
}
fn installed() -> Outcome<PathBuf> {
    Ok(install_root()?.join(EXE))
}
fn previous_executable(root: &Path, command: &str) -> Outcome<PathBuf> {
    for candidate in std::iter::once(root.join(EXE)).chain(earlier_paths(root)) {
        if command.eq_ignore_ascii_case(&scm::binary(&candidate)) {
            ensure_plain(candidate.parent().ok_or("无效的安装路径")?)?;
            ensure_plain(&candidate)?;
            return Ok(candidate);
        }
    }
    Err("同名服务指向其他程序，已保留原服务".into())
}
fn legacy_tray() -> Outcome<PathBuf> {
    Ok(known(&FOLDERID_ProgramFiles)?
        .join(r"ClevoLEDKeyboardControl\Tray\ColorfulLedKeyboard.Tray.exe"))
}

pub fn driver() -> Outcome<PathBuf> {
    for id in [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86] {
        let root = known(id)?;
        for dir in [
            crate::data_paths::ROOT,
            FORMER_FOLDER,
            r"ClevoLEDKeyboardControl\Service",
            "ControlCenter",
            "Control Center",
            "ControlCenter3",
            "Control Center 3.0",
        ] {
            let file = root.join(dir).join(DRIVER);
            if file.is_file() && file.canonicalize()?.starts_with(root.canonicalize()?) {
                return Ok(file);
            }
        }
    }
    Err("找不到厂商 InsydeDCHU.dll。请先安装机型对应的 Control Center。".into())
}

/// The saved state contains no executable path or user-provided filenames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Former {
    mode: Option<u32>,
    running: bool,
}
impl Former {
    fn read(path: &Path) -> Outcome<Self> {
        let object: Value = serde_json::from_slice(&fs::read(path)?)?;
        let mode = match object.get("mode") {
            Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .filter(|n| (2..=4).contains(n))
                    .ok_or("无效的服务备份")? as u32,
            ),
            _ => return Err("缺少服务备份".into()),
        };
        if object["version"] != 1 {
            return Err("无法读取此版本的安装记录".into());
        }
        Ok(Self {
            mode,
            running: object["running"].as_bool().ok_or("缺少服务状态")?,
        })
    }
    fn capture(service: Option<&scm::Handle>) -> Outcome<Self> {
        if let Some(s) = service {
            let mode = s.config()?.0;
            if !(2..=4).contains(&mode) {
                return Err("旧服务启动类型不受支持".into());
            }
            Ok(Self {
                mode: Some(mode),
                running: s.running()?,
            })
        } else {
            Ok(Self::default())
        }
    }
    fn write(self, path: &Path) -> Outcome<()> {
        let bytes =
            serde_json::to_vec(&json!({"version":1,"mode":self.mode,"running":self.running}))?;
        let temp = path.with_extension("json.new");
        ensure_plain(&temp)?;
        remove_known(&temp)?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| -> Outcome<()> {
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            // An atomic, non-overwriting commit. A repair must never
            // replace the original state needed for uninstall.
            unsafe {
                MoveFileExW(
                    &HSTRING::from(temp.as_os_str()),
                    &HSTRING::from(path.as_os_str()),
                    MOVEFILE_WRITE_THROUGH,
                )?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = remove_known(&temp);
        }
        result
    }
    fn restore(self, service: Option<&impl Service>) -> Outcome<()> {
        if let (Some(mode), Some(s)) = (self.mode, service) {
            s.set_mode(mode)?;
            if self.running && mode != SERVICE_DISABLED.0 {
                s.start()?;
            }
        }
        Ok(())
    }
}

fn set_value(root: HKEY, key: PCWSTR, name: PCWSTR, value: &str) -> Outcome<()> {
    let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe {
        RegSetKeyValueW(
            root,
            key,
            name,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            (text.len() * 2) as u32,
        )
        .ok()?;
    }
    Ok(())
}
fn get_value(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 4096];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            root,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    Some(String::from_utf16_lossy(
        &buf[..(bytes as usize / 2).saturating_sub(1)],
    ))
}
fn remove_value(key: PCWSTR, name: PCWSTR) -> Outcome<()> {
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) };
    if status != ERROR_FILE_NOT_FOUND {
        status.ok()?;
    }
    Ok(())
}
fn quoted(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupChange {
    Keep,
    Write,
    Delete,
    Conflict,
}

fn startup_change(root: &Path, current: Option<&str>, choice: Option<bool>) -> StartupChange {
    let new = format!("{} --background", quoted(&root.join(EXE)));
    let previous = earlier_paths(root).map(|p| format!("{} --background", quoted(&p)));
    let Some(value) = current else {
        return if choice == Some(true) {
            StartupChange::Write
        } else {
            StartupChange::Keep
        };
    };
    let already = value.eq_ignore_ascii_case(&new);
    if !already && !previous.iter().any(|old| value.eq_ignore_ascii_case(old)) {
        return if choice == Some(true) {
            StartupChange::Conflict
        } else {
            StartupChange::Keep
        };
    }
    // None means that an in-app update must carry forward the registered
    // state without enabling a startup item that the user has disabled.
    if choice == Some(false) {
        StartupChange::Delete
    } else if already {
        StartupChange::Keep
    } else {
        StartupChange::Write
    }
}
fn current_startup() -> Outcome<bool> {
    let root = install_root()?;
    let value = get_value(HKEY_CURRENT_USER, RUN, KEY);
    Ok(startup_change(&root, value.as_deref(), Some(false)) == StartupChange::Delete)
}
fn update_user(
    remove: bool,
    upgrade: bool,
    classic_start: Option<bool>,
    startup: Option<bool>,
) -> Outcome<()> {
    // The install image may be an EXE in Downloads. Only the verified,
    // fixed installation path is ever written to the initiating user's Run key.
    let value = get_value(HKEY_CURRENT_USER, RUN, KEY);
    let requested = if remove { Some(false) } else { startup };
    match startup_change(&install_root()?, value.as_deref(), requested) {
        StartupChange::Write => {
            let command = format!("{} --background", quoted(&installed()?));
            set_value(HKEY_CURRENT_USER, RUN, KEY, &command)?;
        }
        StartupChange::Delete => remove_value(RUN, KEY)?,
        StartupChange::Conflict => return Err("已保留同名的其他启动项。".into()),
        StartupChange::Keep => {}
    }
    let old = quoted(&legacy_tray()?);
    if remove {
        if get_value(HKEY_CURRENT_USER, SAVED, SAVE_RUN)
            .is_some_and(|s| s.eq_ignore_ascii_case(&old))
        {
            if get_value(HKEY_CURRENT_USER, RUN, OLD).is_none() && legacy_tray()?.is_file() {
                set_value(HKEY_CURRENT_USER, RUN, OLD, &old)?;
            }
            remove_value(SAVED, SAVE_RUN)?;
        }
    } else if !upgrade || classic_start.is_some() {
        if get_value(HKEY_CURRENT_USER, RUN, OLD).is_some_and(|s| s.eq_ignore_ascii_case(&old)) {
            if classic_start.is_none() {
                set_value(HKEY_CURRENT_USER, SAVED, SAVE_RUN, &old)?;
            }
            remove_value(RUN, OLD)?;
        }
        if classic_start.is_some() {
            remove_value(SAVED, SAVE_RUN)?;
        }
    }
    Ok(())
}

// Only migrate shortcuts owned by this installation. Never resolve a link via the shell.
fn owns_shortcut(item: &Path, exe: &Path) -> Outcome<bool> {
    ensure_plain(item)?;
    if !item.exists() {
        return Ok(false);
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let persist: IPersistFile = link.cast()?;
        persist.Load(&HSTRING::from(item.as_os_str()), STGM_READ)?;
        let mut path = [0u16; 1024];
        link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let end = path.iter().position(|&v| v == 0).unwrap_or(path.len());
        if end > 0 {
            return Ok(
                String::from_utf16_lossy(&path[..end]).eq_ignore_ascii_case(&exe.to_string_lossy())
            );
        }
        // Shortcuts dragged from the Start menu may contain only a shell
        // item ID. Convert it locally, without resolving or launching a link.
        let pidl = link.GetIDList()?;
        if pidl.is_null() {
            return Ok(false);
        }
        let ok = SHGetPathFromIDListEx(pidl, &mut path, GPFIDL_FLAGS(0)).as_bool();
        let alias = SHGetNameFromIDList(pidl, SIGDN_PARENTRELATIVEPARSING)
            .ok()
            .and_then(|name| {
                let text = name.to_string().ok();
                CoTaskMemFree(Some(name.0.cast()));
                text
            });
        CoTaskMemFree(Some(pidl.cast()));
        let end = path.iter().position(|&v| v == 0).unwrap_or(path.len());
        let plain = String::from_utf16_lossy(&path[..end]);
        if ok && plain.eq_ignore_ascii_case(&exe.to_string_lossy()) {
            return Ok(true);
        }
        let Some(alias) = alias else { return Ok(false) };
        let prefix = format!("{{{FOLDERID_ProgramFilesX64:?}}}\\");
        let Some(rel) = alias.strip_prefix(&prefix) else {
            return Ok(false);
        };
        let root = known(&FOLDERID_ProgramFiles)?;
        Ok(exe
            .strip_prefix(root)
            .is_ok_and(|p| rel.eq_ignore_ascii_case(&p.to_string_lossy())))
    }
}
fn refresh_link(item: &Path, exe: &Path) -> Outcome<()> {
    ensure_plain(item)?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetDescription(w!("Klyra"))?;
        link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
        let file: IPersistFile = link.cast()?;
        let name = HSTRING::from(item.as_os_str());
        file.Save(&name, true)?;
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(name.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}
fn with_shortcut_com<T>(f: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = f();
    unsafe { CoUninitialize() };
    result
}
fn is_user_link(item: &Path, exe: &Path) -> Outcome<bool> {
    Ok(owns_shortcut(item, exe)? || earlier_shortcut(item)?)
}
fn desktop_present() -> Outcome<bool> {
    with_shortcut_com(|| {
        let folder = known(&FOLDERID_Desktop)?;
        let exe = installed()?;
        Ok(["Klyra.lnk", "Clevo 光律.lnk"]
            .iter()
            .any(|s| is_user_link(&folder.join(s), &exe).unwrap_or(false)))
    })
}
// None migrates existing links only. A disabled desktop checkbox never
// removes a different program's similarly named shortcut.
fn sync_folder(folder: &Path, exe: &Path, desired: Option<bool>) -> Outcome<()> {
    let target = folder.join("Klyra.lnk");
    let former = folder.join("Clevo 光律.lnk");
    let owned = is_user_link(&target, exe).unwrap_or(false);
    let renamed = is_user_link(&former, exe).unwrap_or(false);
    if desired == Some(false) {
        if owned {
            remove_known(&target)?;
        }
        if renamed {
            remove_known(&former)?;
        }
        return Ok(());
    }
    if !owned && !renamed && desired.is_none() {
        return Ok(());
    }
    if target.try_exists()? && !owned {
        if renamed {
            // Preserve the working older link when the new name is occupied.
            refresh_link(&former, exe)?;
            return Ok(());
        }
        return Err("已保留桌面上同名的其他快捷方式。".into());
    }
    if !owned || !owns_shortcut(&target, exe)? {
        refresh_link(&target, exe)?;
    }
    if renamed {
        remove_known(&former)?;
    }
    Ok(())
}
fn sync_user_links(remove: bool, desktop: Option<bool>) -> Outcome<()> {
    with_shortcut_com(|| {
        let exe = installed()?;
        let sync = |id, desired| -> Outcome<()> {
            sync_folder(
                &known(id)?,
                &exe,
                if remove { Some(false) } else { desired },
            )
        };
        let desktop = sync(&FOLDERID_Desktop, desktop);
        let start = sync(&FOLDERID_Programs, None);
        desktop.and(start)
    })
}
fn remove_owned_shortcuts(exe: &Path, remove_current: bool) -> Outcome<()> {
    let folder = known(&FOLDERID_CommonPrograms)?;
    for name in ["Clevo 光律.lnk", "Klyra.lnk"] {
        if !remove_current && name == "Klyra.lnk" {
            continue;
        }
        let item = folder.join(name);
        if owns_shortcut(&item, exe).unwrap_or(false) {
            remove_known(&item)?;
        }
    }
    Ok(())
}
fn register(exe: &Path, version: &str) -> Outcome<()> {
    let item = shortcut()?;
    ensure_plain(&item)?;
    if item.exists()
        && !owns_shortcut(&item, exe)?
        && !earlier_shortcut(&item)?
        && !owns_shortcut(&item, &installed()?)?
    {
        return Err("开始菜单中已有同名的其他程序，未覆盖该快捷方式。".into());
    }
    refresh_link(&item, exe)?;
    set_value(HKEY_LOCAL_MACHINE, REMOVE, w!("DisplayName"), "Klyra")?;
    set_value(
        HKEY_LOCAL_MACHINE,
        REMOVE,
        w!("InstallLocation"),
        &exe.parent().ok_or("无效的安装目录")?.to_string_lossy(),
    )?;
    set_value(HKEY_LOCAL_MACHINE, REMOVE, w!("DisplayVersion"), version)?;
    set_value(
        HKEY_LOCAL_MACHINE,
        REMOVE,
        w!("DisplayIcon"),
        &exe.to_string_lossy(),
    )?;
    set_value(
        HKEY_LOCAL_MACHINE,
        REMOVE,
        w!("UninstallString"),
        &format!("{} --uninstall", quoted(exe)),
    )?;
    Ok(())
}
fn unregister() -> Outcome<()> {
    let key = unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, REMOVE) };
    if key != ERROR_FILE_NOT_FOUND {
        key.ok()?;
    }
    remove_owned_shortcuts(&installed()?, true)?;
    Ok(())
}
fn remove_known(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn ensure_plain(path: &Path) -> Outcome<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 => {
            Err("安装路径含有重解析点，请检查安装目录".into())
        }
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}

struct Stage {
    live: PathBuf,
    next: PathBuf,
    previous: PathBuf,
    moved_old: bool,
    replaced: bool,
}

impl Stage {
    fn prepare(dir: &Path, from: &Path) -> Outcome<Self> {
        let stage = Self {
            live: dir.join(EXE),
            next: dir.join("flow.new"),
            previous: dir.join("flow.previous"),
            moved_old: false,
            replaced: false,
        };
        for file in [&stage.live, &stage.next, &stage.previous] {
            ensure_plain(file)?;
        }
        // Never open an existing hard link for writing.
        remove_known(&stage.next)?;
        let mut source = fs::File::open(from)?;
        let mut next = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stage.next)?;
        let copied = io::copy(&mut source, &mut next).and_then(|_| next.sync_all());
        drop(next);
        if let Err(err) = copied {
            let _ = remove_known(&stage.next);
            return Err(err.into());
        }
        Ok(stage)
    }
    fn replace(&mut self) -> Outcome<()> {
        if self.live.is_file() {
            remove_known(&self.previous)?;
            fs::rename(&self.live, &self.previous)?;
            self.moved_old = true;
        }
        fs::rename(&self.next, &self.live)?;
        self.replaced = true;
        Ok(())
    }
    fn undo(&self) -> Outcome<()> {
        if self.replaced {
            remove_known(&self.live)?;
        }
        if self.moved_old {
            fs::rename(&self.previous, &self.live)?;
        }
        remove_known(&self.next)?;
        Ok(())
    }
}

fn is_retired(name: &str) -> bool {
    let Some((pid, filename)) = name
        .strip_prefix("retired-")
        .and_then(|rest| rest.split_once('-'))
    else {
        return false;
    };
    !pid.is_empty()
        && pid.as_bytes().iter().all(u8::is_ascii_digit)
        && [
            EXE,
            FORMER_EXE,
            DRIVER,
            "ColorfulLedKeyboard.Service.exe",
            "ColorfulLedKeyboard.Tray.exe",
            classic::UNINSTALL,
            "flow.previous",
            "flow.new",
        ]
        .contains(&filename)
}
// A previous uninstall or Classic upgrade may have parked a mapped image.
// Sweep only exact names owned by setup, never folders, links or arbitrary
// user files. A mapped file can stay until the next maintenance operation.
fn clean_retired(dir: &Path) -> io::Result<usize> {
    let mut left = 0;
    for entry in dir.read_dir()? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_retired)
            && entry.file_type()?.is_file()
            && ensure_plain(&entry.path()).is_ok()
            && remove_known(&entry.path()).is_err()
        {
            left += 1;
        }
    }
    Ok(left)
}

fn clean_for_first_install(dir: &Path) -> io::Result<bool> {
    for entry in dir.read_dir()? {
        let entry = entry?;
        let name = entry.file_name();
        if !entry.file_type()?.is_file()
            || !name
                .to_str()
                .is_some_and(|s| is_retired(s) || matches!(s, "flow.new" | "migration-v1.json.new"))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn install(replace: bool) -> Outcome<()> {
    let driver_source = driver()?;
    let root = install_root()?;
    let exe = root.join(EXE);
    let record = root.join(RECORD);
    ensure_plain(&root)?;
    ensure_plain(&record)?;
    let manager = scm::manager()?;
    let mut old = if replace {
        manager.classic_for_upgrade()?
    } else {
        manager.get(false)?
    };
    let legacy = classic::Plan::inspect(old.as_ref(), replace)?;
    let existing = manager.get(true)?;
    let previous = if let Some(service) = &existing {
        previous_executable(&root, &service.config()?.1)?
    } else {
        exe.clone()
    };
    let migrating = previous != exe;
    let previous_dir = previous.parent().ok_or("无效的原安装位置")?;
    let relocating = previous_dir != root;
    let previous_record = previous_dir.join(RECORD);
    ensure_plain(&previous_record)?;
    if migrating
        && (!previous_record.is_file()
            || exe.exists()
            || !previous.is_file()
            || (relocating && record.exists()))
    {
        return Err("无法确认旧版安装或新版文件已存在，已保留现有文件。".into());
    }
    let old_version = get_value(HKEY_LOCAL_MACHINE, REMOVE, w!("DisplayVersion"));
    if root.exists() && !record.is_file() && !clean_for_first_install(&root)? {
        return Err("安装目录内存在未识别的文件，已保留原内容".into());
    }
    let actual = Former::capture(old.as_ref()).map_err(|e| format!("读取旧键盘服务失败。{e}"))?;
    let prior =
        Former::capture(existing.as_ref()).map_err(|e| format!("读取 Klyra 服务失败。{e}"))?;
    let first = !previous_record.exists();
    let original_record = if first {
        None
    } else {
        Some(Former::read(&previous_record)?)
    };
    if legacy.is_none() {
        wizard::report(1);
    }
    if !first {
        restart::close_installed(&previous)
            .map_err(|e| format!("关闭旧版 Klyra 窗口失败，尚未替换文件。{e}"))?;
    }
    if let Some(plan) = legacy.as_ref() {
        plan.close()?;
    }
    fs::create_dir_all(&root)?;
    let driver_path = root.join(DRIVER);
    ensure_plain(&driver_path)?;
    let copy_driver = !driver_path.exists();
    let mut stage = Stage::prepare(&root, &env::current_exe()?)?;
    if first || relocating {
        let original = original_record.unwrap_or_else(|| {
            if legacy.is_some() {
                Former::default()
            } else {
                actual
            }
        });
        if let Err(e) = original.write(&record) {
            let _ = stage.undo();
            return Err(e);
        }
    }
    let mut created = None;
    let mut removed: Option<classic::Removed> = None;
    let mut registered = false;
    let mut moved_service = false;
    let result = (|| -> Outcome<()> {
        if let Some(s) = existing.as_ref() {
            s.stop()?;
        }
        if copy_driver {
            let mut source = fs::File::open(&driver_source)?;
            let mut destination = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&driver_path)?;
            io::copy(&mut source, &mut destination)?;
            destination.sync_all()?;
        }
        if let Some(plan) = legacy {
            wizard::report(1);
            let service = old.as_ref().ok_or("无法确认原版服务")?;
            service.mode(SERVICE_DISABLED.0)?;
            service.stop()?;
            removed = Some(plan.retire(service)?);
            drop(old.take());
        }
        wizard::report(2);
        stage
            .replace()
            .map_err(|e| format!("请退出 Klyra 后重试。{e}"))?;
        let flow = if let Some(s) = &existing {
            if migrating {
                s.move_binary(&previous, &exe)?;
                moved_service = true;
            }
            s.mode(2)?;
            s
        } else {
            created.insert(
                manager
                    .create(&exe)
                    .map_err(|e| format!("注册 Klyra 服务失败。{e}"))?,
            )
        };
        wizard::report(3);
        switch_services(None::<&scm::Handle>, flow, verify_pipe)?;
        registered = true;
        register(&exe, env!("CARGO_PKG_VERSION"))
            .map_err(|e| format!("创建开始菜单或卸载入口失败。{e}"))?;
        let _ = flow.update_display_name();
        let _ = remove_owned_shortcuts(&exe, false);
        if migrating {
            let _ = remove_owned_shortcuts(&previous, false);
        }
        Ok(())
    })();
    if let Err(reason) = result {
        let rollback = (|| -> Outcome<()> {
            if let Some(s) = &created {
                s.remove()?;
            }
            if let Some(s) = &existing {
                s.stop()?;
                if moved_service {
                    s.move_binary(&exe, &previous)?;
                }
            }
            stage.undo()?;
            if copy_driver {
                remove_known(&driver_path)?;
            }
            prior.restore(existing.as_ref())?;
            if registered && first {
                unregister()?;
            } else if registered && !first {
                if let Some(version) = old_version {
                    register(&previous, &version)?;
                }
            }
            Ok(())
        })();
        // Restore the previous service even if file rollback needs attention.
        let restore = if let Some(old_install) = removed {
            old_install.restore(&manager, actual)
        } else {
            actual.restore(old.as_ref())
        };
        if rollback.is_err() || restore.is_err() {
            return Err(format!(
                "安装失败：{reason}\n恢复未完成，已保留安装记录。{rollback:?} {restore:?}"
            )
            .into());
        }
        if first || relocating {
            let _ = remove_known(&record);
            let _ = fs::remove_dir(&root);
        }
        return Err(format!("安装失败，已回退。{reason}").into());
    }
    if let Some(old_install) = removed {
        old_install.finish();
    }
    let _ = remove_known(&stage.previous);
    let _ = clean_retired(&root);
    if migrating {
        let _ = remove_known(&previous);
    }
    if relocating {
        // Remove only migrated, known files, and only after the service probe
        // and registration succeeded. Preserve anything else in the old folder.
        let old_driver = previous_dir.join(DRIVER);
        if ensure_plain(&old_driver).is_ok() && matching_driver(&old_driver, &driver_path) {
            let _ = remove_known(&old_driver);
        }
        let _ = remove_known(&previous_record);
        let _ = fs::remove_dir(previous_dir);
    }
    Ok(())
}
fn matching_driver(old: &Path, new: &Path) -> bool {
    let Ok(meta) = fs::metadata(old) else {
        return false;
    };
    if !meta.is_file()
        || meta.len() > 64 * 1024 * 1024
        || fs::metadata(new).map_or(true, |n| n.len() != meta.len())
    {
        return false;
    }
    matches!((fs::read(old),fs::read(new)),(Ok(a),Ok(b)) if a==b)
}

fn uninstall() -> Outcome<()> {
    let root = install_root()?;
    ensure_plain(&root)?;
    let exe = root.join(EXE);
    let record = root.join(RECORD);
    ensure_plain(&record)?;
    let former = Former::read(&record)?;
    wizard::report(1);
    // Nothing has changed yet. Exit the desktop before its service and files
    // go away, so no window is left showing preview without hardware.
    restart::exit_installed(&exe)?;
    let manager = scm::manager()?;
    let flow = manager.get(true)?;
    let old = manager.get(false)?;
    if let Some(service) = &flow {
        service.owns(&exe)?;
        service.stop()?;
    }
    if let Err(reason) = former.restore(old.as_ref()) {
        if let Some(service) = &flow {
            let _ = service.start();
        }
        return Err(format!("旧服务未能恢复，已保留 Klyra。{reason}").into());
    }
    if let Some(service) = &flow {
        service.remove()?;
    }
    wizard::report(2);
    unregister()?;
    let mut deferred = !matches!(clean_retired(&root), Ok(0));
    for path in [
        exe,
        root.join("flow.previous"),
        root.join("flow.new"),
        root.join(DRIVER),
    ] {
        ensure_plain(&path)?;
        if remove_known(&path).is_err() {
            // The current uninstaller may still be mapped. Use a unique
            // name so reboot cleanup cannot delete a subsequent install.
            let retired = root.join(format!(
                "retired-{}-{}",
                GUID::new()?.to_u128(),
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            fs::rename(&path, &retired)?;
            // Some Windows builds reject delayed deletion even for a plain
            // Program Files path. Unregistration has already succeeded: show a
            // cleanup notice and still apply the user's uninstall choices.
            if unsafe {
                MoveFileExW(
                    &HSTRING::from(retired.as_os_str()),
                    None,
                    MOVEFILE_DELAY_UNTIL_REBOOT,
                )
            }
            .is_err()
            {
                deferred = true;
            }
        }
    }
    wizard::report(3);
    if deferred {
        wizard::report(4);
    }
    remove_known(&record)?;
    let _ = fs::remove_dir(&root);
    Ok(())
}

/// Elevated child only performs fixed-path, machine-wide work.
pub fn apply(remove: bool, replace: bool) -> Outcome<()> {
    unsafe {
        if !IsUserAnAdmin().as_bool() {
            return Err("安装或卸载键盘服务需要 Windows 管理员权限。".into());
        }
        let mutex = CreateMutexW(None, false, w!(r"Global\ClevoLightingFlow.Setup"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return Err("另一个安装进程正在运行".into());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = if remove {
            uninstall()
        } else {
            install(replace)
        };
        record_result(remove, &result);
        CoUninitialize();
        let _ = CloseHandle(mutex);
        result
    }
}

fn confirmed_cache_path(exe: &Path, root: &Path) -> bool {
    let expected = root
        .join("updates")
        .join(concat!("rust-v", env!("CARGO_PKG_VERSION")))
        .join("KlyraSetup.exe");
    exe.as_os_str().eq_ignore_ascii_case(expected.as_os_str())
}

// Open the installed desktop in the signed-in user's Explorer context.
// Launching as a direct child can inherit the caller's private AppData
// overlay, or an elevated user profile. Never pass a caller-supplied path.
fn with_desktop_shell(f: impl FnOnce(&IShellDispatch2) -> Outcome<()>) -> Outcome<()> {
    use windows::core::VARIANT;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = (|| -> Outcome<()> {
            let windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let empty = VARIANT::default();
            let desktop =
                windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
            let provider: IServiceProvider = desktop.cast()?;
            let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
            let folder: IShellFolderViewDual = background.cast()?;
            let shell: IShellDispatch2 = folder.Application()?.cast()?;
            f(&shell)
        })();
        CoUninitialize();
        result
    }
}
fn reopen() -> Outcome<()> {
    use windows::core::{BSTR, VARIANT};
    let exe = installed()?;
    ensure_plain(&exe)?;
    if !exe.is_file() {
        return Err("找不到已安装的 Klyra。".into());
    }
    let opened = with_desktop_shell(|shell| {
        let file = BSTR::from(exe.to_string_lossy().as_ref());
        let dir = VARIANT::from(install_root()?.to_string_lossy().as_ref());
        let empty = VARIANT::default();
        unsafe {
            shell.ShellExecute(
                &file,
                &empty,
                &dir,
                &VARIANT::from("open"),
                &VARIANT::from(1i32),
            )?;
        }
        Ok(())
    });
    if opened.is_err() {
        let here = env::current_exe()?;
        if unsafe { IsUserAnAdmin().as_bool() } || wizard::shell_path(&here.canonicalize()?) != here
        {
            return Err(crate::interface::label(
                "安装已完成。请从开始菜单打开 Klyra。",
                "Installation complete. Open Klyra from Start.",
            )
            .into());
        }
        Command::new(exe).current_dir(install_root()?).spawn()?;
    }
    Ok(())
}
pub fn prompt(remove: bool, confirmed: bool) -> Outcome<()> {
    let root = install_root()?;
    let earlier = has_earlier_installation(&root);
    let upgrade = root.join(RECORD).is_file() || earlier;
    let replace = !remove && classic::registered();
    let classic_start = if replace {
        let tray = quoted(&legacy_tray()?);
        Some(get_value(HKEY_CURRENT_USER, RUN, OLD).is_some_and(|v| v.eq_ignore_ascii_case(&tray)))
    } else {
        None
    };
    let app_confirmed = confirmed
        && !replace
        && !remove
        && upgrade
        && (earlier || installed()?.is_file() || root.join(FORMER_EXE).is_file())
        && {
            let path = env::current_exe()?;
            let dir = crate::profile::Store::user()?.local_dir();
            confirmed_cache_path(&path, &dir)
                || confirmed_cache_path(&path, &crate::data_paths::old_root(&dir))
        };

    let operation = wizard::run(wizard::Request {
        remove,
        upgrade,
        classic_start,
        confirmed: app_confirmed,
    });
    if let Err(e) = &operation {
        record_result(remove, &Err(format!("安装助手未完成。{e}").into()));
    }
    if !operation? && app_confirmed {
        std::process::exit(ERROR_CANCELLED.0 as i32);
    }
    Ok(())
}

/// Preview both setup flows without opening the helper or applying choices.
pub fn preview(remove: bool) -> Outcome<()> {
    wizard::preview(remove)
}

pub fn probe() -> Outcome<()> {
    // Read-only packaging check, no loading the OEM library and no UAC.
    let _ = install_root()?;
    let _ = shortcut()?;
    let _ = device::service_running()?;
    let _ = bridge::running_pid()?;
    scm::check_installed()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires an interactive Explorer desktop. Does not start any program."]
    fn can_resolve_signed_in_desktop_without_starting_an_app() -> Outcome<()> {
        with_desktop_shell(|_| Ok(()))
    }
    #[test]
    fn login_choices_only_modify_exact_installed_paths() {
        let dir = Path::new(r"C:\Program Files\Klyra");
        assert_eq!(startup_change(dir, None, Some(true)), StartupChange::Write);
        assert_eq!(startup_change(dir, None, Some(false)), StartupChange::Keep);
        assert_eq!(startup_change(dir, None, None), StartupChange::Keep);
        let new = format!("{} --background", quoted(&dir.join(EXE)));
        for v in [None, Some(true)] {
            assert_eq!(startup_change(dir, Some(&new), v), StartupChange::Keep);
        }
        assert_eq!(
            startup_change(dir, Some(&new), Some(false)),
            StartupChange::Delete
        );
        for path in earlier_paths(dir) {
            let old = format!("{} --background", quoted(&path));
            assert_eq!(startup_change(dir, Some(&old), None), StartupChange::Write);
            assert_eq!(
                startup_change(dir, Some(&old), Some(true)),
                StartupChange::Write
            );
            assert_eq!(
                startup_change(dir, Some(&old), Some(false)),
                StartupChange::Delete
            );
        }
        for other in [
            r#""D:\Downloads\KlyraSetup.exe" --background"#,
            r#""C:\Program Files\Klyra\Klyra.exe" --other"#,
            "unrelated",
        ] {
            assert_eq!(
                startup_change(dir, Some(other), Some(false)),
                StartupChange::Keep
            );
            assert_eq!(
                startup_change(dir, Some(other), Some(true)),
                StartupChange::Conflict
            );
            assert_eq!(startup_change(dir, Some(other), None), StartupChange::Keep);
        }
    }
    #[test]
    fn desktop_choice_creates_migrates_and_removes_only_owned_shortcuts() -> Outcome<()> {
        with_shortcut_com(|| {
            let dir = env::temp_dir().join(format!("klyra-options-{:?}", GUID::new()?));
            fs::create_dir(&dir)?;
            let current = dir.join(EXE);
            let unrelated = dir.join("other.exe");
            let shortcut = dir.join("Klyra.lnk");
            let former = dir.join("Clevo 光律.lnk");
            fs::write(&current, b"app")?;
            fs::write(&unrelated, b"other")?;
            sync_folder(&dir, &current, None)?;
            assert!(!shortcut.exists());
            sync_folder(&dir, &current, Some(true))?;
            assert!(owns_shortcut(&shortcut, &current)?);
            sync_folder(&dir, &current, None)?;
            assert!(owns_shortcut(&shortcut, &current)?);
            fs::rename(&shortcut, &former)?;
            sync_folder(&dir, &current, None)?;
            assert!(owns_shortcut(&shortcut, &current)?);
            assert!(!former.exists());
            sync_folder(&dir, &current, Some(false))?;
            assert!(!shortcut.exists());
            refresh_link(&shortcut, &unrelated)?;
            assert!(sync_folder(&dir, &current, Some(true)).is_err());
            sync_folder(&dir, &current, Some(false))?;
            assert!(owns_shortcut(&shortcut, &unrelated)?);
            for f in [shortcut, unrelated, current] {
                fs::remove_file(f)?;
            }
            fs::remove_dir(dir)?;
            Ok(())
        })
    }
    #[test]
    fn only_exact_installed_commands_can_migrate() -> Outcome<()> {
        let dir = Path::new(r"C:\Program Files\Klyra");
        for file in std::iter::once(dir.join(EXE)).chain(earlier_paths(dir)) {
            assert_eq!(previous_executable(dir, &scm::binary(&file))?, file);
        }
        for other in [
            r#""D:\Apps\Klyra.exe" --service"#,
            r#""C:\Program Files\ClevoLightingFlow\clevo-rgb.exe" --service --extra"#,
            r#""C:\Program Files\ClevoLightingFlow\Other.exe" --service"#,
            r#""C:\Program Files\ClevoLightingFlow\Klyra.exe" --background"#,
        ] {
            assert!(previous_executable(dir, other).is_err())
        }
        Ok(())
    }
    #[test]
    fn moving_an_install_preserves_recovery_state_and_does_not_match_unrelated_drivers(
    ) -> Outcome<()> {
        let base = env::temp_dir().join(format!("klyra-relocate-{:?}", GUID::new()?));
        let old = base.join(FORMER_FOLDER);
        let new = base.join(crate::data_paths::ROOT);
        fs::create_dir_all(&old)?;
        fs::create_dir(&new)?;
        fs::write(old.join(EXE), b"old program")?;
        fs::write(old.join(DRIVER), b"oem")?;
        fs::write(new.join(DRIVER), b"new")?;
        assert!(!matching_driver(&old.join(DRIVER), &new.join(DRIVER)));
        fs::copy(old.join(DRIVER), new.join(DRIVER))?;
        assert!(matching_driver(&old.join(DRIVER), &new.join(DRIVER)));
        assert!(!has_earlier_installation(&new));
        let old_mode = Former {
            mode: Some(3),
            running: false,
        };
        old_mode.write(&old.join(RECORD))?;
        assert!(has_earlier_installation(&new));
        let candidate = previous_executable(&new, &scm::binary(&old.join(EXE)))?;
        assert_eq!(candidate, old.join(EXE));
        Former::read(&old.join(RECORD))?.write(&new.join(RECORD))?;
        assert_eq!(Former::read(&new.join(RECORD))?, old_mode);
        assert_eq!(Former::read(&old.join(RECORD))?, old_mode);
        fs::remove_dir_all(base)?;
        Ok(())
    }
    #[test]
    fn verify_rebranded_shortcut_targets_and_rollback() -> Outcome<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        let dir = env::temp_dir().join(format!("klyra-link-{:?}", GUID::new()?));
        fs::create_dir(&dir)?;
        let old = dir.join(FORMER_EXE);
        let new = dir.join(EXE);
        let other = dir.join("other.exe");
        let item = dir.join("Klyra.lnk");
        fs::write(&old, b"original")?;
        fs::write(&other, b"third-party")?;
        refresh_link(&item, &old)?;
        assert!(owns_shortcut(&item, &old)?);
        assert!(!owns_shortcut(&item, &other)?);
        let mut stage = Stage::prepare(&dir, &other)?;
        stage.replace()?;
        refresh_link(&item, &new)?;
        assert_eq!(fs::read(&old)?, b"original");
        assert!(owns_shortcut(&item, &new)?);
        stage.undo()?;
        refresh_link(&item, &old)?;
        assert!(owns_shortcut(&item, &old)?);
        assert!(!new.exists());
        assert_eq!(fs::read(&other)?, b"third-party");
        for path in [item, old, other] {
            fs::remove_file(path)?;
        }
        fs::remove_dir(dir)?;
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
    #[test]
    #[ignore = "Read-only inspection of installed Klyra shortcuts on a development PC"]
    fn inspect_current_shell_links() -> Outcome<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        let new = installed()?;
        for id in [
            &FOLDERID_Desktop,
            &FOLDERID_CommonPrograms,
            &FOLDERID_Programs,
        ] {
            let item = known(id)?.join("Klyra.lnk");
            if !item.is_file() {
                continue;
            }
            let prior = earlier_shortcut(&item)?;
            let current = owns_shortcut(&item, &new)?;
            eprintln!(
                "Klyra shortcut {:?}: previous={prior}, current={current}",
                item
            );
            assert!(prior ^ current);
        }
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
    #[test]
    fn only_the_versioned_per_user_cache_can_use_the_in_app_confirmation() {
        let base = Path::new(r"C:\Users\LocalApp\ClevoLEDKeyboardControl");
        let good = base
            .join("updates")
            .join(concat!("rust-v", env!("CARGO_PKG_VERSION")))
            .join("KlyraSetup.exe");
        assert!(confirmed_cache_path(&good, base));
        assert!(!confirmed_cache_path(&base.join("KlyraSetup.exe"), base));
        assert!(!confirmed_cache_path(
            &good.with_file_name("another.exe"),
            base
        ));
    }
    #[test]
    fn pending_deletes_allow_an_immediate_reinstall_but_other_files_are_protected() -> Outcome<()> {
        let dir = env::temp_dir().join(format!("flow-retired-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let retired = dir.join("retired-2837-clevo-rgb.exe");
        let file = dir.join("retired-2837-user.txt");
        fs::write(&retired, b"mapped")?;
        assert!(clean_for_first_install(&dir)?);
        // Files parked after a Classic replacement use their original names.
        for name in [
            "ColorfulLedKeyboard.Service.exe",
            "ColorfulLedKeyboard.Tray.exe",
            classic::UNINSTALL,
            DRIVER,
            EXE,
        ] {
            fs::write(dir.join(format!("retired-2837-{name}")), b"mapped")?;
            assert!(clean_for_first_install(&dir)?, "{name}");
            fs::remove_file(dir.join(format!("retired-2837-{name}")))?;
        }
        assert!(!is_retired(
            "retired-2837-Service\\ColorfulLedKeyboard.Service.exe"
        ));
        fs::write(&file, b"keep")?;
        assert!(!clean_for_first_install(&dir)?);
        let unrelated_dir = dir.join("retired-12-Klyra.exe");
        fs::create_dir(&unrelated_dir)?;
        assert_eq!(clean_retired(&dir)?, 0);
        assert!(unrelated_dir.is_dir());
        assert!(!retired.exists());
        assert_eq!(fs::read(&file)?, b"keep");
        fs::remove_dir(unrelated_dir)?;
        fs::remove_file(file)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
    use std::cell::Cell;
    struct Mock {
        mode: Cell<u32>,
        running: Cell<bool>,
        fail_start: bool,
    }
    impl Service for Mock {
        fn set_mode(&self, mode: u32) -> Outcome<()> {
            self.mode.set(mode);
            Ok(())
        }
        fn start(&self) -> Outcome<()> {
            if self.fail_start || self.mode.get() == 4 {
                return Err("模拟启动失败".into());
            }
            self.running.set(true);
            Ok(())
        }
        fn stop(&self) -> Outcome<()> {
            self.running.set(false);
            Ok(())
        }
    }
    #[test]
    fn repeated_upgrades_retain_the_initial_mode_and_restore_on_failed_start_or_probe(
    ) -> Outcome<()> {
        for (mode, running) in [(2, true), (2, false), (3, true), (3, false), (4, false)] {
            for fail in [0, 1, 2] {
                let old = Mock {
                    mode: Cell::new(mode),
                    running: Cell::new(running),
                    fail_start: false,
                };
                let flow = Mock {
                    mode: Cell::new(2),
                    running: Cell::new(false),
                    fail_start: fail == 1,
                };
                let original = Former {
                    mode: Some(mode),
                    running,
                };
                let switch = switch_services(Some(&old), &flow, || {
                    assert!(!old.running.get());
                    assert!(flow.running.get());
                    assert_eq!(old.mode.get(), 4);
                    if fail == 2 {
                        Err("模拟无法连接新服务".into())
                    } else {
                        Ok(())
                    }
                });
                assert_eq!(switch.is_err(), fail != 0);
                if switch.is_ok() {
                    flow.stop()?;
                    switch_services(Some(&old), &flow, || Ok(()))?;
                }
                flow.stop()?;
                original.restore(Some(&old))?;
                assert_eq!((old.mode.get(), old.running.get()), (mode, running));
            }
        }
        Ok(())
    }
    #[test]
    fn stage_rollback_restores_old_binary_and_does_not_touch_neighbours() -> Outcome<()> {
        let dir = env::temp_dir().join(format!("flow-stage-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let source = dir.join("copy");
        let old = dir.join(EXE);
        let other = dir.join("untouched");
        fs::write(&source, b"new")?;
        fs::write(&old, b"previous")?;
        fs::write(&other, b"driver")?;
        let mut stage = Stage::prepare(&dir, &source)?;
        stage.replace()?;
        assert_eq!(fs::read(&old)?, b"new");
        stage.undo()?;
        assert_eq!(fs::read(&old)?, b"previous");
        assert_eq!(fs::read(&other)?, b"driver");
        for path in [source, old, other] {
            fs::remove_file(path)?;
        }
        fs::remove_dir(dir)?;
        Ok(())
    }
    #[test]
    fn migration_records_are_bounded_and_cannot_override_program_paths() -> Outcome<()> {
        let file = env::temp_dir().join(format!("flow-former-{}.json", std::process::id()));
        let old = Former {
            mode: Some(2),
            running: true,
        };
        old.write(&file)?;
        assert_eq!(Former::read(&file)?, old);
        assert!(Former::default().write(&file).is_err());
        fs::write(&file, br#"{"version":1,"mode":99,"running":true}"#)?;
        assert!(Former::read(&file).is_err());
        fs::remove_file(file)?;
        assert_eq!(
            scm::binary(Path::new(
                r"C:\Program Files\ClevoLightingFlow\clevo-rgb.exe"
            )),
            r#""C:\Program Files\ClevoLightingFlow\clevo-rgb.exe" --service"#
        );
        Ok(())
    }
}
