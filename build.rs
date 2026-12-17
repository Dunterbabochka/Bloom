use std::{env, path::PathBuf, process::Command};
fn main() {
    for f in ["Bloom.rc", "src/Bloom/Bloom.ico", "src/Bloom/app.manifest"] {
        println!("cargo:rerun-if-changed={f}");
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let out = dir.join(if msvc { "Bloom.res" } else { "Bloom.o" });
    let status = if msvc {
        Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&out)
            .arg("Bloom.rc")
            .status()
    } else {
        // No preprocessor directives in Bloom.rc. The Rust GNU linker ships without cpp.
        Command::new("windres.exe")
            .args(["--preprocessor=type", "-i", "Bloom.rc", "-O", "coff", "-o"])
            .arg(&out)
            .status()
    };
    assert!(status
        .expect("Install Windows SDK rc.exe or MinGW windres.exe")
        .success());
    println!("cargo:rustc-link-arg={}", out.display());
}
