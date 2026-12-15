use std::path::{Path, PathBuf};
use std::process::Command;

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(p) = find_in_path("rc.exe") {
        return Some(p);
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if kits_bin.is_dir() {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(kits_bin) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("x64").join("rc.exe");
                if candidate.is_file() {
                    candidates.push(candidate);
                }
            }
        }
        candidates.sort();
        if let Some(newest) = candidates.pop() {
            return Some(newest);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app_icon.ico");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let windres_path = find_in_path("windres.exe").or_else(|| find_in_path("windres"));

    if target_env == "msvc" || windres_path.is_none() {
        let rc_exe = find_rc_exe().expect("Failed to locate rc.exe (Windows SDK) or windres");
        let res_file = Path::new(&out_dir).join("app_rc.res");
        let status = Command::new(rc_exe)
            .arg("/nologo")
            .arg(format!("/fo{}", res_file.display()))
            .arg("app.rc")
            .status()
            .expect("Failed to run rc.exe");
        assert!(status.success(), "rc.exe failed");
        println!("cargo:rustc-link-arg={}", res_file.display());
    } else {
        let windres = windres_path.unwrap();
        let res_obj = Path::new(&out_dir).join("app_rc.o");
        let status = Command::new(windres)
            .args(["app.rc", "-O", "coff", "-o"])
            .arg(&res_obj)
            .status()
            .expect("Failed to run windres");
        assert!(status.success(), "windres failed");
        println!("cargo:rustc-link-arg={}", res_obj.display());
    }
}
