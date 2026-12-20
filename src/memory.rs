use std::ffi::c_void;
use std::mem::{size_of, MaybeUninit};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const PAGE_GUARD: u32 = 0x100;
const PAGE_NOACCESS: u32 = 0x01;
const READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;

/// Committed, readable sub-ranges of `[base, base + size)`. Scanning only
/// inside these keeps the pattern matcher from faulting on the gaps and guard
/// pages that every PE image has.
pub fn readable_ranges(base: usize, size: usize) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    if base == 0 || size == 0 {
        return ranges;
    }
    let end = base.saturating_add(size);
    let mut address = base;
    while address < end {
        let mut info = std::mem::MaybeUninit::<MEMORY_BASIC_INFORMATION>::zeroed();
        let written = unsafe {
            VirtualQuery(
                address as *const c_void,
                info.as_mut_ptr(),
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if written == 0 {
            break;
        }
        let info = unsafe { info.assume_init() };
        let region_base = info.BaseAddress as usize;
        let region_size = info.RegionSize;
        if region_size == 0 {
            break;
        }
        let readable = info.State == MEM_COMMIT
            && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0
            && info.Protect & READABLE != 0;
        let start = region_base.max(address);
        let stop = region_base.saturating_add(region_size).min(end);
        if readable && stop > start {
            ranges.push((start, stop));
        }
        address = region_base.saturating_add(region_size);
    }
    ranges
}

use crate::logging::console;
use crate::signatures::{Signature, ResolveOp};

pub const KNOWN_MODULES: &[&str] = &[
    "client.dll",
    "engine2.dll",
    "server.dll",
    "scenesystem.dll",
    "materialsystem2.dll",
    "rendersystemdx11.dll",
    "panorama.dll",
    "gameoverlayrenderer64.dll",
    "schemasystem.dll",
    "inputsystem.dll",
    "soundsystem.dll",
    "tier0.dll",
    "particles.dll",
    "resourcesystem.dll",
    "localize.dll",
    "meshsystem.dll",
    "filesystem_stdio.dll",
    "vphysics2.dll",
    "ntdll.dll",
    "steam_api64.dll",
];

fn c_string(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    out
}

pub fn get_module_base(module_name: &str) -> usize {
    let name = c_string(module_name);
    unsafe { GetModuleHandleA(name.as_ptr()) as usize }
}

pub fn get_module_export_with_base(module_base: usize, export_name: &str) -> usize {
    if module_base == 0 {
        return 0;
    }
    let name = c_string(export_name);
    unsafe { GetProcAddress(module_base as HMODULE, name.as_ptr()) }.map_or(0, |f| f as usize)
}

pub fn get_module_export(export_name: &str) -> usize {
    if let Some((module, symbol)) = export_name.split_once(':') {
        let module_base = get_module_base(module);
        if module_base == 0 {
            console::print(format_args!("[error] module not found | module: {module}"));
            return 0;
        }
        let result = get_module_export_with_base(module_base, symbol);
        if result == 0 {
            console::print(format_args!("[error] export not found | {module}:{symbol}"));
        }
        return result;
    }
    for module_name in KNOWN_MODULES {
        let module_base = get_module_base(module_name);
        if module_base == 0 {
            continue;
        }
        let export = get_module_export_with_base(module_base, export_name);
        if export != 0 {
            return export;
        }
    }
    console::print(format_args!("[error] export not found | {export_name}"));
    0
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InterfaceReg {
    create_fn: usize,
    name: *const u8,
    next: *const InterfaceReg,
}

unsafe fn interface_from_module(module_base: usize, lookup_name: &str) -> usize {
    let create_interface = get_module_export_with_base(module_base, "CreateInterface");
    if create_interface == 0 {
        return 0;
    }
    // `mov rax, [rip + rel32]` is 7 bytes with the displacement at +3. Anything
    // else means the export is a forwarder or thunk and the list address cannot
    // be derived this way.
    let Some(opcode) = safe_read::<[u8; 3]>(create_interface) else {
        return 0;
    };
    let Some(list_offset) = safe_read::<i32>(create_interface + 3) else {
        return 0;
    };
    let Some(head) = safe_read::<usize>(
        (create_interface + 7).wrapping_add(list_offset as isize as usize),
    ) else {
        console::print(format_args!(
            "[error] interface list unreadable | {lookup_name} | export {create_interface:X} bytes {opcode:02X?} offset {list_offset:X}"
        ));
        return 0;
    };
    let mut current = head as *const InterfaceReg;
    // The list is walked through guarded reads and a hard bound: a broken head
    // pointer must end the search, not the process.
    for _ in 0..4096 {
        if current.is_null() {
            return 0;
        }
        let Some(reg) = safe_read::<InterfaceReg>(current as usize) else {
            return 0;
        };
        if !reg.name.is_null() && reg.create_fn != 0 {
            if let Some(name) = try_read_string(reg.name as usize, 256) {
                if name == lookup_name {
                    let create: extern "C" fn() -> usize = unsafe { std::mem::transmute(reg.create_fn) };
                    return create();
                }
            }
        }
        current = reg.next;
    }
    0
}

pub fn get_module_interface(interface_name: &str) -> usize {
    crate::diag::set_phase(&format!("interface {interface_name}"));
    if let Some((module, symbol)) = interface_name.split_once(':') {
        let module_base = get_module_base(module);
        if module_base == 0 {
            console::print(format_args!("[error] module not found | module: {module}"));
            return 0;
        }
        let result = unsafe { interface_from_module(module_base, symbol) };
        if result == 0 {
            console::print(format_args!("[error] interface not found | {module}:{symbol}"));
        }
        return result;
    }
    for module_name in KNOWN_MODULES {
        let module_base = get_module_base(module_name);
        if module_base == 0 {
            continue;
        }
        let result = unsafe { interface_from_module(module_base, interface_name) };
        if result != 0 {
            return result;
        }
    }
    console::print(format_args!("[error] interface not found | {interface_name}"));
    0
}

pub fn get_module_size(module_base: usize) -> usize {
    if module_base == 0 {
        return 0;
    }
    unsafe {
        if *(module_base as *const u16) != 0x5A4D {
            return 0;
        }
        let nt = module_base + *(module_base.wrapping_add(0x3C) as *const i32) as usize;
        if *(nt as *const u32) != 0x0000_4550 {
            return 0;
        }
        *(nt.wrapping_add(0x50) as *const u32) as usize
    }
}

pub fn read<T: Copy>(address: usize) -> T {
    unsafe { *(address as *const T) }
}

/// Unguarded reads fault. `safe_read` asks the kernel instead, so an unreadable
/// pointer is an error value rather than an exception.
pub fn safe_read<T: Copy>(address: usize) -> Option<T> {
    if address == 0 {
        return None;
    }
    let mut out = MaybeUninit::<T>::uninit();
    let mut transferred = 0usize;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as *const c_void,
            out.as_mut_ptr() as *mut c_void,
            size_of::<T>(),
            &mut transferred,
        )
    };
    if ok == 0 || transferred != size_of::<T>() {
        return None;
    }
    Some(unsafe { out.assume_init() })
}

