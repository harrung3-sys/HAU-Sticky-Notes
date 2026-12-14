use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app_icon.ico");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
    let res_obj = format!("{}/app_rc.o", out_dir);

    let status = Command::new("windres")
        .args(["app.rc", "-O", "coff", "-o", &res_obj])
        .status()
        .expect("Failed to run windres");
    assert!(status.success(), "windres failed");

    println!("cargo:rustc-link-arg={}", res_obj);
}
