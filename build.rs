use std::process::Command;
fn main() {
    println!("cargo:rerun-if-changed=src/capture.c");
    let dir = std::env::var("OUT_DIR").unwrap();
    let flags = Command::new("pkg-config")
        .args(["--cflags", "libpipewire-0.3"])
        .output()
        .unwrap();
    assert!(
        flags.status.success(),
        "PipeWire development headers required"
    );
    let obj = format!("{dir}/capture.o");
    assert!(Command::new("cc")
        .args(["-O2", "-fPIC", "-Wall", "-c", "src/capture.c", "-o", &obj])
        .args(
            std::str::from_utf8(&flags.stdout)
                .unwrap()
                .split_whitespace()
        )
        .status()
        .unwrap()
        .success());
    assert!(Command::new("ar")
        .args(["crs", &format!("{dir}/libcapture.a"), &obj])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=capture");
    println!("cargo:rustc-link-lib=pipewire-0.3");
}
