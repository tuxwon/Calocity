//! Immediate-mode D3D11 draw lists, glyph atlas and SVG textures.
//!
//! The renderer exposes `get(layer) -> &mut DrawList` on the present thread;
//! every feature draws into one of three layers which `end_frame` submits in
//! order. Coordinates are in back-buffer pixels.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::Instant;

use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R8G8B8A8_UNORM,
};

use super::shaders;
use ab_glyph::Font as _;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn from_u32(value: u32) -> Self {
        Self {
            r: value as u8,
            g: (value >> 8) as u8,
            b: (value >> 16) as u8,
            a: (value >> 24) as u8,
        }
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
    pub fn to_float(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
    pub const fn packed(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16) | ((self.a as u32) << 24)
    }
    pub const TRANSPARENT: Color = Color::new(0, 0, 0, 0);
    pub const WHITE: Color = Color::new(255, 255, 255, 255);
    pub const BLACK: Color = Color::new(0, 0, 0, 255);
}

#[derive(Clone, Copy, Default)]
pub struct CornerRadius {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl CornerRadius {
    pub const fn all(r: f32) -> Self {
        Self { tl: r, tr: r, br: r, bl: r }
    }
    pub const fn new(tl: f32, tr: f32, br: f32, bl: f32) -> Self {
        Self { tl, tr, br, bl }
    }
    pub const fn top(r: f32) -> Self {
        Self { tl: r, tr: r, br: 0.0, bl: 0.0 }
    }
    pub const fn bottom(r: f32) -> Self {
        Self { tl: 0.0, tr: 0.0, br: r, bl: r }
    }
    pub const fn left(r: f32) -> Self {
        Self { tl: r, tr: 0.0, br: 0.0, bl: r }
    }
    pub const fn right(r: f32) -> Self {
        Self { tl: 0.0, tr: r, br: r, bl: 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Normal,
    Outlined,
    Shadowed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Bottom = 0,
    Middle = 1,
    Top = 2,
}

#[allow(non_upper_case_globals)]
impl Layer {
    pub const BOTTOM: Layer = Layer::Bottom;
    pub const MIDDLE: Layer = Layer::Middle;
    pub const TOP: Layer = Layer::Top;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    col: Color,
}

struct DrawCmd {
    idx_offset: u32,
    idx_count: u32,
    texture: Option<ID3D11ShaderResourceView>,
    scissor: RECT,
    has_scissor: bool,
}

#[derive(Clone, Copy)]
struct Glyph {
    advance: f32,
    bearing_x: f32,
    bearing_y: f32,
    width: f32,
    height: f32,
    atlas_x: f32,
    atlas_y: f32,
}

impl Default for Glyph {
    fn default() -> Self {
        Self {
            advance: 0.0,
            bearing_x: 0.0,
            bearing_y: 0.0,
            width: 0.0,
            height: 0.0,
            atlas_x: 0.0,
            atlas_y: 0.0,
        }
    }
}

pub struct Font {
    // Fonts live for the lifetime of the renderer and are only touched on the
    // present thread; they are shared through immutable settings-style state.
    font: ab_glyph::FontVec,
    scale: f32,
    atlas_tex: ID3D11Texture2D,
    atlas_srv: ID3D11ShaderResourceView,
    atlas_w: i32,
    atlas_h: i32,
    #[allow(dead_code)]
    size: f32,
    ascent: f32,
    #[allow(dead_code)]
    descent: f32,
    line_height: f32,
    glyphs: HashMap<u32, Glyph>,
    missing: Glyph,
    pen_x: i32,
    pen_y: i32,
    row_h: i32,
    atlas_bitmap: Vec<u8>,
    atlas_dirty: bool,
}

unsafe impl Send for Font {}
unsafe impl Sync for Font {}

impl Font {
    fn has_glyph(&self, cp: u32) -> bool {
        if let Some(ch) = char::from_u32(cp) {
            self.font.glyph_id(ch).0 != 0 || cp == 32
        } else {
            false
        }
    }

    fn rasterize(&mut self, cp: u32) -> bool {
        let Some(ch) = char::from_u32(cp) else {
            return false;
        };
        let glyph_id = self.font.glyph_id(ch);
        let advance = self.font.h_advance_unscaled(glyph_id) * self.scale;
        let outlined = {
            let glyph = glyph_id.with_scale(ab_glyph::PxScale::from(self.scale));
            self.font.outline_glyph(glyph)
        };
        let (gw, gh, bitmap, bearing_x, top) = if let Some(outlined) = outlined {
            let bounds = outlined.px_bounds();
            let w = bounds.width().max(0.0) as i32;
            let h = bounds.height().max(0.0) as i32;
            let mut bmp = vec![0u8; (w.max(0) * h.max(0)) as usize];
            if w > 0 && h > 0 {
                outlined.draw(|x, y, c| {
                    let idx = y as usize * w as usize + x as usize;
                    if idx < bmp.len() {
                        bmp[idx] = (c * 255.0).clamp(0.0, 255.0) as u8;
                    }
                });
            }
            (w, h, bmp, bounds.min.x, bounds.min.y)
        } else {
            (0, 0, Vec::new(), 0.0, 0.0)
        };
        let gw_usize = gw.max(0) as usize;
        let gh_usize = gh.max(0) as usize;
        if self.pen_x + gw + 1 > self.atlas_w {
            self.pen_x = 1;
            self.pen_y += self.row_h + 1;
            self.row_h = 0;
        }
        if self.pen_y + gh + 1 > self.atlas_h {
            self.glyphs.insert(
                cp,
                Glyph {
                    advance,
                    ..Glyph::default()
                },
            );
            return true;
        }
        if gw_usize > 0 && gh_usize > 0 {
            for y in 0..gh_usize {
                for x in 0..gw_usize {
                    let dst = ((self.pen_y as usize + y) * self.atlas_w as usize
                        + (self.pen_x as usize + x))
                        * 4;
                    self.atlas_bitmap[dst] = 255;
                    self.atlas_bitmap[dst + 1] = 255;
                    self.atlas_bitmap[dst + 2] = 255;
                    self.atlas_bitmap[dst + 3] = bitmap[y * gw_usize + x];
                }
            }
        }
        let glyph = Glyph {
            advance,
            bearing_x,
            // ab_glyph reports the bitmap top as a (possibly negative) offset
            // from the baseline; the atlas draw subtracts bearing_y.
            bearing_y: -top,
            width: gw as f32,
            height: gh as f32,
            atlas_x: self.pen_x as f32,
            atlas_y: self.pen_y as f32,
        };
        self.glyphs.insert(cp, glyph);
        if gw > 0 || gh > 0 {
            self.pen_x += gw + 1;
            self.row_h = self.row_h.max(gh);
            self.atlas_dirty = true;
        }
        let _ = (gw_usize, gh_usize);
        true
    }

    fn flush_atlas(&mut self, context: &ID3D11DeviceContext) {
        if !self.atlas_dirty {
            return;
        }
        let rect = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: self.atlas_w as u32,
            bottom: self.atlas_h as u32,
            back: 1,
        };
        unsafe {
            context.UpdateSubresource(
                &self.atlas_tex,
                0,
                Some(&rect),
                self.atlas_bitmap.as_ptr() as *const c_void,
                (self.atlas_w * 4) as u32,
                0,
            );
        }
        self.atlas_dirty = false;
    }
}

#[derive(Default)]
pub struct DrawList {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    commands: Vec<DrawCmd>,
    clip_stack: Vec<RECT>,
    alpha_stack: Vec<f32>,
}

struct Global<T>(UnsafeCell<T>);
unsafe impl<T> Sync for Global<T> {}

struct Lists {
    lists: [DrawList; 3],
}

impl Lists {
    fn new() -> Self {
        Self {
            lists: [
                DrawList::default(),
                DrawList::default(),
                DrawList::default(),
            ],
        }
    }
}

static LISTS: OnceLock<Global<Lists>> = OnceLock::new();
static STATE: OnceLock<Global<State>> = OnceLock::new();

fn lists() -> &'static mut Lists {
    let g = LISTS.get_or_init(|| Global(UnsafeCell::new(Lists::new())));
    unsafe { &mut *g.0.get() }
}

fn state_opt() -> Option<&'static mut State> {
    STATE.get().map(|g| unsafe { &mut *g.0.get() })
}

fn state() -> &'static mut State {
    state_opt().expect("xdraw not initialized")
}

struct BlurLevel {
    rtv: Option<ID3D11RenderTargetView>,
    srv: Option<ID3D11ShaderResourceView>,
    w: i32,
    h: i32,
}

const K_BLUR_ITERATIONS: usize = 4;
const K_INITIAL_VB_SIZE: u32 = 64 * 1024 * 20;
const K_INITIAL_IB_SIZE: u32 = 128 * 1024 * 4;

struct State {
    device: Option<ID3D11Device>,
    context: Option<ID3D11DeviceContext>,
    vb: Option<ID3D11Buffer>,
    ib: Option<ID3D11Buffer>,
    cb: Option<ID3D11Buffer>,
    vb_capacity: u32,
    ib_capacity: u32,
    vs: Option<ID3D11VertexShader>,
    ps: Option<ID3D11PixelShader>,
    layout: Option<ID3D11InputLayout>,
    rasterizer: Option<ID3D11RasterizerState>,
    blend: Option<ID3D11BlendState>,
    depth: Option<ID3D11DepthStencilState>,
    sampler: Option<ID3D11SamplerState>,
    white_tex: Option<ID3D11Texture2D>,
    white_srv: Option<ID3D11ShaderResourceView>,
    fonts: Vec<Box<Font>>,
    font_stack: Vec<*mut Font>,
    primary_font: *mut Font,
    last_time: Option<Instant>,
    dt: f32,
    fps: f32,
    blur_chain: Vec<BlurLevel>,
    blur_scene_tex: Option<ID3D11Texture2D>,
    blur_scene_srv: Option<ID3D11ShaderResourceView>,
    blur_vs: Option<ID3D11VertexShader>,
    blur_downsample_ps: Option<ID3D11PixelShader>,
    blur_upsample_ps: Option<ID3D11PixelShader>,
    blur_cb: Option<ID3D11Buffer>,
    blur_blend: Option<ID3D11BlendState>,
    blur_rasterizer: Option<ID3D11RasterizerState>,
    blur_cached_w: i32,
    blur_cached_h: i32,
}

