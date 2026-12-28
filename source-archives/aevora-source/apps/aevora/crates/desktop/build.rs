//! Gives the Windows program its icon, version details and manifest.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

#[allow(dead_code)]
#[path = "../core/src/brand.rs"]
mod brand;

const ICONS: &str = "../../packaging/icons";
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../core/src/brand.rs");
    println!("cargo::rerun-if-changed={ICONS}");
    println!("cargo::rerun-if-env-changed=WINDRES");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    match resources() {
        Ok(file) => println!("cargo::rustc-link-arg-bins={}", file.display()),
        Err(problem) => println!("cargo::warning=The program gets no icon and no version details: {problem}"),
    }
}

fn resources() -> io::Result<PathBuf> {
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR is not set"))?);
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    fs::write(out.join("icon.ico"), icon()?)?;
    fs::write(out.join("app.manifest"), MANIFEST)?;
    // The linker of MSVC writes a manifest of its own.
    fs::write(out.join("app.rc"), script(!msvc))?;
    let name = if msvc { "app.res" } else { "app.o" };
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let usual = [format!("{arch}-w64-mingw32-windres"), "windres".into()];
    let programs = env::var("WINDRES").map_or(usual.to_vec(), |program| vec![program]);
    let mut last = io::Error::other("windres was not found");
    for program in programs {
        let mut command = Command::new(&program);
        command.current_dir(&out).args(["app.rc", "-O", if msvc { "res" } else { "coff" }, "-o", name]);
        match command.status() {
            Ok(status) if status.success() => return Ok(out.join(name)),
            Ok(status) => last = io::Error::other(format!("{program} failed, {status}")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// An icon file is a list of sizes followed by the pictures.
fn icon() -> io::Result<Vec<u8>> {
    let pictures: Vec<(u32, Vec<u8>)> = SIZES
        .iter()
        .map(|size| Ok((*size, fs::read(Path::new(ICONS).join(format!("icon-{size}.png")))?)))
        .collect::<io::Result<_>>()?;
    let mut file = vec![0, 0, 1, 0, pictures.len() as u8, 0];
    let mut at = 6 + 16 * pictures.len();
    for (size, picture) in &pictures {
        let side = (size % 256) as u8;
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend((picture.len() as u32).to_le_bytes());
        file.extend((at as u32).to_le_bytes());
        at += picture.len();
    }
    file.extend(pictures.into_iter().flat_map(|(_, picture)| picture));
    Ok(file)
}

fn script(manifest: bool) -> String {
    let (name, slug, about, version) = (brand::NAME, brand::SLUG, brand::TAGLINE, brand::VERSION);
    let numbers = version.split(['.', '-', '+']).filter_map(|part| part.parse::<u16>().ok());
    let numbers: Vec<String> = numbers.chain([0; 4]).take(4).map(|n| n.to_string()).collect();
    let numbers = numbers.join(",");
    let manifest = if manifest { "1 24 \"app.manifest\"" } else { "" };
    format!(
        r#"1 ICON "icon.ico"
{manifest}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "{name} contributors"
      VALUE "FileDescription", "{name}"
      VALUE "Comments", "{about}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{slug}"
      VALUE "LegalCopyright", "AGPL-3.0-or-later"
      VALUE "OriginalFilename", "{slug}.exe"
      VALUE "ProductName", "{name}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;
