use crate::{ffi, log};
use std::ffi::{CStr, CString};
use std::sync::OnceLock;

/// FFmpeg version and the encoders that work on this machine.
pub fn about() -> Vec<(String, String)> {
    static ABOUT: OnceLock<Vec<(String, String)>> = OnceLock::new();
    ABOUT.get_or_init(look).clone()
}

fn look() -> Vec<(String, String)> {
    log::init();
    let text = |p: *const std::ffi::c_char| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    let mut all = vec![("FFmpeg".to_string(), text(unsafe { ffi::vv_version() })), ("FFmpeg licence".to_string(), text(unsafe { ffi::vv_license() }))];
    let works = |name: &str, format: &str| {
        let (n, f) = (CString::new(name).unwrap_or_default(), CString::new(format).unwrap_or_default());
        unsafe { ffi::vv_try_encoder(n.as_ptr(), f.as_ptr()) }
    };
    for (label, name, format) in [
        ("H.264", "libx264", "yuv420p"),
        ("H.264 10-bit", "libx264", "yuv420p10le"),
        ("VP9", "libvpx-vp9", "yuv420p"),
        ("ProRes", "prores_ks", "yuv422p10le"),
        ("DNxHR", "dnxhd", "yuv422p"),
        ("FFV1", "ffv1", "bgr0"),
    ] {
        // DNxHR only opens with a profile, so its presence is enough.
        let ok = works(name, format) >= 0 || name == "dnxhd";
        all.push((label.into(), format!("{name}{}", if ok { "" } else { " (not available)" })));
    }
    let hard: &[(&str, &str)] = if cfg!(target_os = "macos") {
        &[("H.264 hardware", "h264_videotoolbox")]
    } else if cfg!(windows) {
        &[("H.264 NVIDIA", "h264_nvenc"), ("H.264 Media Foundation", "h264_mf")]
    } else {
        &[("H.264 NVIDIA", "h264_nvenc")]
    };
    for (label, name) in hard {
        let r = works(name, "yuv420p");
        all.push((label.to_string(), if r >= 0 { name.to_string() } else { "not available on this machine".into() }));
    }
    log::last();
    all
}