unsafe impl Send for State {}

impl State {
    fn new() -> Self {
        Self {
            device: None,
            context: None,
            vb: None,
            ib: None,
            cb: None,
            vb_capacity: 0,
            ib_capacity: 0,
            vs: None,
            ps: None,
            layout: None,
            rasterizer: None,
            blend: None,
            depth: None,
            sampler: None,
            white_tex: None,
            white_srv: None,
            fonts: Vec::new(),
            font_stack: Vec::new(),
            primary_font: std::ptr::null_mut(),
            last_time: None,
            dt: 0.0,
            fps: 0.0,
            blur_chain: Vec::new(),
            blur_scene_tex: None,
            blur_scene_srv: None,
            blur_vs: None,
            blur_downsample_ps: None,
            blur_upsample_ps: None,
            blur_cb: None,
            blur_blend: None,
            blur_rasterizer: None,
            blur_cached_w: 0,
            blur_cached_h: 0,
        }
    }
}

fn create_buffer(
    device: &ID3D11Device,
    size: u32,
    bind: D3D11_BIND_FLAG,
) -> Option<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buffer)) }.ok()?;
    buffer
}

fn grow_buffer(
    buffer: &mut Option<ID3D11Buffer>,
    capacity: &mut u32,
    required: u32,
    bind: D3D11_BIND_FLAG,
    device: &ID3D11Device,
) -> bool {
    if required <= *capacity && buffer.is_some() {
        return true;
    }
    let wanted = (*capacity * 2).max(required);
    *buffer = None;
    let created = create_buffer(device, wanted, bind);
    let ok = created.is_some();
    *buffer = created;
    // Capacity only grows after the allocation succeeded, so a failed
    // allocation cannot make the next call skip the retry.
    if ok {
        *capacity = wanted;
    }
    ok
}

fn create_blur_textures(device: &ID3D11Device, w: i32, h: i32) {
    let st = state();
    st.blur_scene_tex = None;
    st.blur_scene_srv = None;
    let td = D3D11_TEXTURE2D_DESC {
        Width: w as u32,
        Height: h as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut scene_tex = None;
    if unsafe { device.CreateTexture2D(&td, None, Some(&mut scene_tex)) }.is_ok() {
        let mut srv = None;
        if let Some(tex) = &scene_tex {
            if unsafe { device.CreateShaderResourceView(tex, None, Some(&mut srv)) }.is_ok() {
                st.blur_scene_srv = srv;
            }
        }
        st.blur_scene_tex = scene_tex;
    }
    let mut mw = w;
    let mut mh = h;
    st.blur_chain.clear();
    for _ in 0..K_BLUR_ITERATIONS {
        mw = (mw / 2).max(1);
        mh = (mh / 2).max(1);
        let ltd = D3D11_TEXTURE2D_DESC {
            Width: mw as u32,
            Height: mh as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        let mut rtv = None;
        let mut srv = None;
        if unsafe { device.CreateTexture2D(&ltd, None, Some(&mut tex)) }.is_ok() {
            if let Some(tex) = &tex {
                let _ = unsafe { device.CreateRenderTargetView(tex, None, Some(&mut rtv)) };
                let _ = unsafe { device.CreateShaderResourceView(tex, None, Some(&mut srv)) };
            }
        }
        st.blur_chain.push(BlurLevel {
            rtv,
            srv,
            w: mw,
            h: mh,
        });
    }
    st.blur_cached_w = w;
    st.blur_cached_h = h;
}

fn update_blur_cb(context: &ID3D11DeviceContext, blur_cb: &ID3D11Buffer, tex_w: f32, tex_h: f32) {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    if unsafe {
        context.Map(
            blur_cb,
            0,
            D3D11_MAP_WRITE_DISCARD,
            0,
            Some(&mut mapped),
        )
    }
    .is_ok()
    {
        unsafe {
            let data = mapped.pData as *mut f32;
            *data.add(0) = 1.0 / tex_w;
            *data.add(1) = 1.0 / tex_h;
            *data.add(2) = 0.0;
            *data.add(3) = 0.0;
            context.Unmap(blur_cb, 0);
        }
    }
}

fn run_blur_pass() {
    let st = state();
    let Some(context) = st.context.clone() else { return };
    let Some(blur_scene_tex) = st.blur_scene_tex.clone() else { return };
    let mut orig_rtv: Option<ID3D11RenderTargetView> = None;
    let mut orig_dsv: Option<ID3D11DepthStencilView> = None;
    unsafe {
        context.OMGetRenderTargets(
            Some(std::slice::from_mut(&mut orig_rtv)),
            Some(&mut orig_dsv),
        );
    }
    let mut orig_vp = D3D11_VIEWPORT::default();
    let mut count = 1u32;
    unsafe { context.RSGetViewports(&mut count, Some(&mut orig_vp)) };
    if st.blur_chain.len() < K_BLUR_ITERATIONS {
        return;
    }
    let Some(rtv) = orig_rtv.clone() else { return };
    let resource = match unsafe { rtv.GetResource() } {
        Ok(resource) => resource,
        Err(_) => return,
    };
    unsafe {
        context.CopyResource(&blur_scene_tex, &resource);
        context.IASetInputLayout(None);
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        if let Some(vs) = &st.blur_vs {
            context.VSSetShader(vs, None);
        }
        if let Some(sampler) = &st.sampler {
            context.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
        }
        let bf = [0.0f32; 4];
        if let Some(blend) = &st.blur_blend {
            context.OMSetBlendState(blend, Some(&bf), 0xFFFF_FFFF);
        }
        if let Some(rast) = &st.blur_rasterizer {
            context.RSSetState(rast);
        }
        let null_srv: Option<ID3D11ShaderResourceView> = None;
        let mut vp = D3D11_VIEWPORT {
            MaxDepth: 1.0,
            ..Default::default()
        };
        if let Some(ps) = &st.blur_downsample_ps {
            context.PSSetShader(ps, None);
        }
        for i in 0..K_BLUR_ITERATIONS {
            let dst = &st.blur_chain[i];
            let (src_srv, src_w, src_h) = if i == 0 {
                match st.blur_scene_srv.clone() {
                    Some(srv) => (srv, st.blur_cached_w as f32, st.blur_cached_h as f32),
                    None => break,
                }
            } else {
                let prev = &st.blur_chain[i - 1];
                match prev.srv.clone() {
                    Some(srv) => (srv, prev.w as f32, prev.h as f32),
                    None => break,
                }
            };
            context.PSSetShaderResources(0, Some(&[None]));
            if let Some(dst_rtv) = &dst.rtv {
                context.OMSetRenderTargets(Some(std::slice::from_ref(&Some(dst_rtv.clone()))), None);
            } else {
                break;
            }
            vp.Width = dst.w as f32;
            vp.Height = dst.h as f32;
            context.RSSetViewports(Some(&[vp]));
            if let Some(cb) = &st.blur_cb {
                update_blur_cb(&context, cb, src_w, src_h);
                context.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            }
            context.PSSetShaderResources(0, Some(&[Some(src_srv)]));
            context.Draw(3, 0);
            let _ = null_srv;
        }
        if let Some(ps) = &st.blur_upsample_ps {
            context.PSSetShader(ps, None);
        }
        for i in (1..K_BLUR_ITERATIONS).rev() {
            let src = &st.blur_chain[i];
            let dst = &st.blur_chain[i - 1];
            context.PSSetShaderResources(0, Some(&[None]));
            if let Some(dst_rtv) = &dst.rtv {
                context.OMSetRenderTargets(Some(std::slice::from_ref(&Some(dst_rtv.clone()))), None);
            } else {
                break;
            }
            vp.Width = dst.w as f32;
            vp.Height = dst.h as f32;
            context.RSSetViewports(Some(&[vp]));
            if let Some(cb) = &st.blur_cb {
                update_blur_cb(&context, cb, src.w as f32, src.h as f32);
                context.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            }
            if let Some(src_srv) = &src.srv {
                context.PSSetShaderResources(0, Some(&[Some(src_srv.clone())]));
            }
            context.Draw(3, 0);
        }
        context.PSSetShaderResources(0, Some(&[None]));
        context.OMSetRenderTargets(Some(&[orig_rtv]), orig_dsv.as_ref());
        context.RSSetViewports(Some(&[orig_vp]));
    }
}

pub fn initialize(device: ID3D11Device, context: ID3D11DeviceContext) -> bool {
    if STATE.get().is_some() {
        return true;
    }
    let mut st = State::new();
    st.device = Some(device.clone());
    st.context = Some(context.clone());
    unsafe {
        let mut vs = None;
        if device
            .CreateVertexShader(shaders::VS_BYTECODE, None::<&ID3D11ClassLinkage>, Some(&mut vs))
            .is_err()
        {
            return false;
        }
        st.vs = vs;
        let mut ps = None;
        if device
            .CreatePixelShader(shaders::PS_BYTECODE, None::<&ID3D11ClassLinkage>, Some(&mut ps))
            .is_err()
        {
            return false;
        }
        st.ps = ps;
        let input_desc = [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: windows::core::PCSTR(b"POSITION\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: windows::core::PCSTR(b"TEXCOORD\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 8,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: windows::core::PCSTR(b"COLOR\0".as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                InputSlot: 0,
                AlignedByteOffset: 16,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ];
        let mut layout = None;
        if device
            .CreateInputLayout(&input_desc, shaders::VS_BYTECODE, Some(&mut layout))
            .is_err()
        {
            return false;
        }
        st.layout = layout;

        let rd = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            FrontCounterClockwise: false.into(),
            DepthBias: 0,
            DepthBiasClamp: 0.0,
            SlopeScaledDepthBias: 0.0,
            DepthClipEnable: true.into(),
            ScissorEnable: true.into(),
            MultisampleEnable: false.into(),
            AntialiasedLineEnable: false.into(),
        };
        let mut rasterizer = None;
        if device
            .CreateRasterizerState(&rd, Some(&mut rasterizer))
            .is_err()
        {
            return false;
        }
        st.rasterizer = rasterizer;

        let mut bd = D3D11_BLEND_DESC::default();
        bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blend = None;
        if device.CreateBlendState(&bd, Some(&mut blend)).is_err() {
            return false;
        }
        st.blend = blend;

        let dd = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: false.into(),
            ..Default::default()
        };
        let mut depth = None;
        if device
            .CreateDepthStencilState(&dd, Some(&mut depth))
            .is_err()
        {
            return false;
        }
        st.depth = depth;

        let sd = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 0,
            ComparisonFunc: D3D11_COMPARISON_ALWAYS,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler = None;
        if device
            .CreateSamplerState(&sd, Some(&mut sampler))
            .is_err()
        {
            return false;
        }
        st.sampler = sampler;

        let white: u32 = 0xFFFF_FFFF;
        let td = D3D11_TEXTURE2D_DESC {
            Width: 1,
            Height: 1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: &white as *const u32 as *const c_void,
            SysMemPitch: 4,
            SysMemSlicePitch: 0,
        };
        let mut white_tex = None;
        if device
            .CreateTexture2D(&td, Some(&init), Some(&mut white_tex))
            .is_err()
        {
            return false;
        }
        let mut white_srv = None;
        if device
            .CreateShaderResourceView(white_tex.as_ref().unwrap(), None, Some(&mut white_srv))
            .is_err()
        {
            return false;
        }
        st.white_tex = white_tex;
        st.white_srv = white_srv;

        // Blur resources.
        let mut bbd = D3D11_BLEND_DESC::default();
        bbd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_ONE,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_ONE,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blur_blend = None;
        if device.CreateBlendState(&bbd, Some(&mut blur_blend)).is_err() {
            return false;
        }
        st.blur_blend = blur_blend;
        let brd = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            FrontCounterClockwise: false.into(),
            DepthBias: 0,
            DepthBiasClamp: 0.0,
            SlopeScaledDepthBias: 0.0,
            DepthClipEnable: true.into(),
            ScissorEnable: false.into(),
            MultisampleEnable: false.into(),
            AntialiasedLineEnable: false.into(),
        };
        let mut blur_rasterizer = None;
        if device
            .CreateRasterizerState(&brd, Some(&mut blur_rasterizer))
            .is_err()
        {
            return false;
        }
        st.blur_rasterizer = blur_rasterizer;
        let cbd = D3D11_BUFFER_DESC {
            ByteWidth: 16,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut blur_cb = None;
        if device.CreateBuffer(&cbd, None, Some(&mut blur_cb)).is_err() {
            return false;
        }
        st.blur_cb = blur_cb;
        let mut blur_vs = None;
        if device
            .CreateVertexShader(
                shaders::BLUR_FULLSCREEN_VS_BYTECODE,
                None::<&ID3D11ClassLinkage>,
                Some(&mut blur_vs),
            )
            .is_err()
        {
            return false;
        }
        st.blur_vs = blur_vs;
        let mut blur_down = None;
        if device
            .CreatePixelShader(
                shaders::BLUR_DOWNSAMPLE_PS_BYTECODE,
                None::<&ID3D11ClassLinkage>,
                Some(&mut blur_down),
            )
            .is_err()
        {
            return false;
        }
        st.blur_downsample_ps = blur_down;
        let mut blur_up = None;
        if device
            .CreatePixelShader(
                shaders::BLUR_UPSAMPLE_PS_BYTECODE,
                None::<&ID3D11ClassLinkage>,
                Some(&mut blur_up),
            )
            .is_err()
        {
            return false;
        }
        st.blur_upsample_ps = blur_up;

        let mut cb = None;
        if device
            .CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 64,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                },
                None,
                Some(&mut cb),
            )
            .is_err()
        {
            return false;
        }
        st.cb = cb;
        st.vb_capacity = K_INITIAL_VB_SIZE;
        st.ib_capacity = K_INITIAL_IB_SIZE;
        st.vb = create_buffer(&device, st.vb_capacity, D3D11_BIND_VERTEX_BUFFER);
        st.ib = create_buffer(&device, st.ib_capacity, D3D11_BIND_INDEX_BUFFER);
        if st.vb.is_none() || st.ib.is_none() {
            return false;
        }
    }
    st.last_time = Some(Instant::now());
    let _ = STATE.set(Global(UnsafeCell::new(st)));
    let _ = lists();
    true
}

