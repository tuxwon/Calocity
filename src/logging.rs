use std::cell::Cell;

use crate::diag::{self, Level};

thread_local! {
    static EMITTING: Cell<bool> = const { Cell::new(false) };
}

pub mod console {
    use super::*;

    pub fn initialize() -> bool {
        true
    }

    pub fn print_raw(text: &str) {
        let already = EMITTING.with(|flag| {
            let previous = flag.get();
            flag.set(true);
            previous
        });
        diag::write(Level::Info, text);
        EMITTING.with(|flag| flag.set(already));
    }

    pub fn print(args: std::fmt::Arguments<'_>) {
        print_raw(&args.to_string());
    }
}

pub mod popup {
    pub fn initialize() -> bool {
        true
    }

    pub fn show(title: &str, message: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxA, MB_ICONERROR};
        let title = format!("{title}\0");
        let message = format!("{message}\0");
        unsafe {
            MessageBoxA(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            )
        };
    }
}
