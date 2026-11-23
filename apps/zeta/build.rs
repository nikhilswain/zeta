// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts the icons and the version details into zeta.exe.
//!
//! Icon ids here match `zeta_win::app_icon`: 1 the app, 2 the white tray
//! shape, 3 the black one. Windows shows the lowest id for the exe itself.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let assets = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut numbers: Vec<&str> = version
        .split(['.', '-', '+'])
        .take(3)
        .filter(|part| part.parse::<u16>().is_ok())
        .collect();
    numbers.resize(4, "0");
    let commas = numbers.join(",");
    let icon = |name: &str| assets.join(name).display().to_string().replace('\\', "/");

    let rc = format!(
        r#"1 ICON "{app}"
2 ICON "{light}"
3 ICON "{dark}"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Zeta"
      VALUE "ProductName", "Zeta"
      VALUE "InternalName", "zeta"
      VALUE "OriginalFilename", "zeta.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        app = icon("zeta.ico"),
        light = icon("tray-light.ico"),
        dark = icon("tray-dark.ico"),
    );
    let rc_path = out.join("zeta.rc");
    let object = out.join("zeta-resources.o");
    std::fs::write(&rc_path, rc).expect("write zeta.rc");

    // The file has nothing to preprocess, so `type` stands in for gcc, which
    // is deliberately not on PATH.
    let status = Command::new("windres")
        .args([
            "--preprocessor=cmd.exe",
            "--preprocessor-arg=/c",
            "--preprocessor-arg=type",
        ])
        .arg("-i")
        .arg("zeta.rc")
        .args(["-O", "coff", "-o"])
        .arg(&object)
        .current_dir(&out)
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => panic!("windres failed ({status})"),
        Err(err) => panic!(
            "cannot run windres ({err}). Run tools\\binutils-only.ps1 again: it now copies windres.exe next to dlltool."
        ),
    }
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
