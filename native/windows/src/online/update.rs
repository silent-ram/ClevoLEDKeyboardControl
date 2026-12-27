//! Klyra previews use rust-v. Stable v4+ releases are also visible to Classic.
//! All URLs are built from a fixed
//! repository and a validated version. A release without a digest is web-only.
use super::net;
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ};

pub const PROJECT: &str = "https://github.com/silent-ram/Klyra";
pub const RELEASES: &str = "https://github.com/silent-ram/Klyra/releases";
const CLASSIC_RELEASES: &str = "https://github.com/silent-ram/ClevoLEDKeyboardControl/releases";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Repository {
    Original,
    Klyra,
}
impl Repository {
    pub(super) fn slug(self) -> &'static str {
        match self {
            Self::Original => "silent-ram/ClevoLEDKeyboardControl",
            Self::Klyra => "silent-ram/Klyra",
        }
    }
    fn releases(self) -> &'static str {
        match self {
            Self::Original => CLASSIC_RELEASES,
            Self::Klyra => RELEASES,
        }
    }
}
const MAX_ASSET: usize = 64 * 1024 * 1024;
const SETUP: &str = "KlyraSetup.exe";
fn invalid() -> io::Error {
    io::Error::other(crate::interface::label(
        "无法验证更新包",
        "Package verification failed",
    ))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    file: &'static str,
    size: usize,
    digest: [u8; 32],
}
fn decode_hash(hash: &str) -> Option<[u8; 32]> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0u8; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(digest)
}
impl Asset {
    fn parse(asset: &Value, tag: &str, repo: Repository) -> Option<Self> {
        let file = match asset["name"].as_str()? {
            SETUP => SETUP,
            "ClevoFlowSetup.exe" => "ClevoFlowSetup.exe",
            _ => return None,
        };
        if asset["state"] != "uploaded"
            || asset["browser_download_url"].as_str()?
                != format!("{}/download/{tag}/{file}", repo.releases())
        {
            return None;
        }
        let size = usize::try_from(asset["size"].as_u64()?).ok()?;
        if !(1..=MAX_ASSET).contains(&size) {
            return None;
        }
        let hash = asset["digest"].as_str()?.strip_prefix("sha256:")?;
        Some(Self {
            file,
            size,
            digest: decode_hash(hash)?,
        })
    }
    // A pinned GitHub release may carry a small sha256sum sidecar with
    // the byte length in a comment. It cannot supply a URL or a filename.
    fn from_sidecar(raw: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(raw)
            .ok()?
            .trim_start_matches('\u{feff}');
        let mut lines = text.lines();
        let hash = lines.next()?.strip_suffix("  KlyraSetup.exe")?;
        let size = lines
            .next()?
            .strip_prefix("# bytes=")?
            .parse::<usize>()
            .ok()?;
        if lines.next().is_some() || !(1..=MAX_ASSET).contains(&size) {
            return None;
        }
        Some(Self {
            file: SETUP,
            size,
            digest: decode_hash(hash)?,
        })
    }
    fn verify(&self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() != self.size
            || bytes.get(..2) != Some(b"MZ")
            || Sha256::digest(bytes)[..] != self.digest
        {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    repo: Repository,
    version: Version,
    tag: String,
    asset: Option<Asset>,
}
impl Release {
    pub fn page(&self) -> String {
        format!("{}/tag/{}", self.repo.releases(), self.tag)
    }
    fn path(&self) -> io::Result<String> {
        let a = self.asset.as_ref().ok_or_else(invalid)?;
        Ok(format!(
            "/{}/releases/download/{}/{}",
            self.repo.slug(),
            self.tag,
            a.file
        ))
    }
    fn tag_version(tag: &str, preview: bool) -> Option<Version> {
        let shared = tag.starts_with('v');
        let raw = if shared {
            tag.strip_prefix('v')?
        } else {
            tag.strip_prefix("rust-v")?
        };
        if raw.len() > 48 {
            return None;
        }
        let version = Version::parse(raw).ok()?;
        if shared && (version.major < 4 || !version.pre.is_empty()) {
            return None;
        }
        if !version.build.is_empty() || raw != version.to_string() {
            return None;
        }
        if !version.pre.is_empty() {
            let n = version.pre.as_str().strip_prefix("preview.")?;
            if !preview || n.parse::<u32>().is_err() {
                return None;
            }
        }
        Some(version)
    }
    fn parse(row: &Value, preview: bool, repo: Repository) -> Option<Self> {
        if row["draft"] != false {
            return None;
        }
        let tag = row["tag_name"].as_str()?;
        let version = Self::tag_version(tag, preview)?;
        if version.pre.is_empty() && row["prerelease"] == true {
            return None;
        }
        let assets = row["assets"].as_array()?;
        let primary = assets
            .iter()
            .find(|a| a["name"] == SETUP)
            .or_else(|| assets.iter().find(|a| a["name"] == "ClevoFlowSetup.exe"));
        let asset = primary.and_then(|a| Asset::parse(a, tag, repo));
        if tag.starts_with('v') && !assets.iter().any(|a| a["name"] == SETUP) {
            return None;
        }
        Some(Self {
            repo,
            version,
            tag: tag.to_owned(),
            asset,
        })
    }
    fn with_sidecar(mut self) -> Update {
        let path = format!(
            "/{}/releases/download/{}/{SETUP}.sha256",
            self.repo.slug(),
            self.tag
        );
        if let Some(asset) = net::github_asset(&path, 512, &mut |_| true)
            .ok()
            .and_then(|v| Asset::from_sidecar(&v))
        {
            self.asset = Some(asset);
            Update::Available(self)
        } else {
            Update::Manual(self)
        }
    }
    pub fn size(&self) -> usize {
        self.asset.as_ref().map_or(0, |v| v.size)
    }
    fn download(
        &self,
        base: &Path,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> io::Result<PathBuf> {
        self.fetch(base, progress, net::github_asset)
    }
    fn fetch(
        &self,
        base: &Path,
        progress: &mut dyn FnMut(usize) -> bool,
        source: impl FnOnce(&str, usize, &mut dyn FnMut(usize) -> bool) -> io::Result<Vec<u8>>,
    ) -> io::Result<PathBuf> {
        let desired = self.asset.as_ref().ok_or_else(invalid)?;
        let cached = base
            .join("updates")
            .join(format!("rust-v{}", self.version))
            .join(SETUP);
        if cached.is_file() && self.lock_verified(&cached).is_ok() {
            return Ok(cached);
        }
        let bytes = source(&self.path()?, desired.size, progress)?;
        if !progress(bytes.len()) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.stage(base, &bytes)
    }
    fn stage(&self, base: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
        let asset = self.asset.as_ref().ok_or_else(invalid)?;
        asset.verify(bytes)?;
        let root = base.join("updates");
        let dir = root.join(format!("rust-v{}", self.version));
        for path in [base, root.as_path(), dir.as_path()] {
            fs::create_dir_all(path)?;
            plain(path)?;
        }
        let target = dir.join(SETUP);
        if target.exists() {
            plain(&target)?;
        }
        crate::profile::Store::write_new(&target, bytes)?;
        self.lock_verified(&target)?;
        Ok(target)
    }
    fn lock_verified(&self, path: &Path) -> io::Result<File> {
        let asset = self.asset.as_ref().ok_or_else(invalid)?;
        plain(path)?;
        let mut file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(path)?;
        if file.metadata()?.len() != asset.size as u64 {
            return Err(invalid());
        }
        let mut data = Vec::with_capacity(asset.size);
        (&mut file)
            .take(asset.size as u64 + 1)
            .read_to_end(&mut data)?;
        asset.verify(&data)?;
        Ok(file)
    }
    fn launch(&self, path: &Path) -> io::Result<()> {
        let _guard = self.lock_verified(path)?;
        if cfg!(test) {
            return Err(invalid());
        }
        // The calling application has already shown its explicit install action.
        // The unelevated helper can reopen the application after Restart Manager
        // closes this process. Windows still asks for administrator consent.
        let status = Command::new(path)
            .args(["--install", "--confirmed-update"])
            .status()?;
        if status.code() == Some(1223) {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}
fn plain(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        Err(invalid())
    } else {
        Ok(())
    }
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub enum Update {
    #[default]
    Idle,
    Checking,
    Current,
    NoRelease,
    CheckFailed,
    Available(Release),
    Downloading(Release),
    Ready(Release, PathBuf),
    Verifying(Release),
    Manual(Release),
    Failed(Release),
    RetryInstall(Release, PathBuf),
}
impl Update {
    #[cfg(test)]
    pub(crate) fn preview_states() -> Vec<(&'static str, Self)> {
        let v = Release {
            repo: Repository::Original,
            version: Version::parse("4.0.0-preview.3").unwrap(),
            tag: "rust-v4.0.0-preview.3".into(),
            asset: Some(Asset {
                file: SETUP,
                size: 5 * 1024 * 1024,
                digest: [0; 32],
            }),
        };
        vec![
            ("available", Self::Available(v.clone())),
            ("download", Self::Downloading(v.clone())),
            ("verified", Self::Ready(v.clone(), PathBuf::new())),
            ("failed", Self::Failed(v)),
        ]
    }
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(_) | Self::Verifying(_)
        )
    }
    pub fn found(&self) -> bool {
        matches!(
            self,
            Self::Available(_)
                | Self::Ready(..)
                | Self::Manual(_)
                | Self::Failed(_)
                | Self::Downloading(_)
                | Self::Verifying(_)
                | Self::RetryInstall(..)
        )
    }
    pub fn page(&self) -> String {
        match self {
            Self::Available(v)
            | Self::Ready(v, _)
            | Self::Verifying(v)
            | Self::Manual(v)
            | Self::Failed(v)
            | Self::RetryInstall(v, _)
            | Self::Downloading(v) => v.page(),
            _ => RELEASES.into(),
        }
    }
    pub fn card(&self) -> (String, String, &'static str) {
        let title =
            |v: &Release| crate::local_fmt!("发现 Klyra {}", "Klyra {} available", v.version);
        match self {
            Self::Idle => (
                crate::interface::label("检查更新", "Check updates").into(),
                crate::interface::label(
                    "下载和安装前会询问你",
                    "Download and install only when you choose.",
                )
                .into(),
                crate::interface::label("检查更新", "Check updates"),
            ),
            Self::Checking => (
                crate::interface::label("正在检查更新", "Checking for updates").into(),
                crate::interface::label(
                    "正在读取 GitHub 发布记录",
                    "Reading releases from GitHub…",
                )
                .into(),
                crate::interface::label("检查中", "Checking…"),
            ),
            Self::Current => (
                crate::interface::label("已是最新版本", "Up to date").into(),
                crate::interface::label("无需更新", "You have the latest version.").into(),
                crate::interface::label("重新检查", "Recheck"),
            ),
            Self::NoRelease => (
                crate::interface::label("暂无 Klyra 新版", "No Klyra release found").into(),
                crate::interface::label("可继续使用当前版本", "You can keep using this version.")
                    .into(),
                crate::interface::label("重新检查", "Recheck"),
            ),
            Self::CheckFailed => (
                crate::interface::label("暂时无法检查更新", "Cannot check for updates").into(),
                crate::interface::label(
                    "请检查网络或打开发布页",
                    "Check the network or view releases on GitHub.",
                )
                .into(),
                crate::interface::label("重试", "Retry"),
            ),
            Self::Available(v) => (
                title(v),
                crate::interface::label(
                    "下载后会自动校验安装包",
                    "The download will be checked before installation.",
                )
                .into(),
                crate::interface::label("下载并校验", "Download"),
            ),
            Self::Downloading(v) => (
                crate::local_fmt!("正在下载 {}", "Downloading {}", v.version),
                crate::interface::label(
                    "下载期间灯光正常运行",
                    "Lighting stays active while downloading.",
                )
                .into(),
                crate::interface::label("下载中", "Downloading"),
            ),
            Self::Ready(v, _) => (
                crate::local_fmt!("{} 已通过校验", "{} verified", v.version),
                crate::interface::label(
                    "安装后自动重启，保留当前设置",
                    "Klyra will restart. Your settings will be kept.",
                )
                .into(),
                crate::interface::label("确认安装", "Install now"),
            ),
            Self::Verifying(v) => (
                crate::local_fmt!("正在安装 {}", "Preparing {}", v.version),
                crate::interface::label(
                    "请确认 Windows 管理员授权",
                    "Confirm Windows administrator access.",
                )
                .into(),
                crate::interface::label("安装中", "Preparing"),
            ),
            Self::RetryInstall(v, _) => (
                crate::local_fmt!("{} 尚未安装", "{} not installed", v.version),
                crate::interface::label(
                    "已取消安装，可稍后重试",
                    "Installation canceled. Your current version is still running.",
                )
                .into(),
                crate::interface::label("重新安装", "Try again"),
            ),
            Self::Manual(v) => (
                title(v),
                crate::interface::label(
                    "缺少校验信息，请查看官方发布页",
                    "No verified package. View the official release.",
                )
                .into(),
                crate::interface::label("打开发布页", "View release"),
            ),
            Self::Failed(v) => (
                crate::local_fmt!("{} 未安装", "{} not installed", v.version),
                crate::interface::label(
                    "下载或校验失败，请重试或打开发布页",
                    "Download or verification failed. Retry or view the release.",
                )
                .into(),
                crate::interface::label("打开发布页", "View release"),
            ),
        }
    }
    pub(crate) fn check() -> Self {
        let current = env!("CARGO_PKG_VERSION");
        let original = net::atom(Repository::Original).map_or(Self::CheckFailed, |raw| {
            Self::read_feed(&raw, current, Repository::Original)
        });
        let new = net::atom(Repository::Klyra).map_or(Self::CheckFailed, |raw| {
            Self::read_feed(&raw, current, Repository::Klyra)
        });
        let (feed, repo) = Self::best_feed(original, new);
        Self::resolve(feed, repo, current)
    }
    fn best_feed(original: Self, new: Self) -> (Self, Repository) {
        use Repository::{Klyra, Original};
        match (original, new) {
            (Self::Manual(a), Self::Manual(b)) if a.version > b.version => {
                (Self::Manual(a), Original)
            }
            (_, v @ Self::Manual(_)) => (v, Klyra),
            (v @ Self::Manual(_), _) => (v, Original),
            (Self::Current, _) | (_, Self::Current) => (Self::Current, Klyra),
            (_, Self::NoRelease) => (Self::NoRelease, Klyra),
            (Self::NoRelease, _) => (Self::NoRelease, Original),
            _ => (Self::CheckFailed, Klyra),
        }
    }
    fn resolve(feed: Self, repo: Repository, current: &str) -> Self {
        let fallback = match feed {
            Self::Manual(v) => match v.with_sidecar() {
                available @ Self::Available(_) => return available,
                other => other,
            },
            Self::Current => return Self::Current,
            other => other,
        };
        // The original project's Atom feed lists recent releases. The API
        // covers older Rust tags and packages with only GitHub's asset digest.
        let mut api = net::releases(repo)
            .map_or(Self::CheckFailed, |raw| Self::read_api(&raw, current, repo));
        if matches!(api, Self::CheckFailed | Self::NoRelease)
            && matches!(fallback, Self::CheckFailed | Self::NoRelease)
        {
            let alt = if repo == Repository::Klyra {
                Repository::Original
            } else {
                Repository::Klyra
            };
            let first = api.clone();
            api = net::releases(alt)
                .map_or(Self::CheckFailed, |raw| Self::read_api(&raw, current, alt));
            if matches!(api, Self::CheckFailed) {
                api = first;
            }
        }
        match (fallback, api) {
            (Self::Manual(old), Self::Available(new)) if new.version >= old.version => {
                Self::Available(new)
            }
            (Self::Manual(old), Self::Manual(new)) if new.version > old.version => {
                new.with_sidecar()
            }
            (manual @ Self::Manual(_), _) => manual,
            (other, Self::CheckFailed) => other,
            (_, Self::Manual(v)) => v.with_sidecar(),
            (_, other) => other,
        }
    }
    #[cfg(test)]
    fn from_feed(raw: &[u8], current: &str) -> Self {
        Self::read_feed(raw, current, Repository::Original)
    }
    fn read_feed(raw: &[u8], current: &str, repo: Repository) -> Self {
        const NS: &str = "http://www.w3.org/2005/Atom";
        let Ok(current) = Version::parse(current) else {
            return Self::CheckFailed;
        };
        let Ok(text) = std::str::from_utf8(raw) else {
            return Self::CheckFailed;
        };
        let options = roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 30000,
            ..Default::default()
        };
        let Ok(doc) = roxmltree::Document::parse_with_options(text, options) else {
            return Self::CheckFailed;
        };
        let root = doc.root_element();
        if !root.has_tag_name((NS, "feed")) {
            return Self::CheckFailed;
        }
        let prefix = format!("{}/tag/", repo.releases());
        let newest = root
            .children()
            .filter(|n| n.has_tag_name((NS, "entry")))
            .flat_map(|e| e.children().filter(|n| n.has_tag_name((NS, "link"))))
            .filter_map(|n| n.attribute("href")?.strip_prefix(&prefix))
            .filter_map(|tag| Release::tag_version(tag, !current.pre.is_empty()).map(|v| (v, tag)))
            .max_by_key(|(v, tag)| (v.clone(), tag.starts_with('v')));
        match newest {
            Some((v, tag)) if v > current => Self::Manual(Release {
                repo,
                version: v,
                tag: tag.to_owned(),
                asset: None,
            }),
            Some(_) => Self::Current,
            None => Self::NoRelease,
        }
    }
    #[cfg(test)]
    fn choose(raw: &[u8], current: &str) -> Self {
        Self::read_api(raw, current, Repository::Original)
    }
    fn read_api(raw: &[u8], current: &str, repo: Repository) -> Self {
        let Ok(current) = Version::parse(current) else {
            return Self::CheckFailed;
        };
        let Ok(rows) = serde_json::from_slice::<Vec<Value>>(raw) else {
            return Self::CheckFailed;
        };
        let Some(newest) = rows
            .iter()
            .filter_map(|row| Release::parse(row, !current.pre.is_empty(), repo))
            .max_by(|a, b| a.version.cmp(&b.version))
        else {
            return Self::NoRelease;
        };
        if newest.version <= current {
            Self::Current
        } else if newest.asset.is_none() {
            Self::Manual(newest)
        } else {
            Self::Available(newest)
        }
    }
    pub(super) fn run(self, dir: &Path, progress: &mut dyn FnMut(usize) -> bool) -> Self {
        match self {
            Self::Available(v) => match v.download(dir, progress) {
                Ok(p) => Self::Ready(v, p),
                Err(_) => Self::Failed(v),
            },
            Self::Ready(v, p) | Self::RetryInstall(v, p) => {
                if v.launch(&p).is_ok() {
                    Self::RetryInstall(v, p)
                } else {
                    Self::Failed(v)
                }
            }
            _ => Self::check(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::CLASSIC_RELEASES as RELEASES;
    use super::*;
    use serde_json::json;
    const CONTENT: &[u8] = b"MZ synthetic package for the local verification test";
    fn release(tag: &str) -> Value {
        json!({"tag_name":tag,"draft":false,"prerelease":tag.contains("preview"),"assets":[
            {"name":SETUP,"browser_download_url":format!("{RELEASES}/download/{tag}/{SETUP}"),"state":"uploaded","size":CONTENT.len(),"digest":format!("sha256:{}",Sha256::digest(CONTENT).iter().map(|v|format!("{v:02x}")).collect::<String>())}
        ]})
    }
    fn choose(items: Vec<Value>) -> Update {
        Update::choose(&serde_json::to_vec(&items).unwrap(), "0.4.0-preview.2")
    }
    #[test]
    fn original_and_new_repo_choose_newest_but_do_not_mix_assets() {
        let xml = |url: &str, tag: &str| {
            format!(
                r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><link href="{url}/tag/{tag}"/></entry></feed>"#
            )
        };
        let old = Update::read_feed(
            xml(RELEASES, "v4.0.0").as_bytes(),
            "4.0.0-preview.1",
            Repository::Original,
        );
        let new = Update::read_feed(
            xml(Repository::Klyra.releases(), "v4.0.1").as_bytes(),
            "4.0.0-preview.1",
            Repository::Klyra,
        );
        let (latest, repo) = Update::best_feed(old.clone(), new);
        let same = Update::read_feed(
            xml(Repository::Klyra.releases(), "v4.0.0").as_bytes(),
            "4.0.0-preview.1",
            Repository::Klyra,
        );
        assert_eq!(Update::best_feed(old.clone(), same).1, Repository::Klyra);
        assert_eq!(super::PROJECT, "https://github.com/silent-ram/Klyra");
        assert_eq!(super::RELEASES, Repository::Klyra.releases());
        assert_eq!(repo, Repository::Klyra);
        assert_eq!(
            latest.page(),
            "https://github.com/silent-ram/Klyra/releases/tag/v4.0.1"
        );
        assert_eq!(Update::best_feed(old.clone(), Update::CheckFailed).0, old);
        let package = release("v4.0.1");
        let raw = serde_json::to_string(&[package]).unwrap();
        assert!(matches!(
            Update::read_api(raw.as_bytes(), "4.0.0", Repository::Klyra),
            Update::Manual(_)
        ));
        let result = Update::read_api(
            raw.replace(RELEASES, Repository::Klyra.releases())
                .as_bytes(),
            "4.0.0",
            Repository::Klyra,
        );
        let Update::Available(v) = result else {
            panic!()
        };
        assert_eq!(
            v.path().unwrap(),
            "/silent-ram/Klyra/releases/download/v4.0.1/KlyraSetup.exe"
        );
        assert_eq!(
            Update::read_feed(
                xml(RELEASES, "v8.0.0").as_bytes(),
                "4.0.0",
                Repository::Klyra
            ),
            Update::NoRelease
        );
    }
    #[test]
    fn stable_handoff_from_classic_never_installs_classic_or_preview_by_accident() {
        let raw = serde_json::to_vec(&[
            release("v3.6.0"),
            release("rust-v4.1.0-preview.1"),
            release("v4.0.0"),
        ])
        .unwrap();
        let Update::Available(v) = Update::choose(&raw, "3.9.0") else {
            panic!()
        };
        assert!(v.path().unwrap().ends_with("/v4.0.0/KlyraSetup.exe"));
        assert!(v.page().ends_with("/tag/v4.0.0"));
        assert_eq!(Update::choose(&raw, "4.0.0"), Update::Current);
        let mut alias = release("v4.0.1");
        alias["assets"][0]["name"] = json!("ClevoLEDKeyboardControlSetup.exe");
        assert_eq!(choose(vec![alias]), Update::NoRelease);
        let feed = format!(
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><link href="{RELEASES}/tag/v4.0.0"/></entry><entry><link href="{RELEASES}/tag/v3.6.0"/></entry></feed>"#
        );
        let u = Update::from_feed(feed.as_bytes(), "4.0.0-preview.1");
        assert_eq!(u.page(), format!("{RELEASES}/tag/v4.0.0"));
        assert_eq!(Update::from_feed(feed.as_bytes(), "4.0.0"), Update::Current);
    }
    #[test]
    fn atom_only_accepts_project_release_links_and_never_grants_execution() {
        let feed = format!(
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>rust-v99.0.0</title><link href="{RELEASES}/tag/v3.6.0"/></entry><entry><link href="https://example.com/releases/tag/rust-v88.0.0"/></entry><entry><link href="{RELEASES}/tag/rust-v0.4.1"/></entry><entry><link href="{RELEASES}/tag/rust-v0.4.2-preview.3"/></entry></feed>"#
        );
        let u = Update::from_feed(feed.as_bytes(), "0.4.0-preview.1");
        assert!(matches!(u, Update::Manual(_)));
        assert!(u.page().ends_with("rust-v0.4.2-preview.3"));
        assert_eq!(Update::from_feed(feed.as_bytes(), "0.4.1"), Update::Current);
        assert_eq!(Update::from_feed(b"<html/>", "0.4.0"), Update::CheckFailed);
        assert_eq!(
            Update::from_feed(
                br#"<!DOCTYPE feed [<!ENTITY test "invalid">]><feed>&test;</feed>"#,
                "0.4.0"
            ),
            Update::CheckFailed
        );
    }
    #[test]
    fn release_sidecar_is_bound_to_a_fixed_installer_size_and_hash() {
        let sha = Sha256::digest(CONTENT)
            .iter()
            .map(|n| format!("{n:02x}"))
            .collect::<String>();
        let text = format!("{sha}  KlyraSetup.exe\r\n# bytes={}\r\n", CONTENT.len());
        let valid = Asset::from_sidecar(text.as_bytes()).unwrap();
        valid.verify(CONTENT).unwrap();
        for bad in [
            text.replace(SETUP, "WPF.exe"),
            text.replace("# bytes=", "# bytes=-"),
            text.replace(&sha, "ab"),
            format!("{text}other"),
            format!("{sha}  {SETUP}\n# bytes=0"),
        ] {
            assert!(Asset::from_sidecar(bad.as_bytes()).is_none());
        }
    }
    #[test]
    fn wpf_and_drafts_cannot_win_and_prerelease_numbers_are_numeric() {
        let mut draft = release("rust-v1.0.0");
        draft["draft"] = json!(true);
        assert_eq!(
            choose(vec![
                draft,
                release("v3.6.0"),
                release("other-v1.0.0"),
                release("rust-v0.5.0+metadata"),
                release("rust-v0.5.0/extra")
            ]),
            Update::NoRelease
        );
        let u = choose(vec![
            release("rust-v0.4.0-preview.10"),
            release("rust-v0.4.0-preview.3"),
            release("rust-v0.4.0-preview.1"),
        ]);
        assert!(matches!(u, Update::Available(_)));
        assert!(u.page().ends_with("preview.10"));
        assert_eq!(
            choose(vec![release("rust-v0.4.0-preview.2")]),
            Update::Current
        );
        assert_eq!(
            Update::choose(
                &serde_json::to_vec(&[release("rust-v1.0.0-preview.1")]).unwrap(),
                "0.7.0"
            ),
            Update::NoRelease
        );
        assert!(matches!(
            choose(vec![release("rust-v0.4.0")]),
            Update::Available(_)
        ));
        assert_eq!(Update::choose(b"not json", "0.4.0"), Update::CheckFailed);
    }
    #[test]
    fn missing_digest_foreign_urls_and_oversized_assets_only_link_to_the_release() {
        for (field, value) in [
            ("digest", Value::Null),
            ("digest", json!("sha256:ab")),
            (
                "browser_download_url",
                json!("https://example.com/KlyraSetup.exe"),
            ),
            ("size", json!(MAX_ASSET + 1)),
            ("state", json!("new")),
            ("name", json!("ClevoWpf.exe")),
        ] {
            let mut row = release("rust-v0.5.0");
            row["assets"][0][field] = value;
            let u = choose(vec![row]);
            assert!(matches!(u, Update::Manual(_)));
            assert_eq!(u.page(), format!("{RELEASES}/tag/rust-v0.5.0"));
        }
    }
    #[test]
    fn download_cache_and_cancellation_do_not_bypass_verification() -> io::Result<()> {
        let Update::Available(v) = choose(vec![release("rust-v0.5.0")]) else {
            panic!()
        };
        let root = std::env::temp_dir().join(format!(
            "klyra-local-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        let fetch = |path: &str, size: usize, progress: &mut dyn FnMut(usize) -> bool| {
            assert_eq!(
                path,
                "/silent-ram/ClevoLEDKeyboardControl/releases/download/rust-v0.5.0/KlyraSetup.exe"
            );
            assert_eq!(size, CONTENT.len());
            if !progress(6) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(CONTENT.to_vec())
        };
        assert!(v.fetch(&root, &mut |_| false, fetch).is_err());
        assert!(!root.exists());
        let mut seen = Vec::new();
        let file = v.fetch(
            &root,
            &mut |n| {
                seen.push(n);
                true
            },
            fetch,
        )?;
        assert_eq!(seen, [6, CONTENT.len()]);
        let cached = v.fetch(&root, &mut |_| true, |_, _, _| {
            panic!("cached file was valid")
        })?;
        assert_eq!(cached, file);
        let ready = Update::Available(v.clone()).run(&root, &mut |_| true);
        assert!(matches!(ready, Update::Ready(..)));
        assert_eq!(
            ready.card().2,
            crate::interface::label("确认安装", "Install now")
        );
        fs::write(&file, b"damaged")?;
        assert!(matches!(ready.run(&root, &mut |_| true), Update::Failed(_)));
        assert_eq!(v.fetch(&root, &mut |_| true, fetch)?, file);
        assert_eq!(fs::read(&file)?, CONTENT);
        fs::remove_file(&file)?;
        fs::remove_dir(file.parent().unwrap())?;
        fs::remove_dir(root.join("updates"))?;
        fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn file_is_checked_on_download_and_again_before_execution() -> io::Result<()> {
        let Update::Available(v) = choose(vec![release("rust-v0.5.0")]) else {
            panic!()
        };
        let root = std::env::temp_dir().join(format!(
            "klyra-test-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        assert!(v.stage(&root, b"bad").is_err());
        assert!(!root.exists());
        let p = v.stage(&root, CONTENT)?;
        let guard = v.lock_verified(&p)?;
        assert!(fs::write(&p, b"change").is_err());
        drop(guard);
        let mut changed = CONTENT.to_vec();
        changed[2] ^= 1;
        fs::write(&p, changed)?;
        assert!(v.lock_verified(&p).is_err());
        fs::remove_file(&p)?;
        fs::remove_dir(p.parent().unwrap())?;
        fs::remove_dir(root.join("updates"))?;
        fs::remove_dir(root)?;
        Ok(())
    }
}
