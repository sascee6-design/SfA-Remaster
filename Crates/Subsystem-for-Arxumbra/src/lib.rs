//! Subsystem-for-Arxumbra — archive behavior, libwayland-server compositor.
//!
//! `unsafe` is denied crate-wide and enabled only in `block` (the no-op waker)
//! and `compositor::ffi` (libwayland). Parsing and KTX2 checks are pure.
//! A missing entry file or socket stops in `halt` before the window exists.

#![deny(unsafe_code)]
// The archive package is `Subsystem-for-Arxumbra`; `main.rs` calls that name.
#![allow(non_snake_case)]

mod app;
mod block;
mod compositor;
mod entry;
mod gpu;
mod ktx2;

#[cold]
pub(crate) fn halt() -> ! {
    std::process::exit(1);
}

pub fn run(entry_path: &str) {
    let bytes = match std::fs::read(entry_path) {
        Ok(bytes) => bytes,
        Err(_) => halt(),
    };
    let spec = entry::parse(&bytes);
    match spec.kind {
        0 | 1 => {}
        2 => {
            compositor::spawn_compositor();
            app::run_window(&spec.sprites);
        }
        _ => halt(),
    }
}
