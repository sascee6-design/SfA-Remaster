use std::path::Path;

fn main() {
    // Production machines may have only the SONAME (libwayland-server.so.0) or the dev symlink.
    let dirs = [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib64",
        "/usr/lib",
        "/lib/x86_64-linux-gnu",
        "/lib64",
        "/lib",
    ];
    for dir in dirs {
        let base = Path::new(dir);
        if base.join("libwayland-server.so").exists() {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=dylib=wayland-server");
            println!("cargo:rerun-if-changed=build.rs");
            return;
        }
        if base.join("libwayland-server.so.0").exists() {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-arg=-l:libwayland-server.so.0");
            println!("cargo:rerun-if-changed=build.rs");
            return;
        }
    }
    println!("cargo:warning=libwayland-server.so.0 was not found");
    println!("cargo:rustc-link-lib=dylib=wayland-server");
    println!("cargo:rerun-if-changed=build.rs");
}