pub fn is_initialized() -> bool {
    STATE.get().is_some()
}

pub fn begin_frame(update_timing: bool) {
    if let Some(st) = state_opt() {
        if update_timing {
            let now = Instant::now();
            if let Some(last) = st.last_time {
                st.dt = ((now - last).as_secs_f32()).min(0.1);
                if st.dt > 0.0 {
                    let instant = 1.0 / st.dt;
                    st.fps = st.fps * 0.9 + instant * 0.1;
                }
            }
            st.last_time = Some(now);
        }
    }
    let l = lists();
    for list in l.lists.iter_mut() {
        list.clear();
    }
}

fn decode_utf8(bytes: &[u8], index: &mut usize) -> u32 {
    if *index >= bytes.len() {
        return 0;
    }
    let b = bytes[*index];
    let (mut cp, extra) = if b < 0x80 {
        (b as u32, 0)
    } else if b < 0xc0 {
        *index += 1;
        return 0xfffd;
    } else if b < 0xe0 {
        ((b & 0x1f) as u32, 1)
    } else if b < 0xf0 {
        ((b & 0x0f) as u32, 2)
    } else if b < 0xf8 {
        ((b & 0x07) as u32, 3)
    } else {
        *index += 1;
        return 0xfffd;
    };
    *index += 1;
    for _ in 0..extra {
        if *index >= bytes.len() {
            return 0xfffd;
        }
        let cont = bytes[*index];
        if (cont & 0xc0) != 0x80 {
            return 0xfffd;
        }
        cp = (cp << 6) | ((cont & 0x3f) as u32);
        *index += 1;
    }
    cp
}

fn resolve_glyph(font: *mut Font, cp: u32) -> (*mut Font, Glyph) {
    if font.is_null() {
        return (font, Glyph::default());
    }
    let st = state();
    let f = unsafe { &mut *font };
    if let Some(glyph) = f.glyphs.get(&cp) {
        return (font, *glyph);
    }
    let mut glyph = Glyph::default();
    if f.has_glyph(cp) && f.rasterize(cp) {
        if let Some(g) = f.glyphs.get(&cp) {
            glyph = *g;
        }
    } else if !f.missing.advance.is_finite() {
        f.missing = Glyph::default();
    }
    if glyph.advance == 0.0 && !f.glyphs.contains_key(&cp) {
        glyph = f.missing;
    }
    let context = st.context.clone();
    if let Some(context) = context {
        f.flush_atlas(&context);
    }
    (font, glyph)
}