pub fn write<T: Copy>(address: usize, value: T) {
    unsafe { *(address as *mut T) = value };
}

pub fn safe_write<T: Copy>(address: usize, value: &T) -> bool {
    if address == 0 {
        return false;
    }
    let mut transferred = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            address as *mut c_void,
            value as *const T as *const c_void,
            size_of::<T>(),
            &mut transferred,
        )
    };
    ok != 0 && transferred == size_of::<T>()
}

pub fn get_vfunc(instance: usize, index: usize) -> usize {
    let Some(vtable) = safe_read::<usize>(instance) else {
        return 0;
    };
    if vtable == 0 {
        return 0;
    }
    safe_read::<usize>(vtable + index * size_of::<usize>()).unwrap_or(0)
}

pub fn try_read_string(address: usize, max_length: usize) -> Option<String> {
    if address == 0 || max_length > usize::MAX - address {
        return None;
    }
    const CHUNK: usize = 32;
    let mut out = Vec::with_capacity(max_length.min(256));
    let mut offset = 0usize;
    while offset < max_length {
        if max_length - offset >= CHUNK {
            if let Some(bytes) = safe_read::<[u8; CHUNK]>(address + offset) {
                if let Some(end) = bytes.iter().position(|byte| *byte == 0) {
                    out.extend_from_slice(&bytes[..end]);
                    break;
                }
                out.extend_from_slice(&bytes);
                offset += CHUNK;
                continue;
            }
        }
        let byte = safe_read::<u8>(address + offset)?;
        if byte == 0 {
            break;
        }
        out.push(byte);
        offset += 1;
    }
    // Game strings are not guaranteed UTF-8; unchecked conversion is UB.
    Some(String::from_utf8_lossy(&out).into_owned())
}

pub fn read_string(address: usize, max_length: usize) -> String {
    try_read_string(address, max_length).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Default)]
struct PatternByte {
    byte: u8,
    wildcard: bool,
}

const MAX_PATTERN_BYTES: usize = 128;

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

struct ParsedPattern {
    bytes: Vec<PatternByte>,
}

