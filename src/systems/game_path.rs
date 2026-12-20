//! Locates the game's csgo directory that holds pak01_dir.vpk.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn module_path(module: *mut std::ffi::c_void) -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buffer = vec![0u16; 260];
    loop {
        let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
        if length == 0 {
            return None;
        }
        if (length as usize) < buffer.len() {
            buffer.truncate(length as usize);
            return Some(PathBuf::from(String::from_utf16_lossy(&buffer)));
        }
        if buffer.len() > 32768 {
            return None;
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

fn locate() -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let module_name: Vec<u16> = "client.dll".encode_utf16().chain(std::iter::once(0)).collect();
        let client = unsafe { GetModuleHandleW(module_name.as_ptr()) } as *mut std::ffi::c_void;
    for module in [client, std::ptr::null_mut()] {
        let Some(loaded_path) = module_path(module) else {
            continue;
        };
        let mut current = loaded_path.parent().map(Path::to_path_buf);
        while let Some(dir) = current {
            for candidate in [dir.clone(), dir.join("csgo")] {
                if candidate.join("pak01_dir.vpk").is_file() {
                    return Some(candidate);
                }
            }
            current = dir.parent().map(Path::to_path_buf);
        }
    }
    None
}

pub fn csgo_directory() -> Option<&'static PathBuf> {
    static DIRECTORY: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIRECTORY.get_or_init(locate).as_ref()
}