impl DrawList {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.commands.clear();
        self.clip_stack.clear();
        self.alpha_stack.clear();
    }

    pub fn alpha(&self) -> f32 {
        self.alpha_stack.last().copied().unwrap_or(1.0)
    }

    pub fn push_alpha(&mut self, a: f32) {
        self.alpha_stack.push(a.clamp(0.0, 1.0));
    }

    pub fn pop_alpha(&mut self) {
        self.alpha_stack.pop();
    }

    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let mut r = RECT {
            left: x.floor() as i32,
            top: y.floor() as i32,
            right: (x + w).ceil() as i32,
            bottom: (y + h).ceil() as i32,
        };
        if let Some(p) = self.clip_stack.last() {
            r.left = r.left.max(p.left);
            r.top = r.top.max(p.top);
            r.right = r.right.min(p.right);
            r.bottom = r.bottom.min(p.bottom);
        }
        self.clip_stack.push(r);
    }

    pub fn push_clip_absolute(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.clip_stack.push(RECT {
            left: x.floor() as i32,
            top: y.floor() as i32,
            right: (x + w).ceil() as i32,
            bottom: (y + h).ceil() as i32,
        });
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    fn ensure_cmd(&mut self, texture: Option<&ID3D11ShaderResourceView>) {
        let has_clip = !self.clip_stack.is_empty();
        let clip = self.clip_stack.last().copied().unwrap_or_default();
        if let Some(last) = self.commands.last() {
            let same_tex = match (&last.texture, texture) {
                (None, None) => true,
                (Some(a), Some(b)) => a.as_raw() == b.as_raw(),
                _ => false,
            };
            if same_tex && last.has_scissor == has_clip
                && (!has_clip
                    || (last.scissor.left == clip.left
                        && last.scissor.top == clip.top
                        && last.scissor.right == clip.right
                        && last.scissor.bottom == clip.bottom))
                {
                    return;
                }
        }
        self.commands.push(DrawCmd {
            idx_offset: self.indices.len() as u32,
            idx_count: 0,
            texture: texture.cloned(),
            scissor: clip,
            has_scissor: has_clip,
        });
    }

    fn emit_vtx(&mut self, x: f32, y: f32, u: f32, v: f32, mut c: Color) -> u32 {
        let a = self.alpha();
        if a < 1.0 {
            c.a = (c.a as f32 * a) as u8;
        }
        let idx = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            pos: [x, y],
            uv: [u, v],
            col: c,
        });
        idx
    }

    fn emit_idx(&mut self, a: u32, b: u32, c: u32) {
        self.indices.push(a);
        self.indices.push(b);
        self.indices.push(c);
        if let Some(cmd) = self.commands.last_mut() {
            cmd.idx_count += 3;
        }
    }

    fn emit_quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.emit_idx(a, b, c);
        self.emit_idx(a, c, d);
    }

    pub fn rect_filled(&mut self, x: f32, y: f32, w: f32, h: f32, col: Color) {
        if w <= 0.0 || h <= 0.0 || col.a == 0 {
            return;
        }
        self.ensure_cmd(None);
        let a = self.emit_vtx(x, y, 0.0, 0.0, col);
        let b = self.emit_vtx(x + w, y, 1.0, 0.0, col);
        let c = self.emit_vtx(x + w, y + h, 1.0, 1.0, col);
        let d = self.emit_vtx(x, y + h, 0.0, 1.0, col);
        self.emit_quad(a, b, c, d);
    }

    pub fn rect_filled_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        col: Color,
        rounding: CornerRadius,
        aa: bool,
    ) {
        if w <= 0.0 || h <= 0.0 || col.a == 0 {
            return;
        }
        if rounding.tl <= 0.5 && rounding.tr <= 0.5 && rounding.br <= 0.5 && rounding.bl <= 0.5 {
            self.rect_filled(x, y, w, h, col);
            return;
        }
        let path = self.rounded_rect_path(x, y, w, h, rounding);
        self.convex_filled(&path, col, aa);
    }

    pub fn rect_filled_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tl: Color,
        tr: Color,
        br: Color,
        bl: Color,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.ensure_cmd(None);
        let a = self.emit_vtx(x, y, 0.0, 0.0, tl);
        let b = self.emit_vtx(x + w, y, 1.0, 0.0, tr);
        let c = self.emit_vtx(x + w, y + h, 1.0, 1.0, br);
        let d = self.emit_vtx(x, y + h, 0.0, 1.0, bl);
        self.emit_quad(a, b, c, d);
    }

    pub fn rect_filled_gradient_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tl: Color,
        tr: Color,
        br: Color,
        bl: Color,
        rounding: CornerRadius,
        aa: bool,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if rounding.tl <= 0.5 && rounding.tr <= 0.5 && rounding.br <= 0.5 && rounding.bl <= 0.5 {
            self.rect_filled_gradient(x, y, w, h, tl, tr, br, bl);
            return;
        }
        let path = self.rounded_rect_path(x, y, w, h, rounding);
        let count = path.len() / 2;
        if count < 3 {
            return;
        }
        let inv_w = 1.0 / w;
        let inv_h = 1.0 / h;
        let lerp_color = |px: f32, py: f32| -> Color {
            let sx = ((px - x) * inv_w).clamp(0.0, 1.0);
            let sy = ((py - y) * inv_h).clamp(0.0, 1.0);
            let mix = |c00: u8, c10: u8, c01: u8, c11: u8| -> u8 {
                (c00 as f32 * (1.0 - sx) * (1.0 - sy)
                    + c10 as f32 * sx * (1.0 - sy)
                    + c01 as f32 * (1.0 - sx) * sy
                    + c11 as f32 * sx * sy) as u8
            };
            Color::new(
                mix(tl.r, tr.r, bl.r, br.r),
                mix(tl.g, tr.g, bl.g, br.g),
                mix(tl.b, tr.b, bl.b, br.b),
                mix(tl.a, tr.a, bl.a, br.a),
            )
        };
        self.ensure_cmd(None);
        if !aa {
            let mut first = 0u32;
            for i in 0..count {
                let px = path[i * 2];
                let py = path[i * 2 + 1];
                let v = self.emit_vtx(px, py, 0.5, 0.5, lerp_color(px, py));
                if i == 0 {
                    first = v;
                }
            }
            for i in 0..count - 2 {
                self.emit_idx(first, first + i as u32 + 1, first + i as u32 + 2);
            }
            return;
        }
        let aa_half = 0.5f32;
        let mut centroid_x = 0.0f32;
        let mut centroid_y = 0.0f32;
        for i in 0..count {
            centroid_x += path[i * 2];
            centroid_y += path[i * 2 + 1];
        }
        centroid_x /= count as f32;
        centroid_y /= count as f32;
        let mut normals = vec![0.0f32; count * 2];
        for i in 0..count {
            let j = (i + 1) % count;
            let dx = path[j * 2] - path[i * 2];
            let dy = path[j * 2 + 1] - path[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = dy / len;
                normals[i * 2 + 1] = -dx / len;
            }
        }
        {
            let mid_x = (path[0] + path[2]) * 0.5;
            let mid_y = (path[1] + path[3]) * 0.5;
            let dot = normals[0] * (mid_x - centroid_x) + normals[1] * (mid_y - centroid_y);
            if dot < 0.0 {
                for n in normals.iter_mut() {
                    *n = -*n;
                }
            }
        }
        let base = self.vertices.len() as u32;
        for i in 0..count {
            let prev = (i + count - 1) % count;
            let mut nx = (normals[prev * 2] + normals[i * 2]) * 0.5;
            let mut ny = (normals[prev * 2 + 1] + normals[i * 2 + 1]) * 0.5;
            let dm = (nx * nx + ny * ny).sqrt();
            let mut miter = 1.0f32;
            if dm > 0.0001 {
                miter = (1.0 / dm).min(4.0);
                nx /= dm;
                ny /= dm;
            }
            let px = path[i * 2];
            let py = path[i * 2 + 1];
            let inset = aa_half * miter;
            let col = lerp_color(px, py);
            self.emit_vtx(px - nx * inset, py - ny * inset, 0.5, 0.5, col);
            self.emit_vtx(px + nx * inset, py + ny * inset, 0.5, 0.5, col.alpha(0));
        }
        for i in 0..count - 2 {
            self.emit_idx(base, base + (i as u32 + 1) * 2, base + (i as u32 + 2) * 2);
        }
        for i in 0..count {
            let j = (i + 1) % count;
            let ci = base + i as u32 * 2;
            let ni = base + j as u32 * 2;
            self.emit_quad(ci, ni, ni + 1, ci + 1);
        }
    }

    pub fn rect_filled_blurred(&mut self, x: f32, y: f32, w: f32, h: f32, tint: Color) {
        if w <= 0.0 || h <= 0.0 || tint.a == 0 {
            return;
        }
        let Some(st) = state_opt() else { return };
        let Some(blur_srv) = st.blur_chain.first().and_then(|l| l.srv.clone()) else {
            return;
        };
        let vp_w = st.blur_cached_w as f32;
        let vp_h = st.blur_cached_h as f32;
        if vp_w <= 0.0 || vp_h <= 0.0 {
            return;
        }
        let u0 = x / vp_w;
        let v0 = y / vp_h;
        let u1 = (x + w) / vp_w;
        let v1 = (y + h) / vp_h;
        self.ensure_cmd(Some(&blur_srv));
        let a = self.emit_vtx(x, y, u0, v0, tint);
        let b = self.emit_vtx(x + w, y, u1, v0, tint);
        let c = self.emit_vtx(x + w, y + h, u1, v1, tint);
        let d = self.emit_vtx(x, y + h, u0, v1, tint);
        self.emit_quad(a, b, c, d);
    }

    pub fn rect_filled_blurred_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rounding: CornerRadius,
        tint: Color,
        aa: bool,
    ) {
        if w <= 0.0 || h <= 0.0 || tint.a == 0 {
            return;
        }
        if rounding.tl <= 0.5 && rounding.tr <= 0.5 && rounding.br <= 0.5 && rounding.bl <= 0.5 {
            self.rect_filled_blurred(x, y, w, h, tint);
            return;
        }
        let Some(st) = state_opt() else { return };
        let Some(blur_srv) = st.blur_chain.first().and_then(|l| l.srv.clone()) else {
            return;
        };
        let vp_w = st.blur_cached_w as f32;
        let vp_h = st.blur_cached_h as f32;
        if vp_w <= 0.0 || vp_h <= 0.0 {
            return;
        }
        let path = self.rounded_rect_path(x, y, w, h, rounding);
        let count = path.len() / 2;
        if count < 3 {
            return;
        }
        self.ensure_cmd(Some(&blur_srv));
        if !aa {
            let mut first = 0u32;
            for i in 0..count {
                let px = path[i * 2];
                let py = path[i * 2 + 1];
                let vtx = self.emit_vtx(px, py, px / vp_w, py / vp_h, tint);
                if i == 0 {
                    first = vtx;
                }
            }
            for i in 0..count - 2 {
                self.emit_idx(first, first + i as u32 + 1, first + i as u32 + 2);
            }
            return;
        }
        let aa_half = 0.5f32;
        let transparent = tint.alpha(0);
        let mut centroid_x = 0.0f32;
        let mut centroid_y = 0.0f32;
        for i in 0..count {
            centroid_x += path[i * 2];
            centroid_y += path[i * 2 + 1];
        }
        centroid_x /= count as f32;
        centroid_y /= count as f32;
        let base = self.vertices.len() as u32;
        self.emit_vtx(centroid_x, centroid_y, centroid_x / vp_w, centroid_y / vp_h, tint);
        let mut normals = vec![0.0f32; count * 2];
        for i in 0..count {
            let j = (i + 1) % count;
            let dx = path[j * 2] - path[i * 2];
            let dy = path[j * 2 + 1] - path[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = -dy / len;
                normals[i * 2 + 1] = dx / len;
            }
        }
        {
            let mid_x = (path[0] + path[2]) * 0.5;
            let mid_y = (path[1] + path[3]) * 0.5;
            let dot = normals[0] * (mid_x - centroid_x) + normals[1] * (mid_y - centroid_y);
            if dot < 0.0 {
                for n in normals.iter_mut() {
                    *n = -*n;
                }
            }
        }
        for i in 0..count {
            let prev = (i + count - 1) % count;
            let mut nx = (normals[prev * 2] + normals[i * 2]) * 0.5;
            let mut ny = (normals[prev * 2 + 1] + normals[i * 2 + 1]) * 0.5;
            let dm = (nx * nx + ny * ny).sqrt();
            let mut miter = 1.0f32;
            if dm > 0.0001 {
                miter = (1.0 / dm).min(4.0);
                nx /= dm;
                ny /= dm;
            }
            let px = path[i * 2];
            let py = path[i * 2 + 1];
            let offset = aa_half * miter;
            let inner_x = px - nx * offset;
            let inner_y = py - ny * offset;
            let outer_x = px + nx * offset;
            let outer_y = py + ny * offset;
            self.emit_vtx(inner_x, inner_y, inner_x / vp_w, inner_y / vp_h, tint);
            self.emit_vtx(outer_x, outer_y, outer_x / vp_w, outer_y / vp_h, transparent);
        }
        let center = base;
        for i in 0..count {
            let next = (i + 1) % count;
            let curr_inner = base + 1 + i as u32 * 2;
            let next_inner = base + 1 + next as u32 * 2;
            self.emit_idx(center, curr_inner, next_inner);
        }
        for i in 0..count {
            let next = (i + 1) % count;
            let ci = base + 1 + i as u32 * 2;
            let co = ci + 1;
            let ni = base + 1 + next as u32 * 2;
            let no = ni + 1;
            self.emit_quad(ci, ni, no, co);
        }
    }

    pub fn circle_filled(&mut self, cx: f32, cy: f32, radius: f32, col: Color, segments: i32, aa: bool) {
        if radius <= 0.0 || col.a == 0 {
            return;
        }
        let segments = if segments <= 0 {
            self.auto_segments(radius)
        } else {
            segments
        };
        let step = std::f32::consts::TAU / segments as f32;
        let mut pts = vec![0.0f32; segments as usize * 2];
        for i in 0..segments as usize {
            let a = step * i as f32;
            pts[i * 2] = cx + a.cos() * radius;
            pts[i * 2 + 1] = cy + a.sin() * radius;
        }
        self.convex_filled(&pts, col, aa);
    }

    pub fn triangle_filled(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        col: Color,
        aa: bool,
    ) {
        if col.a == 0 {
            return;
        }
        if aa {
            let pts = [x0, y0, x1, y1, x2, y2];
            self.convex_filled(&pts, col, true);
            return;
        }
        self.ensure_cmd(None);
        let a = self.emit_vtx(x0, y0, 0.0, 0.0, col);
        let b = self.emit_vtx(x1, y1, 0.0, 0.0, col);
        let c = self.emit_vtx(x2, y2, 0.0, 0.0, col);
        self.emit_idx(a, b, c);
    }

    pub fn convex_filled(&mut self, points: &[f32], col: Color, aa: bool) {
        let count = (points.len() / 2) as i32;
        if count < 3 || col.a == 0 {
            return;
        }
        self.ensure_cmd(None);
        let count_u = count as usize;
        if !aa {
            let mut first = 0u32;
            for i in 0..count_u {
                let v = self.emit_vtx(points[i * 2], points[i * 2 + 1], 0.5, 0.5, col);
                if i == 0 {
                    first = v;
                }
            }
            for i in 0..count_u - 2 {
                self.emit_idx(first, first + i as u32 + 1, first + i as u32 + 2);
            }
            return;
        }
        let aa_half = 0.5f32;
        let transparent = col.alpha(0);
        let mut centroid_x = 0.0f32;
        let mut centroid_y = 0.0f32;
        for i in 0..count_u {
            centroid_x += points[i * 2];
            centroid_y += points[i * 2 + 1];
        }
        centroid_x /= count as f32;
        centroid_y /= count as f32;
        let mut normals = vec![0.0f32; count_u * 2];
        for i in 0..count_u {
            let j = (i + 1) % count_u;
            let dx = points[j * 2] - points[i * 2];
            let dy = points[j * 2 + 1] - points[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = dy / len;
                normals[i * 2 + 1] = -dx / len;
            }
        }
        {
            let mid_x = (points[0] + points[2]) * 0.5;
            let mid_y = (points[1] + points[3]) * 0.5;
            let dot = normals[0] * (mid_x - centroid_x) + normals[1] * (mid_y - centroid_y);
            if dot < 0.0 {
                for n in normals.iter_mut() {
                    *n = -*n;
                }
            }
        }
        let base = self.vertices.len() as u32;
        for i in 0..count_u {
            let prev = (i + count_u - 1) % count_u;
            let mut nx = (normals[prev * 2] + normals[i * 2]) * 0.5;
            let mut ny = (normals[prev * 2 + 1] + normals[i * 2 + 1]) * 0.5;
            let mut miter = 1.0f32;
            let dm = (nx * nx + ny * ny).sqrt();
            if dm > 0.0001 {
                miter = 1.0 / dm;
                nx /= dm;
                ny /= dm;
            }
            miter = miter.min(4.0);
            let px = points[i * 2];
            let py = points[i * 2 + 1];
            let inset = aa_half * miter;
            let outset = aa_half * miter;
            self.emit_vtx(px - nx * inset, py - ny * inset, 0.5, 0.5, col);
            self.emit_vtx(px + nx * outset, py + ny * outset, 0.5, 0.5, transparent);
        }
        for i in 0..count_u - 2 {
            self.emit_idx(base, base + (i as u32 + 1) * 2, base + (i as u32 + 2) * 2);
        }
        for i in 0..count_u {
            let j = (i + 1) % count_u;
            let ci = base + i as u32 * 2;
            let co = ci + 1;
            let ni = base + j as u32 * 2;
            let no = ni + 1;
            self.emit_quad(ci, ni, no, co);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: Color, thickness: f32, aa: bool) {
        if w <= 0.0 || h <= 0.0 || col.a == 0 || thickness <= 0.0 {
            return;
        }
        let pts = [x, y, x + w, y, x + w, y + h, x, y + h];
        self.polyline(&pts, col, true, thickness, aa);
    }

    pub fn rect_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        col: Color,
        rounding: CornerRadius,
        thickness: f32,
        aa: bool,
    ) {
        if w <= 0.0 || h <= 0.0 || col.a == 0 || thickness <= 0.0 {
            return;
        }
        if rounding.tl <= 0.5 && rounding.tr <= 0.5 && rounding.br <= 0.5 && rounding.bl <= 0.5 {
            self.rect(x, y, w, h, col, thickness, aa);
            return;
        }
        let path = self.rounded_rect_path(x, y, w, h, rounding);
        self.polyline(&path, col, true, thickness, aa);
    }

    pub fn circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        col: Color,
        thickness: f32,
        segments: i32,
        aa: bool,
    ) {
        if radius <= 0.0 || col.a == 0 || thickness <= 0.0 {
            return;
        }
        let segments = if segments <= 0 {
            self.auto_segments(radius)
        } else {
            segments
        };
        let step = std::f32::consts::TAU / segments as f32;
        let mut pts = vec![0.0f32; segments as usize * 2];
        for i in 0..segments as usize {
            let a = step * i as f32;
            pts[i * 2] = cx + a.cos() * radius;
            pts[i * 2 + 1] = cy + a.sin() * radius;
        }
        self.polyline(&pts, col, true, thickness, aa);
    }

    pub fn line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        col: Color,
        thickness: f32,
        aa: bool,
    ) {
        if col.a == 0 || thickness <= 0.0 {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.0001 {
            return;
        }
        if aa {
            let pts = [x0, y0, x1, y1];
            self.polyline(&pts, col, false, thickness, true);
            return;
        }
        let nx = -dy / len;
        let ny = dx / len;
        let half = thickness * 0.5;
        self.ensure_cmd(None);
        let a = self.emit_vtx(x0 + nx * half, y0 + ny * half, 0.0, 0.0, col);
        let b = self.emit_vtx(x1 + nx * half, y1 + ny * half, 1.0, 0.0, col);
        let c = self.emit_vtx(x1 - nx * half, y1 - ny * half, 1.0, 1.0, col);
        let d = self.emit_vtx(x0 - nx * half, y0 - ny * half, 0.0, 1.0, col);
        self.emit_quad(a, b, c, d);
    }

    pub fn polyline(&mut self, points: &[f32], col: Color, closed: bool, thickness: f32, aa: bool) {
        let count = (points.len() / 2) as i32;
        if count < 2 || col.a == 0 || thickness <= 0.0 {
            return;
        }
        let seg_count = if closed { count } else { count - 1 };
        let count_u = count as usize;
        let seg_u = seg_count as usize;
        self.ensure_cmd(None);
        let mut normals = vec![0.0f32; seg_u * 2];
        for i in 0..seg_u {
            let j = if closed { (i + 1) % count_u } else { i + 1 };
            let dx = points[j * 2] - points[i * 2];
            let dy = points[j * 2 + 1] - points[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = -dy / len;
                normals[i * 2 + 1] = dx / len;
            }
        }
        let get_normal = |i: i32| -> (f32, f32, f32) {
            let mut out_nx;
            let mut out_ny;
            if closed {
                let prev = ((i - 1 + seg_count) % seg_count) as usize;
                let cur = (i % seg_count) as usize;
                out_nx = (normals[prev * 2] + normals[cur * 2]) * 0.5;
                out_ny = (normals[prev * 2 + 1] + normals[cur * 2 + 1]) * 0.5;
            } else if i == 0 {
                out_nx = normals[0];
                out_ny = normals[1];
            } else if i == count - 1 {
                out_nx = normals[(seg_count - 1) as usize * 2];
                out_ny = normals[(seg_count - 1) as usize * 2 + 1];
            } else {
                out_nx = (normals[(i - 1) as usize * 2] + normals[i as usize * 2]) * 0.5;
                out_ny = (normals[(i - 1) as usize * 2 + 1] + normals[i as usize * 2 + 1]) * 0.5;
            }
            let dm = (out_nx * out_nx + out_ny * out_ny).sqrt();
            
            let miter = if dm > 0.0001 {
                out_nx /= dm;
                out_ny /= dm;
                (1.0 / dm).min(4.0)
            } else {
                1.0
            };
            (out_nx, out_ny, miter)
        };
        if !aa {
            let half = thickness * 0.5;
            let mut first_top = 0u32;
            for i in 0..count {
                let px = points[i as usize * 2];
                let py = points[i as usize * 2 + 1];
                let (nx, ny, miter) = get_normal(i);
                let ext = half * miter;
                let top = self.emit_vtx(px + nx * ext, py + ny * ext, 0.0, 0.0, col);
                self.emit_vtx(px - nx * ext, py - ny * ext, 1.0, 1.0, col);
                if i == 0 {
                    first_top = top;
                }
            }
            for i in 0..seg_count {
                let j = if closed { (i + 1) % count } else { i + 1 };
                let ct = first_top + i as u32 * 2;
                let cb = ct + 1;
                let nt = first_top + j as u32 * 2;
                let nb = nt + 1;
                self.emit_quad(ct, nt, nb, cb);
            }
            return;
        }
        let fringe = 1.0f32;
        let half = (thickness - fringe) * 0.5;
        let half_stroke = half.max(0.0);
        let half_outer = half_stroke + fringe;
        let transparent = col.alpha(0);
        let base = self.vertices.len() as u32;
        for i in 0..count {
            let px = points[i as usize * 2];
            let py = points[i as usize * 2 + 1];
            let (nx, ny, miter) = get_normal(i);
            let stroke_ext = half_stroke * miter;
            let outer_ext = half_outer * miter;
            self.emit_vtx(px + nx * outer_ext, py + ny * outer_ext, 0.0, 0.0, transparent);
            self.emit_vtx(px + nx * stroke_ext, py + ny * stroke_ext, 0.0, 0.0, col);
            self.emit_vtx(px - nx * stroke_ext, py - ny * stroke_ext, 1.0, 1.0, col);
            self.emit_vtx(px - nx * outer_ext, py - ny * outer_ext, 1.0, 1.0, transparent);
        }
        for i in 0..seg_count {
            let j = if closed { (i + 1) % count } else { i + 1 };
            let ci = base + i as u32 * 4;
            let ni = base + j as u32 * 4;
            self.emit_quad(ci, ci + 1, ni + 1, ni);
            self.emit_quad(ci + 1, ci + 2, ni + 2, ni + 1);
            self.emit_quad(ci + 2, ci + 3, ni + 3, ni + 2);
        }
    }

    pub fn polyline_gradient(
        &mut self,
        points: &[f32],
        colors: &[Color],
        closed: bool,
        thickness: f32,
        aa: bool,
    ) {
        let count = (points.len() / 2) as i32;
        if count < 2 || thickness <= 0.0 || colors.is_empty() {
            return;
        }
        let seg_count = if closed { count } else { count - 1 };
        let count_u = count as usize;
        let seg_u = seg_count as usize;
        self.ensure_cmd(None);
        let mut normals = vec![0.0f32; seg_u * 2];
        for i in 0..seg_u {
            let j = if closed { (i + 1) % count_u } else { i + 1 };
            let dx = points[j * 2] - points[i * 2];
            let dy = points[j * 2 + 1] - points[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = -dy / len;
                normals[i * 2 + 1] = dx / len;
            }
        }
        let get_normal = |i: i32| -> (f32, f32, f32) {
            let mut out_nx;
            let mut out_ny;
            if closed {
                let prev = ((i - 1 + seg_count) % seg_count) as usize;
                let cur = (i % seg_count) as usize;
                out_nx = (normals[prev * 2] + normals[cur * 2]) * 0.5;
                out_ny = (normals[prev * 2 + 1] + normals[cur * 2 + 1]) * 0.5;
            } else if i == 0 {
                out_nx = normals[0];
                out_ny = normals[1];
            } else if i == count - 1 {
                out_nx = normals[(seg_count - 1) as usize * 2];
                out_ny = normals[(seg_count - 1) as usize * 2 + 1];
            } else {
                out_nx = (normals[(i - 1) as usize * 2] + normals[i as usize * 2]) * 0.5;
                out_ny = (normals[(i - 1) as usize * 2 + 1] + normals[i as usize * 2 + 1]) * 0.5;
            }
            let dm = (out_nx * out_nx + out_ny * out_ny).sqrt();
            
            let miter = if dm > 0.0001 {
                out_nx /= dm;
                out_ny /= dm;
                (1.0 / dm).min(4.0)
            } else {
                1.0
            };
            (out_nx, out_ny, miter)
        };
        let get_color = |i: usize| -> Color { colors[i.min(colors.len() - 1)] };
        let fringe = 1.0f32;
        let half = (thickness - fringe) * 0.5;
        let half_stroke = half.max(0.0);
        let half_outer = half_stroke + fringe;
        let base = self.vertices.len() as u32;
        for i in 0..count_u {
            let px = points[i * 2];
            let py = points[i * 2 + 1];
            let c = get_color(i);
            let transparent = c.alpha(0);
            let (nx, ny, miter) = get_normal(i as i32);
            let stroke_ext = half_stroke * miter;
            let outer_ext = half_outer * miter;
            self.emit_vtx(px + nx * outer_ext, py + ny * outer_ext, 0.0, 0.0, transparent);
            self.emit_vtx(px + nx * stroke_ext, py + ny * stroke_ext, 0.0, 0.0, c);
            self.emit_vtx(px - nx * stroke_ext, py - ny * stroke_ext, 1.0, 1.0, c);
            self.emit_vtx(px - nx * outer_ext, py - ny * outer_ext, 1.0, 1.0, transparent);
        }
        let _ = aa;
        for i in 0..seg_u {
            let j = if closed { (i + 1) % count_u } else { i + 1 };
            let ci = base + i as u32 * 4;
            let ni = base + j as u32 * 4;
            self.emit_quad(ci, ci + 1, ni + 1, ni);
            self.emit_quad(ci + 1, ci + 2, ni + 2, ni + 1);
            self.emit_quad(ci + 2, ci + 3, ni + 3, ni + 2);
        }
    }

    fn auto_segments(&self, radius: f32) -> i32 {
        if radius <= 0.0 {
            return 4;
        }
        let segs = (std::f32::consts::TAU * radius / 1.5).ceil() as i32;
        segs.clamp(24, 128)
    }

    fn rounded_rect_path(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: CornerRadius,
    ) -> Vec<f32> {
        let mut path = Vec::new();
        let max_r = w.min(h) * 0.5;
        let tl = r.tl.clamp(0.0, max_r);
        let tr = r.tr.clamp(0.0, max_r);
        let br = r.br.clamp(0.0, max_r);
        let bl = r.bl.clamp(0.0, max_r);
        let half_pi = std::f32::consts::FRAC_PI_2;
        let arc = |path: &mut Vec<f32>, cx: f32, cy: f32, radius: f32, start: f32, segments: i32| {
            if radius <= 0.5 {
                if path.len() < 2
                    || path[path.len() - 2] != cx
                    || path[path.len() - 1] != cy
                {
                    path.push(cx);
                    path.push(cy);
                }
                return;
            }
            let step = half_pi / segments as f32;
            for i in 0..segments {
                let a = start + step * i as f32;
                path.push(cx + a.cos() * radius);
                path.push(cy + a.sin() * radius);
            }
        };
        let segs_tl = (self.auto_segments(tl) / 4).max(1);
        arc(&mut path, x + tl, y + tl, tl, std::f32::consts::PI, segs_tl);
        let segs_tr = (self.auto_segments(tr) / 4).max(1);
        arc(&mut path, x + w - tr, y + tr, tr, std::f32::consts::PI + half_pi, segs_tr);
        let segs_br = (self.auto_segments(br) / 4).max(1);
        arc(&mut path, x + w - br, y + h - br, br, 0.0, segs_br);
        let segs_bl = (self.auto_segments(bl) / 4).max(1);
        arc(&mut path, x + bl, y + h - bl, bl, half_pi, segs_bl);
        path
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str, col: Color) {
        self.text_font(x, y, text, col, std::ptr::null_mut());
    }

    pub fn text_font(&mut self, x: f32, y: f32, text: &str, col: Color, font: *mut Font) {
        if text.is_empty() || col.a == 0 {
            return;
        }
        let f = if font.is_null() { current_font() } else { font };
        if f.is_null() {
            return;
        }
        let (ascent, line_height) = {
            let ff = unsafe { &*f };
            (ff.ascent, ff.line_height)
        };
        let mut cx = x.floor();
        let mut cy = (y + ascent).floor();
        let bytes = text.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            let cp = decode_utf8(bytes, &mut index);
            if cp == b'\n' as u32 {
                cx = x.floor();
                cy += line_height;
                continue;
            }
            if cp < 32 {
                continue;
            }
            if cp == 0 {
                break;
            }
            let (owner, gl) = resolve_glyph(f, cp);
            if gl.width > 0.0 && gl.height > 0.0 {
                let (atlas_w, atlas_h, srv) = {
                    let ff = unsafe { &*owner };
                    (ff.atlas_w, ff.atlas_h, ff.atlas_srv.clone())
                };
                let inv_w = 1.0 / atlas_w as f32;
                let inv_h = 1.0 / atlas_h as f32;
                self.ensure_cmd(Some(&srv));
                let gx = cx + gl.bearing_x;
                let gy = cy - gl.bearing_y;
                let gw = gl.width;
                let gh = gl.height;
                let u0 = gl.atlas_x * inv_w;
                let v0 = gl.atlas_y * inv_h;
                let u1 = (gl.atlas_x + gl.width) * inv_w;
                let v1 = (gl.atlas_y + gl.height) * inv_h;
                let a = self.emit_vtx(gx, gy, u0, v0, col);
                let b = self.emit_vtx(gx + gw, gy, u1, v0, col);
                let c = self.emit_vtx(gx + gw, gy + gh, u1, v1, col);
                let d = self.emit_vtx(gx, gy + gh, u0, v1, col);
                self.emit_quad(a, b, c, d);
            }
            cx += gl.advance;
        }
    }

    pub fn text_styled(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        col: Color,
        style: TextStyle,
        font: *mut Font,
    ) {
        self.text_styled_col(x, y, text, col, style, Color::TRANSPARENT, font);
    }

    pub fn text_styled_col(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        col: Color,
        style: TextStyle,
        shadow_col: Color,
        font: *mut Font,
    ) {
        if text.is_empty() || col.a == 0 {
            return;
        }
        let default_shadow = Color::new(0, 0, 0, (col.a as f32 * 0.64) as u8);
        let effect = if shadow_col.a > 0 { shadow_col } else { default_shadow };
        match style {
            TextStyle::Shadowed => self.text_font(x + 1.0, y + 1.0, text, effect, font),
            TextStyle::Outlined => {
                for (ox, oy) in [(-1.0f32, 0.0f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    self.text_font(x + ox, y + oy, text, effect, font);
                }
            }
            TextStyle::Normal => {}
        }
        self.text_font(x, y, text, col, font);
    }

    pub fn image(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tex: &ID3D11ShaderResourceView,
        tint: Color,
    ) {
        self.image_uv(x, y, w, h, tex, 0.0, 0.0, 1.0, 1.0, tint);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tex: &ID3D11ShaderResourceView,
        rounding: CornerRadius,
        tint: Color,
        aa: bool,
    ) {
        if w <= 0.0 || h <= 0.0 || tint.a == 0 {
            return;
        }
        if rounding.tl <= 0.5 && rounding.tr <= 0.5 && rounding.br <= 0.5 && rounding.bl <= 0.5 {
            self.image(x, y, w, h, tex, tint);
            return;
        }
        let path = self.rounded_rect_path(x, y, w, h, rounding);
        let count = path.len() / 2;
        if count < 3 {
            return;
        }
        let inv_w = 1.0 / w;
        let inv_h = 1.0 / h;
        self.ensure_cmd(Some(tex));
        if !aa {
            let mut first = 0u32;
            for i in 0..count {
                let px = path[i * 2];
                let py = path[i * 2 + 1];
                let u = ((px - x) * inv_w).clamp(0.0, 1.0);
                let v = ((py - y) * inv_h).clamp(0.0, 1.0);
                let vtx = self.emit_vtx(px, py, u, v, tint);
                if i == 0 {
                    first = vtx;
                }
            }
            for i in 0..count - 2 {
                self.emit_idx(first, first + i as u32 + 1, first + i as u32 + 2);
            }
            return;
        }
        let aa_half = 0.5f32;
        let transparent = tint.alpha(0);
        let mut centroid_x = 0.0f32;
        let mut centroid_y = 0.0f32;
        for i in 0..count {
            centroid_x += path[i * 2];
            centroid_y += path[i * 2 + 1];
        }
        centroid_x /= count as f32;
        centroid_y /= count as f32;
        let mut normals = vec![0.0f32; count * 2];
        for i in 0..count {
            let j = (i + 1) % count;
            let dx = path[j * 2] - path[i * 2];
            let dy = path[j * 2 + 1] - path[i * 2 + 1];
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0001 {
                normals[i * 2] = dy / len;
                normals[i * 2 + 1] = -dx / len;
            }
        }
        {
            let mid_x = (path[0] + path[2]) * 0.5;
            let mid_y = (path[1] + path[3]) * 0.5;
            let dot = normals[0] * (mid_x - centroid_x) + normals[1] * (mid_y - centroid_y);
            if dot < 0.0 {
                for n in normals.iter_mut() {
                    *n = -*n;
                }
            }
        }
        let base = self.vertices.len() as u32;
        for i in 0..count {
            let prev = (i + count - 1) % count;
            let mut nx = (normals[prev * 2] + normals[i * 2]) * 0.5;
            let mut ny = (normals[prev * 2 + 1] + normals[i * 2 + 1]) * 0.5;
            let dm = (nx * nx + ny * ny).sqrt();
            let mut miter = 1.0f32;
            if dm > 0.0001 {
                miter = (1.0 / dm).min(4.0);
                nx /= dm;
                ny /= dm;
            }
            let px = path[i * 2];
            let py = path[i * 2 + 1];
            let inset = aa_half * miter;
            let outset = aa_half * miter;
            let u = ((px - x) * inv_w).clamp(0.0, 1.0);
            let v = ((py - y) * inv_h).clamp(0.0, 1.0);
            self.emit_vtx(px - nx * inset, py - ny * inset, u, v, tint);
            self.emit_vtx(px + nx * outset, py + ny * outset, u, v, transparent);
        }
        for i in 0..count - 2 {
            self.emit_idx(base, base + (i as u32 + 1) * 2, base + (i as u32 + 2) * 2);
        }
        for i in 0..count {
            let j = (i + 1) % count;
            let ci = base + i as u32 * 2;
            let ni = base + j as u32 * 2;
            self.emit_quad(ci, ni, ni + 1, ci + 1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_uv(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tex: &ID3D11ShaderResourceView,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        tint: Color,
    ) {
        if w <= 0.0 || h <= 0.0 || tint.a == 0 {
            return;
        }
        self.ensure_cmd(Some(tex));
        let a = self.emit_vtx(x, y, u0, v0, tint);
        let b = self.emit_vtx(x + w, y, u1, v0, tint);
        let c = self.emit_vtx(x + w, y + h, u1, v1, tint);
        let d = self.emit_vtx(x, y + h, u0, v1, tint);
        self.emit_quad(a, b, c, d);
    }
}

pub fn get(layer: Layer) -> &'static mut DrawList {
    let l = lists();
    let index = layer as usize;
    let ptr: *mut DrawList = &mut l.lists[index];
    unsafe { &mut *ptr }
}

fn setup_pipeline(
    context: &ID3D11DeviceContext,
    st: &State,
    full_scissor: RECT,
) {
    let stride = std::mem::size_of::<Vertex>() as u32;
    let offsets = [0u32; 1];
    let vb_opt = [st.vb.clone().unwrap()];
    unsafe {
        if let Some(layout) = &st.layout {
            context.IASetInputLayout(layout);
        }
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context.IASetVertexBuffers(
            0,
            1,
            Some(vb_opt.as_ptr() as *const Option<ID3D11Buffer>),
            Some(&stride),
            Some(offsets.as_ptr()),
        );
        if let Some(ib) = &st.ib {
            context.IASetIndexBuffer(ib, DXGI_FORMAT_R32_UINT, 0);
        }
        if let Some(vs) = &st.vs {
            context.VSSetShader(vs, None);
        }
        if let Some(cb) = &st.cb {
            context.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
        }
        if let Some(ps) = &st.ps {
            context.PSSetShader(ps, None);
        }
        if let Some(sampler) = &st.sampler {
            context.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
        }
        if let Some(rast) = &st.rasterizer {
            context.RSSetState(rast);
        }
        context.RSSetScissorRects(Some(&[full_scissor]));
        let bf = [0.0f32; 4];
        if let Some(blend) = &st.blend {
            context.OMSetBlendState(blend, Some(&bf), 0xFFFF_FFFF);
        }
        if let Some(depth) = &st.depth {
            context.OMSetDepthStencilState(depth, 0);
        }
    }
}

pub fn end_frame() {
    let Some(st) = state_opt() else { return };
    let Some(context) = st.context.clone() else { return };
    let mut vp = D3D11_VIEWPORT::default();
    let mut vp_count = 1u32;
    unsafe { context.RSGetViewports(&mut vp_count, Some(&mut vp)) };
    let full_scissor = RECT {
        left: 0,
        top: 0,
        right: vp.Width.ceil() as i32,
        bottom: vp.Height.ceil() as i32,
    };
    let mut bb_w = 0i32;
    let mut bb_h = 0i32;
    {
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe { context.OMGetRenderTargets(Some(std::slice::from_mut(&mut rtv)), None) };
        if let Some(rtv) = rtv {
            if let Ok(res) = unsafe { rtv.GetResource() } {
                if let Ok(tex) = res.cast::<ID3D11Texture2D>() {
                    {
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        unsafe { tex.GetDesc(&mut desc) };
                        bb_w = desc.Width as i32;
                        bb_h = desc.Height as i32;
                    }
                }
            }
        }
    }
    if bb_w > 0 && bb_h > 0 && (bb_w != st.blur_cached_w || bb_h != st.blur_cached_h) {
        if let Some(device) = st.device.clone() {
            let _ = device;
            create_blur_textures(st.device.as_ref().unwrap(), bb_w, bb_h);
        }
    }
    unsafe {
        let Some(cb) = st.cb.clone() else { return };
        let mut cb_map = D3D11_MAPPED_SUBRESOURCE::default();
        if context
            .Map(&cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut cb_map))
            .is_ok()
        {
            let m = cb_map.pData as *mut f32;
            std::ptr::write_bytes(m, 0, 16);
            *m.add(0) = 2.0 / vp.Width;
            *m.add(5) = 2.0 / -vp.Height;
            *m.add(10) = 0.5;
            *m.add(12) = -1.0;
            *m.add(13) = 1.0;
            *m.add(14) = 0.5;
            *m.add(15) = 1.0;
            context.Unmap(&cb, 0);
        }
    }
    let blur_srv = st.blur_chain.first().and_then(|l| l.srv.clone());
    let l = lists();
    for layer_index in 0..3 {
        let dl = &mut l.lists[layer_index];
        if dl.vertices.is_empty() || dl.commands.is_empty() {
            continue;
        }
        let vtx_bytes = dl.vertices.len() * std::mem::size_of::<Vertex>();
        let idx_bytes = dl.indices.len() * std::mem::size_of::<u32>();
        let Some(device) = st.device.clone() else { return };
        if !grow_buffer(
            &mut st.vb,
            &mut st.vb_capacity,
            vtx_bytes as u32,
            D3D11_BIND_VERTEX_BUFFER,
            &device,
        ) || !grow_buffer(
            &mut st.ib,
            &mut st.ib_capacity,
            idx_bytes as u32,
            D3D11_BIND_INDEX_BUFFER,
            &device,
        ) {
            continue;
        }
        let mut vtx_map = D3D11_MAPPED_SUBRESOURCE::default();
        let mut idx_map = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            let (Some(vb), Some(ib)) = (st.vb.clone(), st.ib.clone()) else {
                continue;
            };
            if context
                .Map(&vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut vtx_map))
                .is_err()
            {
                continue;
            }
            if context
                .Map(&ib, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut idx_map))
                .is_err()
            {
                context.Unmap(&vb, 0);
                continue;
            }
            std::ptr::copy_nonoverlapping(
                dl.vertices.as_ptr() as *const u8,
                vtx_map.pData as *mut u8,
                vtx_bytes,
            );
            std::ptr::copy_nonoverlapping(
                dl.indices.as_ptr() as *const u8,
                idx_map.pData as *mut u8,
                idx_bytes,
            );
            context.Unmap(&vb, 0);
            context.Unmap(&ib, 0);
        }
        let mut pipeline_dirty = true;
        let mut blur_stale = true;
        let mut bound_tex: Option<usize> = None;
        let mut bound_scissor = full_scissor;
        for cmd in &dl.commands {
            if cmd.idx_count == 0 {
                continue;
            }
            let is_blur = blur_srv.is_some()
                && cmd
                    .texture
                    .as_ref()
                    .map(|t| Some(t.as_raw() as usize) == blur_srv.as_ref().map(|b| b.as_raw() as usize))
                    .unwrap_or(false);
            if is_blur && blur_stale && st.blur_scene_tex.is_some() {
                run_blur_pass();
                pipeline_dirty = true;
                blur_stale = false;
            }
            if pipeline_dirty {
                setup_pipeline(&context, st, full_scissor);
                pipeline_dirty = false;
                bound_tex = None;
                bound_scissor = full_scissor;
            }
            let mut scissor = full_scissor;
            if cmd.has_scissor {
                scissor.left = full_scissor.left.max(cmd.scissor.left);
                scissor.top = full_scissor.top.max(cmd.scissor.top);
                scissor.right = full_scissor.right.min(cmd.scissor.right);
                scissor.bottom = full_scissor.bottom.min(cmd.scissor.bottom);
                if scissor.right <= scissor.left || scissor.bottom <= scissor.top {
                    continue;
                }
            }
            if scissor.left != bound_scissor.left
                || scissor.top != bound_scissor.top
                || scissor.right != bound_scissor.right
                || scissor.bottom != bound_scissor.bottom
            {
                unsafe { context.RSSetScissorRects(Some(&[scissor])) };
                bound_scissor = scissor;
            }
            let tex = match (&cmd.texture, &st.white_srv) {
                (Some(t), _) => Some(t.as_raw() as usize),
                (None, Some(w)) => Some(w.as_raw() as usize),
                (None, None) => None,
            };
            if tex != bound_tex {
                let srv = match (&cmd.texture, &st.white_srv) {
                    (Some(t), _) => Some(t.clone()),
                    (None, Some(w)) => Some(w.clone()),
                    (None, None) => None,
                };
                unsafe { context.PSSetShaderResources(0, Some(&[srv])) };
                bound_tex = tex;
            }
            unsafe { context.DrawIndexed(cmd.idx_count, cmd.idx_offset, 0) };
            if !is_blur {
                blur_stale = true;
            }
        }
    }
}

