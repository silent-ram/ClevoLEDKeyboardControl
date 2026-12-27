//! Use the Windows SDK when present. Development builds remain possible
//! with just Rust's GNU toolchain. The release script checks the resources.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn find(root: &Path, name: &str) -> Option<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|dir| dir.path().join(name))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    paths.pop()
}

fn tools() -> Option<(PathBuf, PathBuf)> {
    let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?);
    let rc = find(&root.join(r"Windows Kits\10\bin"), r"x64\rc.exe")?;
    let query = Command::new(root.join(r"Microsoft Visual Studio\Installer\vswhere.exe"))
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-utf8",
            "-property",
            "installationPath",
        ])
        .output()
        .ok()?;
    let path = PathBuf::from(String::from_utf8(query.stdout).ok()?.trim());
    let cvt = find(&path.join(r"VC\Tools\MSVC"), r"bin\Hostx64\x64\cvtres.exe")?;
    Some((rc, cvt))
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    for file in [
        "build.rs",
        "flow.rc",
        "app.manifest",
        "../../assets/klyra.ico",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    if !cfg!(windows) || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return;
    }
    let Some((rc, cvt)) = tools() else {
        println!("cargo:warning=Windows SDK or VC tools unavailable. Skipping shell metadata.");
        return;
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Cargo.toml is the only version edited by a maintainer.
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let core = version.split('-').next().unwrap();
    let revision = env::var("CARGO_PKG_VERSION_PRE")
        .unwrap_or_default()
        .strip_prefix("preview.")
        .and_then(|n| n.parse::<u16>().ok())
        .unwrap_or(0);
    let numeric = format!("{core}.{revision}");
    let icon = PathBuf::from("../../assets/klyra.ico")
        .canonicalize()
        .unwrap();
    let manifest = out.join("klyra.manifest");
    let resources = out.join("klyra.rc");
    let path = |p: &Path| {
        p.display()
            .to_string()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/")
    };
    fs::write(
        &manifest,
        fs::read_to_string("app.manifest")
            .unwrap()
            .replace("@FILE_VERSION@", &numeric),
    )
    .unwrap();
    let rc_text = fs::read_to_string("flow.rc")
        .unwrap()
        .replace("@FILE_VERSION@", &numeric)
        .replace("@FILE_PARTS@", &numeric.replace('.', ","))
        .replace("@VERSION@", &version)
        .replace(
            "@FLAGS@",
            if version.contains('-') {
                "0x2L"
            } else {
                "0x0L"
            },
        )
        .replace("@ICON@", &path(&icon))
        .replace("@MANIFEST@", &path(&manifest));
    fs::write(&resources, rc_text).unwrap();
    let res = out.join("flow.res");
    let obj = out.join("flow.obj");
    assert!(
        Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg(&resources)
            .status()
            .expect("run rc.exe")
            .success(),
        "Windows resource compilation failed"
    );
    assert!(
        Command::new(cvt)
            .args(["/NOLOGO", "/MACHINE:X64"])
            .arg(format!("/OUT:{}", obj.display()))
            .arg(res)
            .status()
            .expect("run cvtres.exe")
            .success(),
        "resource conversion failed"
    );
    println!("cargo:rustc-link-arg-bin=Klyra={}", obj.display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=Klyra=/MANIFEST:NO");
    }
}