fn parse_pattern(pattern: &str) -> ParsedPattern {
    let bytes = pattern.as_bytes();
    let mut out = Vec::with_capacity(MAX_PATTERN_BYTES);
    let mut index = 0usize;
    while index < bytes.len() && out.len() < MAX_PATTERN_BYTES {
        let c = bytes[index];
        if c == b' ' || c == b'\t' {
            index += 1;
            continue;
        }
        if c == b'>' || c == b'*' || c == b'^' || c == b'~' {
            index += 1;
            continue;
        }
        if c == b'+' || c == b'-' {
            index += 1;
            while index < bytes.len() && hex_value(bytes[index]).is_some() {
                index += 1;
            }
            continue;
        }
        if c == b'?' {
            out.push(PatternByte {
                byte: 0,
                wildcard: true,
            });
            index += 1;
            if index < bytes.len() && bytes[index] == b'?' {
                index += 1;
            }
            continue;
        }
        let Some(high) = hex_value(c) else {
            index += 1;
            continue;
        };
        index += 1;
        if index < bytes.len() {
            if let Some(low) = hex_value(bytes[index]) {
                out.push(PatternByte {
                    byte: (high << 4) | low,
                    wildcard: false,
                });
                index += 1;
                continue;
            }
        }
        out.push(PatternByte {
            byte: high,
            wildcard: false,
        });
    }
    ParsedPattern { bytes: out }
}

pub fn resolve_signature(signature: &Signature) -> usize {
    crate::diag::set_phase(&format!("signature {} in {}", signature.pattern, signature.module));
    console::print(format_args!(
        "[resolve] {} | {}",
        signature.pattern, signature.module
    ));
    let module_base = get_module_base(signature.module);
    if module_base == 0 {
        console::print(format_args!(
            "[error] module not found | module: {}",
            signature.module
        ));
        return 0;
    }
    let module_size = get_module_size(module_base);
    if module_size == 0 {
        console::print(format_args!(
            "[error] invalid module size | pattern: {}",
            signature.pattern
        ));
        return 0;
    }
    let parsed = parse_pattern(signature.pattern);
    let pattern_length = parsed.bytes.len();
    if pattern_length == 0 {
        console::print(format_args!(
            "[error] failed to parse pattern | pattern: {}",
            signature.pattern
        ));
        return 0;
    }
    if pattern_length > module_size {
        console::print(format_args!(
            "[error] pattern exceeds module size | module: {} | pattern: {}",
            signature.module, signature.pattern
        ));
        return 0;
    }
    let mut anchor = pattern_length;
    for i in (0..pattern_length).rev() {
        if !parsed.bytes[i].wildcard {
            anchor = i;
            break;
        }
    }
    if anchor == pattern_length {
        console::print(format_args!(
            "[error] no first byte | pattern: {}",
            signature.pattern
        ));
        return 0;
    }
    let mut shifts = [anchor + 1; 256];
    for (i, entry) in parsed.bytes.iter().enumerate().take(anchor) {
        let distance = anchor - i;
        if entry.wildcard {
            for shift in shifts.iter_mut() {
                *shift = (*shift).min(distance);
            }
        } else {
            shifts[entry.byte as usize] = shifts[entry.byte as usize].min(distance);
        }
    }
    let mut found = 0usize;
    'ranges: for (range_start, range_end) in readable_ranges(module_base, module_size) {
        if range_end < range_start + pattern_length {
            continue;
        }
        let mut candidate = range_start;
        while candidate <= range_end - pattern_length {
            let mut i = pattern_length;
            while i > 0 {
                i -= 1;
                if !parsed.bytes[i].wildcard
                    && unsafe { *(candidate.wrapping_add(i) as *const u8) } != parsed.bytes[i].byte
                {
                    break;
                }
            }
            let first_ok = parsed.bytes[0].wildcard
                || unsafe { *(candidate as *const u8) } == parsed.bytes[0].byte;
            if i == 0 && first_ok {
                found = candidate;
                break 'ranges;
            }
            let tail = unsafe { *(candidate.wrapping_add(anchor) as *const u8) } as usize;
            candidate += if shifts[tail] != 0 { shifts[tail] } else { 1 };
        }
    }
    if found == 0 {
        console::print(format_args!(
            "[error] pattern not found | {}",
            signature.pattern
        ));
        return 0;
    }
    let mut result = found;
    match signature.op {
        ResolveOp::Direct => {}
        ResolveOp::RelCall => {
            let operand = found + signature.op_byte_offset + 1;
            let Some(rel) = safe_read::<i32>(operand) else {
                return 0;
            };
            result = (operand + 4).wrapping_add(rel as isize as usize);
        }
        ResolveOp::RipRelative => {
            let operand = found + signature.op_byte_offset;
            let Some(rel) = safe_read::<i32>(operand) else {
                return 0;
            };
            result = (operand + 4).wrapping_add(rel as isize as usize);
        }
        ResolveOp::AbsolutePtr => {
            let slot = found + signature.op_byte_offset;
            let Some(value) = safe_read::<usize>(slot) else {
                return 0;
            };
            result = value;
        }
    }
    result = result.wrapping_add(signature.post_offset as isize as usize);
    if signature.deref_final {
        match safe_read::<usize>(result) {
            Some(value) if value != 0 => result = value,
            _ => return 0,
        }
    }
    result
}