pub fn create_srv_from_rgba(pixels: &[u8], w: i32, h: i32) -> Option<ID3D11ShaderResourceView> {
    if w <= 0 || h <= 0 || pixels.len() < (w * h * 4) as usize {
        return None;
    }
    let st = state_opt()?;
    let device = st.device.clone()?;
    let td = D3D11_TEXTURE2D_DESC {
        Width: w as u32,
        Height: h as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr() as *const c_void,
        SysMemPitch: (w * 4) as u32,
        SysMemSlicePitch: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&td, Some(&init), Some(&mut tex)) }.ok()?;
    let mut srv = None;
    unsafe { device.CreateShaderResourceView(tex.as_ref()?, None, Some(&mut srv)) }.ok()?;
    srv
}

pub struct SvgTexture {
    pub srv: ID3D11ShaderResourceView,
    pub width: u32,
    pub height: u32,
}

pub fn load_svg(data: &[u8], scale: f32) -> Option<SvgTexture> {
    if !state_opt().is_some() {
        return None;
    }
    if !(scale > 0.0) {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_str(text, &opt).ok()?;
    let size = tree.size();
    let w = (size.width() * scale).round().max(1.0) as u32;
    let h = (size.height() * scale).round().max(1.0) as u32;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let srv = create_srv_from_rgba(pixmap.data(), w as i32, h as i32);
    srv.map(|srv| SvgTexture {
        srv,
        width: w,
        height: h,
    })
}

pub fn load_font(
    data: &[u8],
    size_px: f32,
    atlas_w: i32,
    atlas_h: i32,
) -> *mut Font {
    let Some(st) = state_opt() else {
        return std::ptr::null_mut();
    };
    let Some(device) = st.device.clone() else {
        return std::ptr::null_mut();
    };
    if data.is_empty() || !(size_px > 0.0) || atlas_w <= 0 || atlas_h <= 0 {
        return std::ptr::null_mut();
    }
    let font_vec = match ab_glyph::FontVec::try_from_vec(data.to_vec()) {
        Ok(font) => font,
        Err(_) => return std::ptr::null_mut(),
    };
    let height_unscaled = font_vec.height_unscaled();
    if !(height_unscaled > 0.0) {
        return std::ptr::null_mut();
    }
    let scale = size_px / height_unscaled;
    let ascent = font_vec.ascent_unscaled() * scale;
    let descent = font_vec.descent_unscaled() * scale;
    let line_gap = font_vec.line_gap_unscaled() * scale;
    let line_height = ascent - descent + line_gap;
    let atlas_bitmap = vec![0u8; (atlas_w * atlas_h * 4) as usize];
    let td = D3D11_TEXTURE2D_DESC {
        Width: atlas_w as u32,
        Height: atlas_h as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: atlas_bitmap.as_ptr() as *const c_void,
        SysMemPitch: (atlas_w * 4) as u32,
        SysMemSlicePitch: 0,
    };
    let mut atlas_tex = None;
    if unsafe { device.CreateTexture2D(&td, Some(&init), Some(&mut atlas_tex)) }.is_err() {
        return std::ptr::null_mut();
    }
    let mut atlas_srv = None;
    if unsafe {
        device.CreateShaderResourceView(atlas_tex.as_ref().unwrap(), None, Some(&mut atlas_srv))
    }
    .is_err()
    {
        return std::ptr::null_mut();
    }
    let mut font = Box::new(Font {
        font: font_vec,
        scale,
        atlas_tex: atlas_tex.unwrap(),
        atlas_srv: atlas_srv.unwrap(),
        atlas_w,
        atlas_h,
        size: size_px,
        ascent,
        descent,
        line_height,
        glyphs: HashMap::new(),
        missing: Glyph::default(),
        pen_x: 1,
        pen_y: 1,
        row_h: 0,
        atlas_bitmap,
        atlas_dirty: false,
    });
    for cp in 32..128u32 {
        font.rasterize(cp);
    }
    let ptr: *mut Font = &mut *font;
    st.fonts.push(font);
    if st.primary_font.is_null() {
        st.primary_font = ptr;
        st.font_stack.push(ptr);
    }
    ptr
}

pub fn set_primary_font(f: *mut Font) {
    if let Some(st) = state_opt() {
        if !f.is_null() {
            st.primary_font = f;
            if st.font_stack.is_empty() {
                st.font_stack.push(f);
            } else if let Some(last) = st.font_stack.last_mut() {
                *last = f;
            }
        }
    }
}

pub fn push_font(f: *mut Font) {
    if let Some(st) = state_opt() {
        let chosen = if f.is_null() { st.primary_font } else { f };
        st.font_stack.push(chosen);
    }
}

pub fn pop_font() {
    if let Some(st) = state_opt() {
        if st.font_stack.len() > 1 {
            st.font_stack.pop();
        }
    }
}

pub fn current_font() -> *mut Font {
    state_opt()
        .map(|st| {
            st.font_stack
                .last()
                .copied()
                .unwrap_or(st.primary_font)
        })
        .unwrap_or(std::ptr::null_mut())
}

pub fn primary_font() -> *mut Font {
    state_opt().map(|st| st.primary_font).unwrap_or(std::ptr::null_mut())
}

pub fn viewport_size() -> (i32, i32) {
    let Some(st) = state_opt() else {
        return (0, 0);
    };
    let Some(context) = st.context.clone() else {
        return (0, 0);
    };
    let mut vp = D3D11_VIEWPORT::default();
    let mut count = 1u32;
    unsafe { context.RSGetViewports(&mut count, Some(&mut vp)) };
    if count > 0 && vp.Width > 0.0 {
        (vp.Width as i32, vp.Height as i32)
    } else {
        (0, 0)
    }
}

pub fn measure_text_font(text: &str, font: *mut Font) -> (f32, f32) {
    let f = if font.is_null() { current_font() } else { font };
    if f.is_null() {
        return (0.0, 0.0);
    }
    let (line_height, _ascent) = {
        let ff = unsafe { &*f };
        (ff.line_height, ff.ascent)
    };
    let mut w = 0.0f32;
    let mut h = 0.0f32;
    let mut line_w = 0.0f32;
    let bytes = text.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let cp = decode_utf8(bytes, &mut index);
        if cp == b'\n' as u32 {
            w = w.max(line_w);
            h += line_height;
            line_w = 0.0;
            continue;
        }
        if cp < 32 {
            continue;
        }
        let (_, gl) = resolve_glyph(f, cp);
        line_w += gl.advance;
    }
    w = w.max(line_w);
    if line_w > 0.0 || h == 0.0 {
        h += line_height;
    }
    (w.ceil(), h)
}

