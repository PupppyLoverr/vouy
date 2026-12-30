use std::path::PathBuf;
use std::process::Command;

fn main() {
    let zig = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../zig");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("zig");
    for part in ["build.zig", "build.zig.zon", "src"] {
        println!("cargo:rerun-if-changed={}", zig.join(part).display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=VOUY_DESIGN_ZIG");
    println!("cargo:rerun-if-env-changed=VOUY_DESIGN_ZIG_TARGET");

    let program = std::env::var("VOUY_DESIGN_ZIG").unwrap_or_else(|_| "zig".into());
    let mut cmd = Command::new(&program);
    cmd.current_dir(&zig).args(["build", "-Doptimize=ReleaseFast", "--prefix"]).arg(&out).arg("--cache-dir").arg(out.join("cache"));
    if let Some(target) = target() {
        cmd.arg(format!("-Dtarget={target}"));
    }
    match cmd.status() {
        Ok(status) if status.success() => {}
        Ok(status) => panic!("the Zig kernel did not build ({status})"),
        Err(e) => panic!("could not run `{program}`: {e}. Install Zig 0.17.1 or set VOUY_DESIGN_ZIG"),
    }
    println!("cargo:rustc-link-search=native={}", out.join("lib").display());
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") == "windows" && var("CARGO_CFG_TARGET_ENV") == "gnu" {
        // Zig names the file as for msvc, and rustc looks for libvouy_design_kernel.a.
        println!("cargo:rustc-link-lib=static:+verbatim=vouy_design_kernel.lib");
    } else {
        println!("cargo:rustc-link-lib=static=vouy_design_kernel");
    }
}

fn target() -> Option<String> {
    if let Ok(target) = std::env::var("VOUY_DESIGN_ZIG_TARGET") {
        return Some(target);
    }
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let arch = match var("CARGO_CFG_TARGET_ARCH").as_str() {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    Some(match (var("CARGO_CFG_TARGET_OS").as_str(), var("CARGO_CFG_TARGET_ENV").as_str()) {
        ("linux", "musl") => format!("{arch}-linux-musl"),
        ("linux", _) => format!("{arch}-linux-gnu"),
        ("windows", "msvc") => format!("{arch}-windows-msvc"),
        ("windows", _) => format!("{arch}-windows-gnu"),
        ("macos", _) => format!("{arch}-macos"),
        _ => return None,
    })
}