fn sections(module_base: usize) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    unsafe {
        let nt = module_base + *(module_base.wrapping_add(0x3C) as *const i32) as usize;
        let count = *(nt.wrapping_add(6) as *const u16) as usize;
        let optional_size = *(nt.wrapping_add(0x14) as *const u16) as usize;
        let first = nt + 0x18 + optional_size;
        for i in 0..count {
            let header = first + i * 0x28;
            let raw_name = std::slice::from_raw_parts(header as *const u8, 8);
            let name = raw_name
                .iter()
                .take_while(|b| **b != 0)
                .map(|b| *b as char)
                .collect::<String>();
            let virtual_size = *(header.wrapping_add(8) as *const u32) as usize;
            let virtual_address = *(header.wrapping_add(12) as *const u32) as usize;
            let start = module_base + virtual_address;
            // Section sizes include uncommitted tail pages; clamp each section
            // to what is actually readable before anyone scans it.
            for (range_start, range_end) in readable_ranges(start, virtual_size) {
                out.push((name.clone(), range_start, range_end - range_start));
            }
        }
    }
    out
}

pub fn find_vtable_by_rtti(module_base: usize, class_name: &str) -> usize {
    if module_base == 0 {
        return 0;
    }
    let descriptor = format!(".?AV{class_name}@@");
    let mut descriptor_addr = 0usize;
    for (name, start, size) in sections(module_base) {
        if !name.starts_with(".rdata") && !name.starts_with(".data") {
            continue;
        }
        if size <= descriptor.len() {
            continue;
        }
        let end = start + size - descriptor.len();
        let mut current = start;
        while current < end {
            let bytes = unsafe {
                std::slice::from_raw_parts(current as *const u8, descriptor.len() + 1)
            };
            if bytes[..descriptor.len()] == *descriptor.as_bytes() && bytes[descriptor.len()] == 0 {
                descriptor_addr = current;
                break;
            }
            current += 1;
        }
        if descriptor_addr != 0 {
            break;
        }
    }
    if descriptor_addr == 0 {
        return 0;
    }
    let descriptor_addr = descriptor_addr - 0x10;
    let descriptor_rva = (descriptor_addr - module_base) as u32;
    for (name, start, size) in sections(module_base) {
        if !name.starts_with(".rdata") || size <= 0x30 {
            continue;
        }
        let end = start + size - 0x30;
        let mut current = start;
        while current < end {
            let column_rva = unsafe { *(current.wrapping_add(12) as *const u32) };
            if column_rva == descriptor_rva {
                let mut scan = start;
                while scan < end {
                    if unsafe { *(scan as *const usize) } == current {
                        return scan + 8;
                    }
                    scan += 8;
                }
            }
            current += 8;
        }
    }
    0
}

pub fn find_global_instance_by_vtable(module_base: usize, vtable_address: usize) -> usize {
    if module_base == 0 || vtable_address == 0 {
        return 0;
    }
    for (name, start, size) in sections(module_base) {
        if !name.starts_with(".data") && !name.starts_with(".bss") {
            continue;
        }
        if size <= 8 {
            continue;
        }
        let end = start + size - 8;
        let mut current = start;
        while current < end {
            if unsafe { *(current as *const usize) } == vtable_address {
                return current;
            }
            current += 8;
        }
    }
    0
}

pub fn find_instance_by_rtti(module_base: usize, class_name: &str) -> usize {
    let vtable = find_vtable_by_rtti(module_base, class_name);
    if vtable == 0 {
        return 0;
    }
    find_global_instance_by_vtable(module_base, vtable)
}

/// Reinterprets a raw game address as a function pointer. The caller states the
/// signature; on x64 the `system` ABI is the game's calling convention.
pub unsafe fn as_fn<F: Copy>(address: usize) -> F {
    unsafe { std::mem::transmute_copy(&address) }
}

/// Reads a virtual function slot and returns it as a callable pointer.
pub unsafe fn vfunc<F: Copy>(instance: usize, index: usize) -> Option<F> {
    let slot = get_vfunc(instance, index);
    if slot == 0 {
        return None;
    }
    Some(unsafe { as_fn::<F>(slot) })
}