pub fn measure_text(text: &str) -> (f32, f32) {
    measure_text_font(text, std::ptr::null_mut())
}

pub fn delta_time() -> f32 {
    state_opt().map(|st| st.dt).unwrap_or(0.0)
}

pub fn framerate() -> f32 {
    state_opt().map(|st| st.fps).unwrap_or(0.0)
}

pub fn device() -> Option<ID3D11Device> {
    state_opt().and_then(|st| st.device.clone())
}

pub fn shutdown() {
    if let Some(st) = state_opt() {
        for _font in st.fonts.drain(..) {
            // Fonts own their data; dropping releases it.
        }
        st.font_stack.clear();
        st.primary_font = std::ptr::null_mut();
        st.blur_chain.clear();
        st.blur_cached_w = 0;
        st.blur_cached_h = 0;
        st.vb = None;
        st.ib = None;
        st.cb = None;
        st.vs = None;
        st.ps = None;
        st.layout = None;
        st.rasterizer = None;
        st.blend = None;
        st.depth = None;
        st.sampler = None;
        st.white_tex = None;
        st.white_srv = None;
        st.blur_scene_tex = None;
        st.blur_scene_srv = None;
        st.blur_vs = None;
        st.blur_downsample_ps = None;
        st.blur_upsample_ps = None;
        st.blur_cb = None;
        st.blur_blend = None;
        st.blur_rasterizer = None;
        st.device = None;
        st.context = None;
    }
}
