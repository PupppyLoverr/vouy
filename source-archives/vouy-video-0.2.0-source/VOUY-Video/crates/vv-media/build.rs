//! Compiles the C layer and links the static FFmpeg made by `scripts/build-ffmpeg.sh`.

use std::env;
use std::path::{Path, PathBuf};

/// Users before the libraries they use, which is what static linkers need.
const LIBS: [&str; 11] = ["avfilter", "avformat", "avcodec", "swscale", "swresample", "avutil", "x264", "opus", "vpx", "dav1d", "mp3lame"];

fn main() {
    println!("cargo:rerun-if-changed=native/vvmedia.c");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=VV_FFMPEG_DIR");
    let (os, arch, abi) = (var("CARGO_CFG_TARGET_OS"), var("CARGO_CFG_TARGET_ARCH"), var("CARGO_CFG_TARGET_ENV"));
    let dir = find(&os, &arch);
    println!("cargo:rerun-if-changed={}", dir.join("lib").display());

    let mut c = cc::Build::new();
    c.file("native/vvmedia.c").include(dir.join("include")).opt_level(2).warnings(true).flag_if_supported("-Wno-unused-parameter");
    if abi == "msvc" {
        c.flag("/std:c11").define("_CRT_SECURE_NO_WARNINGS", None);
    }
    c.compile("vvmedia");

    let out = PathBuf::from(var("OUT_DIR"));
    println!("cargo:rustc-link-search=native={}", dir.join("lib").display());
    println!("cargo:rustc-link-search=native={}", out.display());
    for lib in LIBS.iter().filter(|l| has(&dir, l)) {
        println!("cargo:rustc-link-lib=static:-bundle={}", own_name(&dir, &out, lib));
    }
    zlib(&dir, &os);
    let system: &[&str] = match (os.as_str(), abi.as_str()) {
        ("windows", _) => {
            &["bcrypt", "user32", "ole32", "oleaut32", "uuid", "mfplat", "mf", "mfuuid", "strmiids", "shlwapi", "secur32", "ws2_32", "psapi", "advapi32"]
        }
        ("macos", _) => &[],
        _ => &["m", "pthread", "dl"],
    };
    for lib in system {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
    if os == "windows" && abi == "gnu" {
        // libvpx, x264 and FFmpeg use winpthreads and libgcc helpers when built with MinGW.
        println!("cargo:rustc-link-lib=static:-bundle=pthread");
        println!("cargo:rustc-link-lib=dylib=mingwex");
    }
    if os == "macos" {
        for f in ["VideoToolbox", "CoreMedia", "CoreVideo", "CoreFoundation", "CoreServices", "CoreAudio", "AudioToolbox", "Security"] {
            println!("cargo:rustc-link-lib=framework={f}");
        }
    }
}

fn var(name: &str) -> String {
    env::var(name).unwrap_or_default()
}

fn has(dir: &Path, lib: &str) -> bool {
    [format!("lib{lib}.a"), format!("{lib}.lib")].iter().any(|n| dir.join("lib").join(n).exists())
}

fn find(os: &str, arch: &str) -> PathBuf {
    if let Some(d) = env::var_os("VV_FFMPEG_DIR") {
        let d = PathBuf::from(d);
        if has(&d, "avcodec") {
            return d;
        }
        panic!("VV_FFMPEG_DIR is {} but there is no lib/libavcodec.a in it. Run scripts/build-ffmpeg.sh and point it at the output folder.", d.display());
    }
    let root = PathBuf::from(var("CARGO_MANIFEST_DIR")).join("../../third_party/ffmpeg");
    // uname says arm64 on macOS and aarch64 elsewhere.
    let names: &[&str] = if arch == "aarch64" { &["arm64", "aarch64"] } else { &[arch] };
    for n in names {
        let d = root.join(format!("{os}-{n}"));
        if has(&d, "avcodec") {
            return d.canonicalize().map(plain).unwrap_or(d);
        }
    }
    panic!("FFmpeg is not built for {os}-{arch}. Run scripts/build-ffmpeg.sh {os}, or set VV_FFMPEG_DIR to a folder with lib and include.");
}

/// Gives a library a name that no system library has. Other crates add the system's folders to the search path, and a `libvpx.a`
/// found there first would not fit the FFmpeg here.
fn own_name(dir: &Path, out: &Path, lib: &str) -> String {
    for (from, to) in [(format!("lib{lib}.a"), format!("libvv_{lib}.a")), (format!("{lib}.lib"), format!("vv_{lib}.lib"))] {
        let (from, to) = (dir.join("lib").join(from), out.join(to));
        if from.exists() {
            let _ = std::fs::remove_file(&to);
            if std::fs::hard_link(&from, &to).is_ok() || std::fs::copy(&from, &to).is_ok() {
                return format!("vv_{lib}");
            }
        }
    }
    lib.into()
}

/// Linkers do not like the `\\?\` prefix that Windows adds.
fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) => PathBuf::from(s),
        None => p,
    }
}

/// Uses a static zlib so that a Linux binary needs nothing beyond glibc. macOS always has its own.
fn zlib(dir: &Path, os: &str) {
    if os == "macos" {
        println!("cargo:rustc-link-lib=dylib=z");
        return;
    }
    if ["libz.a", "z.lib", "zlibstatic.lib", "zlib.lib"].iter().any(|n| dir.join("lib").join(n).exists()) {
        let name = ["zlibstatic", "zlib"].into_iter().find(|n| dir.join("lib").join(format!("{n}.lib")).exists()).unwrap_or("z");
        println!("cargo:rustc-link-lib=static:-bundle={name}");
        return;
    }
    // The compiler knows where the system keeps libz.a. A private copy avoids adding the whole system folder.
    let found = cc::Build::new().try_get_compiler().ok().and_then(|c| c.to_command().arg("-print-file-name=libz.a").output().ok());
    let path = found.map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    let out = PathBuf::from(var("OUT_DIR"));
    match path {
        Some(p) if p.is_absolute() && std::fs::copy(&p, out.join("libvvz.a")).is_ok() => {
            println!("cargo:rustc-link-search=native={}", out.display());
            println!("cargo:rustc-link-lib=static:-bundle=vvz");
        }
        _ => {
            println!("cargo:warning=No static zlib was found, so the program will need the system's libz. Install zlib1g-dev or zlib-static.");
            println!("cargo:rustc-link-lib=dylib=z");
        }
    }
}
