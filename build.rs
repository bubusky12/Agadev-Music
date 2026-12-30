// Windows icon/version resources are compiled at build time, never at runtime.
use std::{env, path::PathBuf, process::Command};

fn main() {
    for file in [
        "assets/agadev.rc",
        "assets/app-icon.ico",
        "assets/app-icon.png",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let resource = "assets/agadev.rc";
    let (mut command, compiled) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let compiled = out.join("agadev.res");
        let mut cmd = Command::new(env::var_os("RC").unwrap_or_else(|| "rc.exe".into()));
        cmd.arg("/nologo").arg("/fo").arg(&compiled).arg(resource);
        (cmd, compiled)
    } else {
        let compiled = out.join("agadev-resource.o");
        let target = env::var("TARGET").expect("TARGET");
        let default = if env::var("HOST").ok().as_deref() == Some(target.as_str()) {
            "windres".to_owned()
        } else {
            format!("{}-w64-mingw32-windres", target.split('-').next().unwrap())
        };
        let mut cmd = Command::new(env::var_os("WINDRES").unwrap_or_else(|| default.into()));
        cmd.arg("-i")
            .arg(resource)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&compiled);
        (cmd, compiled)
    };
    assert!(
        command
            .status()
            .expect("Windows resource compiler not available")
            .success(),
        "Windows icon resource compilation failed"
    );
    println!("cargo:rustc-link-arg={}", compiled.display());
}
