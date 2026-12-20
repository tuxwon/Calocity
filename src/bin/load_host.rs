//! Loads calocity.dll with LoadLibraryA, the same call a standard injector
//! makes, and reports whether the process survived the load and the init
//! thread. Run from the crate root:
//!
//!   cargo run --release --bin load_host -- target/release/calocity.dll

#![allow(clippy::all)]
use std::ffi::c_void;

extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn GetModuleHandleA(name: *const u8) -> *mut c_void;
}

fn wide_path(path: &str) -> Vec<u8> {
    let mut out = path.as_bytes().to_vec();
    out.push(0);
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "target/release/calocity.dll".into());
    if unsafe { GetModuleHandleA(b"client.dll\0".as_ptr()) }.is_null() {
        println!("host: client.dll is not loaded, so pattern and interface lookups will fail by design");
    }
    let module = unsafe { LoadLibraryA(wide_path(&path).as_ptr()) };
    if module.is_null() {
        println!(
            "host: LoadLibraryA failed, win32 error {}",
            std::io::Error::last_os_error()
        );
        std::process::exit(1);
    }
    println!("host: loaded at {module:p}, waiting for the init thread");
    std::thread::sleep(std::time::Duration::from_secs(3));
    println!("host: process survived init, unloading");
    unsafe { FreeLibrary(module) };
    println!("host: unloaded cleanly");
}
