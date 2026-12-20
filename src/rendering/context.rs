//! Owns the D3D11 device/context, the back-buffer render target and the
//! per-frame feature draw sequence.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::Interface;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::diag::{self, Level};
use super::xdraw;

struct Context {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    rtv: Option<ID3D11RenderTargetView>,
    width: u32,
    height: u32,
    initialized: bool,
}

unsafe impl Send for Context {}

static CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn window() -> isize {
    WINDOW.load(Ordering::Acquire)
}

/// Cursor position in back-buffer coordinates.
pub fn cursor_client() -> Option<(f32, f32)> {
    let hwnd = window();
    let hwnd = if hwnd == 0 {
        return None;
    } else {
        HWND(hwnd as *mut c_void)
    };
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    let mut origin = POINT { x: 0, y: 0 };
    let _ = unsafe { ClientToScreen(hwnd, &mut origin) };
    Some((
        pt.x as f32 - origin.x as f32,
        pt.y as f32 - origin.y as f32,
    ))
}

fn slot() -> &'static Mutex<Option<Context>> {
    CONTEXT.get_or_init(|| Mutex::new(None))
}

fn ensure_rtv(ctx: &mut Context, swap_chain: *mut c_void) -> bool {
    let swap = unsafe { IDXGISwapChain::from_raw(swap_chain) };
    let result = (|| -> bool {
        let Ok(back_buffer) = (unsafe { swap.GetBuffer::<ID3D11Texture2D>(0) }) else {
            return false;
        };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { back_buffer.GetDesc(&mut desc) };
        if ctx.rtv.is_none() || desc.Width != ctx.width || desc.Height != ctx.height {
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            if unsafe { ctx.device.CreateRenderTargetView(&back_buffer, None, Some(&mut rtv)) }.is_err() {
                return false;
            }
            ctx.rtv = rtv;
            ctx.width = desc.Width;
            ctx.height = desc.Height;
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: desc.Width as f32,
                Height: desc.Height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            unsafe { ctx.context.RSSetViewports(Some(&[vp])) };
            crate::viewport::set(desc.Width, desc.Height);
        }
        true
    })();
    std::mem::forget(swap);
    result
}

fn initialize(swap_chain: *mut c_void) -> bool {
    let swap = unsafe { IDXGISwapChain::from_raw(swap_chain) };
    let initialized = (|| -> bool {
        let Ok(device) = (unsafe { swap.GetDevice::<ID3D11Device>() }) else {
            return false;
        };
        let Ok(context) = (unsafe { device.GetImmediateContext() }) else {
            return false;
        };
        if let Ok(desc) = unsafe { swap.GetDesc() } {
            WINDOW.store(desc.OutputWindow.0 as isize, Ordering::Release);
        }
        if !xdraw::initialize(device.clone(), context.clone()) {
            diag::write(Level::Error, "rendering: xdraw initialization failed");
            return false;
        }
        let mut ctx = Context {
            device,
            context,
            rtv: None,
            width: 0,
            height: 0,
            initialized: true,
        };
        if !ensure_rtv(&mut ctx, swap_chain) {
            diag::write(Level::Error, "rendering: failed to create back-buffer RTV");
            return false;
        }
        if !super::fonts::initialize() {
            diag::write(Level::Error, "rendering: font initialization failed");
            return false;
        }
        *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(ctx);
        diag::write(Level::Info, "rendering: context initialized");
        true
    })();
    std::mem::forget(swap);
    initialized
}

/// Called from the Present detour before the original Present runs.
pub fn on_present(swap_chain: *mut c_void) {
    if swap_chain.is_null() {
        return;
    }
    {
        let guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        let needs_init = guard.as_ref().map(|c| !c.initialized).unwrap_or(true);
        drop(guard);
        if needs_init && !initialize(swap_chain) {
            return;
        }
    }
    let (rtv, device_ctx, width, height, device_raw) = {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        let Some(ctx) = guard.as_mut() else {
            return;
        };
        if !ensure_rtv(ctx, swap_chain) {
            return;
        }
        (
            ctx.rtv.clone(),
            ctx.context.clone(),
            ctx.width,
            ctx.height,
            ctx.device.as_raw() as *mut c_void,
        )
    };
    if !super::imgui_menu::available() {
        super::imgui_menu::initialize(device_raw);
    }
    let Some(rtv) = rtv else {
        return;
    };
    unsafe { device_ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None) };
    drop(rtv);

    if crate::hooks::is_ready() {
        crate::features::on_present();
        xdraw::end_frame();
        super::imgui_menu::render(width, height);
    }
}

pub fn shutdown() {
    if let Some(mut guard) = slot().lock().ok().and_then(|mut g| g.take()) {
        guard.rtv = None;
        guard.initialized = false;
    }
}
