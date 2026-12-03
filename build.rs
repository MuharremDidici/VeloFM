use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/velofm.ico");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("assets").join("velofm.ico");
    if !ico_path.exists() {
        panic!("Missing Windows app icon asset at {}", ico_path.display());
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.3.2".to_string());
    let mut parts = version
        .split(['.', '-'])
        .filter_map(|s| s.parse::<u16>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(3);
    let patch = parts.next().unwrap_or(2);

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let rc_content = format!(
        r#"#include <winver.h>

1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "VeloFM\0"
            VALUE "FileDescription", "VeloFM - Ultra-Fast Native Windows File Explorer\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "velofm.exe\0"
            VALUE "OriginalFilename", "velofm.exe\0"
            VALUE "ProductName", "VeloFM\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let rc_path = out_dir.join("velofm.rc");
    fs::write(&rc_path, rc_content).expect("write velofm.rc");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let obj_path = out_dir.join("velofm_res.o");
        let windres = find_tool(&["windres.exe", "x86_64-w64-mingw32-windres.exe", "windres"])
            .expect("windres not found in PATH for x86_64-pc-windows-gnu resource compilation");
        let status = Command::new(&windres)
            .args([
                "-i",
                &rc_path.to_string_lossy(),
                "-O",
                "coff",
                "-o",
                &obj_path.to_string_lossy(),
            ])
            .status()
            .expect("invoke windres");
        assert!(status.success(), "windres failed with status {status}");
        println!("cargo:rustc-link-arg-bin=velofm={}", obj_path.display());
    } else {
        let res_path = out_dir.join("velofm.res");
        let rc_exe = find_msvc_rc_exe()
            .expect("Windows SDK rc.exe not found for MSVC resource compilation");
        let status = Command::new(&rc_exe)
            .args(["/nologo", "/fo", &res_path.to_string_lossy()])
            .arg(&rc_path)
            .status()
            .expect("invoke rc.exe");
        assert!(status.success(), "rc.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bin=velofm={}", res_path.display());
    }
}

fn find_tool(names: &[&str]) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_msvc_rc_exe() -> Option<PathBuf> {
    if let Some(p) = find_tool(&["rc.exe"]) {
        return Some(p);
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if kits_bin.is_dir() {
        let mut versions: Vec<PathBuf> = fs::read_dir(kits_bin)
            .ok()?
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
