use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
    Fatal,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO ",
            Level::Warning => "WARN ",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }
}

struct Sink {
    file: Option<File>,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();
static MODULE_RANGE: OnceLock<(usize, usize)> = OnceLock::new();
static PHASE: OnceLock<Mutex<String>> = OnceLock::new();

fn phase_slot() -> &'static Mutex<String> {
    PHASE.get_or_init(|| Mutex::new(String::from("none")))
}

/// Names the current initialization stage. A fault report carries it, so the
/// next crash points at the stage that died instead of the module list.
pub fn set_phase(phase: &str) {
    let mut slot = phase_slot().lock().unwrap_or_else(|e| e.into_inner());
    slot.clear();
    slot.push_str(phase);
}

pub fn phase() -> String {
    phase_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

#[repr(C)]
pub struct ExceptionRecord {
    pub code: u32,
    pub flags: u32,
    pub record: *mut ExceptionRecord,
    pub address: *mut std::ffi::c_void,
    pub number_parameters: u32,
    pub information: [usize; 15],
}

#[repr(C)]
pub struct ExceptionPointers {
    pub record: *mut ExceptionRecord,
    pub context: *mut std::ffi::c_void,
}

type VectoredHandler = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

extern "system" {
    fn AddVectoredExceptionHandler(first: u32, handler: Option<VectoredHandler>) -> *mut std::ffi::c_void;
    fn SetUnhandledExceptionFilter(filter: Option<VectoredHandler>) -> usize;
}

fn is_serious(code: u32) -> bool {
    // Debug prints (0x4001xxxx) and breakpoints are not faults.
    code & 0xC000_0000 == 0xC000_0000
}

thread_local! {
    static IN_HANDLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe extern "system" fn vectored_handler(info: *mut ExceptionPointers) -> i32 {
    if info.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let pointers = unsafe { &*info };
    if pointers.record.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let record = unsafe { &*pointers.record };
    if !is_serious(record.code) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // Logging raises OutputDebugString, which raises another exception. Without
    // this guard the handler reports its own report until the stack is gone.
    if IN_HANDLER.with(|flag| flag.replace(true)) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let accessed = if record.number_parameters > 1 {
        record.information[1]
    } else {
        0
    };
    record_crash(record.code, record.address as usize, accessed, &phase());
    if !pointers.context.is_null() {
        let ctx = pointers.context as *const u8;
        let rip = unsafe { *(ctx.add(0xf8) as *const usize) };
        let rsp = unsafe { *(ctx.add(0x98) as *const usize) };
        write(
            Level::Fatal,
            &format!(
                "CONTEXT rip=0x{rip:X} rsp=0x{rsp:X} caller={}",
                describe_address(rip)
            ),
        );
        if rsp >= 0x10000 {
            let mut entries = Vec::new();
            for i in 0..32usize {
                let value = unsafe { *((rsp + i * 8) as *const usize) };
                if value < 0x10000 {
                    continue;
                }
                let text = describe_address(value);
                if !text.starts_with("unknown") {
                    entries.push(format!("{i}:{text}"));
                }
            }
            if !entries.is_empty() {
                write(Level::Fatal, &format!("STACK {}", entries.join(" ")));
            }
        }
    }
    IN_HANDLER.with(|flag| flag.set(false));
    EXCEPTION_CONTINUE_SEARCH
}

unsafe extern "system" fn unhandled_filter(info: *mut ExceptionPointers) -> i32 {
    vectored_handler(info)
}

/// Installs both handlers. Called first, so any later fault is logged with the
/// active phase and a flushed line, even when the game has no console.
pub fn install_crash_handlers() {
    unsafe {
        AddVectoredExceptionHandler(1, Some(vectored_handler));
        SetUnhandledExceptionFilter(Some(unhandled_filter));
    }
    write(Level::Info, "crash handlers installed");
}

fn sink() -> &'static Mutex<Sink> {
    SINK.get_or_init(|| Mutex::new(Sink { file: None }))
}

pub fn log_path() -> PathBuf {
    let base = std::env::var("TEMP").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("calocity").join("calocity.log")
}

pub fn initialize() {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    let mut guard = sink().lock().unwrap_or_else(|e| e.into_inner());
    guard.file = file;
    drop(guard);
    write(Level::Info, "calocity: log started");
}

pub fn shutdown() {
    let mut guard = sink().lock().unwrap_or_else(|e| e.into_inner());
    guard.file = None;
}

pub fn set_module(base: usize, size: usize) {
    let _ = MODULE_RANGE.set((base, base + size));
}

pub fn is_module_address(address: usize) -> bool {
    match MODULE_RANGE.get() {
        Some((start, end)) => address >= *start && address < *end,
        None => false,
    }
}

pub fn write(level: Level, message: &str) {
    let line = format!("[{:>10}] {:<5} {}\r\n", tick_count(), level.name(), message);
    let mut guard = sink().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = guard.file.as_mut() {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
    drop(guard);
    // Debug output would raise 0x40010006 inside our own exception handler;
    // the file is the source of truth.
    let in_handler = IN_HANDLER.with(|flag| flag.get());
    if !in_handler {
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringA(
                line.as_ptr() as *const u8,
            )
        };
    }
}

fn tick_count() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn describe_address(address: usize) -> String {
    let mut path = [0u8; 260];
    let mut module_name = String::from("unknown");
    let mut module_base = 0usize;
    unsafe {
        use windows_sys::Win32::Foundation::HMODULE;
        use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameA, GetModuleHandleExA};
        let mut handle: HMODULE = std::ptr::null_mut();
        let flags = 0x0000_0004 | 0x0000_0002;
        if GetModuleHandleExA(flags, address as *const u8, &mut handle) != 0 && !handle.is_null() {
            module_base = handle as usize;
            let length = GetModuleFileNameA(handle, path.as_mut_ptr(), path.len() as u32) as usize;
            let end = length.min(path.len());
            let text = String::from_utf8_lossy(&path[..end]);
            module_name = text
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("unknown")
                .to_string();
        }
    }
    if module_base == 0 {
        format!("unknown+0x{address:X}")
    } else {
        format!("{module_name}+0x{:X}", address.wrapping_sub(module_base))
    }
}

pub fn record_crash(code: u32, address: usize, accessed: usize, phase: &str) {
    let mut path = [0u8; 260];
    let mut module_name = String::from("unknown");
    let mut module_base = 0usize;
    unsafe {
        use windows_sys::Win32::Foundation::HMODULE;
        use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameA, GetModuleHandleExA};
        let mut handle: HMODULE = std::ptr::null_mut();
        let flags = 0x0000_0004 | 0x0000_0002; // FROM_ADDRESS | UNCHANGED_REFCOUNT
        let found = GetModuleHandleExA(flags, address as *const u8, &mut handle);
        if found != 0 && !handle.is_null() {
            module_base = handle as usize;
            let length =
                GetModuleFileNameA(handle, path.as_mut_ptr(), path.len() as u32) as usize;
            let end = length.min(path.len());
            let text = String::from_utf8_lossy(&path[..end]);
            module_name = text
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("unknown")
                .to_string();
        }
    }
    let offset = if module_base != 0 {
        address.wrapping_sub(module_base)
    } else {
        0
    };
    write(
        Level::Fatal,
        &format!(
            "UNHANDLED EXCEPTION 0x{code:08X} at {module_name}+0x{offset:X} (0x{address:X}), accessed 0x{accessed:X} [{phase}]"
        ),
    );
}

#[macro_export]
macro_rules! log {
    ($level:expr, $($arg:tt)*) => {
        $crate::diag::write($level, &format!($($arg)*))
    };
}
