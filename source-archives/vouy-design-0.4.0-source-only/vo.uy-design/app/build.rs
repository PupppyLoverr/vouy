fn main() {
    println!("cargo:rerun-if-changed=assets");
    // The main thread of Windows programs has too little stack for deeply nested layers.
    let target = |name| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let msvc = target("CARGO_CFG_TARGET_ENV") == "msvc";
    let flag = if msvc { "/STACK:8388608" } else { "-Wl,--stack,8388608" };
    println!("cargo:rustc-link-arg-bins={flag}");
    // The resource compiler for msvc only runs on Windows.
    if msvc && !cfg!(windows) {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409);
    res.set_icon("assets/icon/vouy-design.ico");
    res.set("ProductName", "vo.uy Design");
    res.set("FileDescription", "vo.uy Design");
    res.set("CompanyName", "Woozlit");
    res.set("OriginalFilename", "vouy-design.exe");
    // The manifest comes from gpui, or from packaging/windows/build-from-linux.sh.
    res.compile().expect("the Windows resources could not be compiled");
}
