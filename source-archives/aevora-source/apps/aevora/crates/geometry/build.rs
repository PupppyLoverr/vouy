use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::{env, io};

const SOURCE: &str = "zig/geometry.zig";
const OLDEST_ZIG: (u32, u32) = (0, 17);

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={SOURCE}");
    println!("cargo::rerun-if-env-changed=ZIG");
    match build() {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            println!("cargo::error={problem}");
            ExitCode::FAILURE
        }
    }
}

fn build() -> Result<(), String> {
    let zig = env::var_os("ZIG").unwrap_or_else(|| "zig".into());
    check_version(&zig.to_string_lossy(), Command::new(&zig).arg("version").output())?;

    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    let library = if cargo("CARGO_CFG_TARGET_ENV") == "msvc" { "geometry_zig.lib" } else { "libgeometry_zig.a" };
    let optimize = if cargo("OPT_LEVEL") == "0" { "safe" } else { "fast" };
    let result = Command::new(&zig)
        .args(["build-lib", SOURCE, "--name", "geometry_zig", "-target", &target()?, "-mcpu", "baseline"])
        .args(["-O", optimize, "-fPIC", "-fsingle-threaded", "-fno-compiler-rt", "-fno-ubsan-rt"])
        .args(["-fno-stack-check", "-fno-stack-protector", "-fno-lto"])
        .arg(if cargo("DEBUG") == "false" { "-fstrip" } else { "-fno-strip" })
        .arg(format!("-femit-bin={}", out.join(library).display()))
        .arg("--cache-dir")
        .arg(out.join("zig-cache"))
        .arg("--global-cache-dir")
        .arg(out.join("zig-global-cache"))
        .status()
        .map_err(|e| format!("Zig did not start: {e}"))?;
    if !result.success() {
        return Err(format!("Zig could not compile crates/geometry/{SOURCE}. See its messages."));
    }
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=geometry_zig");
    Ok(())
}

fn cargo(name: &str) -> String {
    env::var(name).unwrap_or_default()
}

fn check_version(zig: &str, asked: io::Result<std::process::Output>) -> Result<(), String> {
    let (major, minor) = OLDEST_ZIG;
    let need = format!("This app needs Zig {major}.{minor} or newer");
    let how = "Install it from https://ziglang.org/download or set ZIG to its path.";
    let answer = asked.map_err(|e| format!("{need}, but `{zig}` did not start ({e}). {how}"))?;
    let version = String::from_utf8_lossy(&answer.stdout).trim().to_owned();
    let mut parts = version.split('.').map_while(|part| part.parse::<u32>().ok());
    match (parts.next(), parts.next()) {
        (Some(a), Some(b)) if (a, b) >= OLDEST_ZIG => Ok(()),
        (Some(_), Some(_)) => Err(format!("{need}, but `{zig}` is {version}. {how}")),
        _ => Err(format!("{need}, but `{zig} version` did not answer with a version. {how}")),
    }
}

fn target() -> Result<String, String> {
    let (arch, os, abi) = (cargo("CARGO_CFG_TARGET_ARCH"), cargo("CARGO_CFG_TARGET_OS"), cargo("CARGO_CFG_TARGET_ENV"));
    let system = match (arch.as_str(), os.as_str(), abi.as_str()) {
        ("x86_64" | "aarch64", "linux", "gnu" | "musl") => format!("linux-{abi}"),
        ("x86_64" | "aarch64", "windows", "gnu" | "msvc") => format!("windows-{abi}"),
        ("x86_64", "macos", _) => "macos.10.12".into(),
        ("aarch64", "macos", _) => "macos.11.0".into(),
        _ => return Err(format!("The Zig part is not set up for {}.", cargo("TARGET"))),
    };
    Ok(format!("{arch}-{system}"))
}
