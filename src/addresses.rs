use std::ffi::c_void;
use std::sync::OnceLock;

use crate::logging::console;
use crate::memory;
use crate::signatures;

pub mod modules {
    use super::*;

    #[derive(Clone, Copy, Default)]
    pub struct Modules {
        pub client: usize,
        pub engine2: usize,
        pub server: usize,
        pub scene_system: usize,
        pub material_system2: usize,
        pub render_system_dx11: usize,
        pub panorama: usize,
        pub game_overlay_renderer: usize,
        pub schema_system: usize,
        pub input_system: usize,
        pub sound_system: usize,
        pub tier0: usize,
        pub particles: usize,
        pub resource_system: usize,
        pub localize: usize,
        pub mesh_system: usize,
        pub file_system_stdio: usize,
        pub vphysics2: usize,
    }

    static MODULES: OnceLock<Modules> = OnceLock::new();

    pub fn get() -> &'static Modules {
        MODULES.get_or_init(Modules::default)
    }

    pub fn initialize() -> bool {
        if MODULES.get().is_some() {
            return true;
        }
        let value = Modules {
            client: memory::get_module_base("client.dll"),
            engine2: memory::get_module_base("engine2.dll"),
            server: memory::get_module_base("server.dll"),
            scene_system: memory::get_module_base("scenesystem.dll"),
            material_system2: memory::get_module_base("materialsystem2.dll"),
            render_system_dx11: memory::get_module_base("rendersystemdx11.dll"),
            panorama: memory::get_module_base("panorama.dll"),
            game_overlay_renderer: memory::get_module_base("gameoverlayrenderer64.dll"),
            schema_system: memory::get_module_base("schemasystem.dll"),
            input_system: memory::get_module_base("inputsystem.dll"),
            sound_system: memory::get_module_base("soundsystem.dll"),
            tier0: memory::get_module_base("tier0.dll"),
            particles: memory::get_module_base("particles.dll"),
            resource_system: memory::get_module_base("resourcesystem.dll"),
            localize: memory::get_module_base("localize.dll"),
            mesh_system: memory::get_module_base("meshsystem.dll"),
            file_system_stdio: memory::get_module_base("filesystem_stdio.dll"),
            vphysics2: memory::get_module_base("vphysics2.dll"),
        };
        for (name, address) in [
            ("client", value.client),
            ("engine2", value.engine2),
            ("server", value.server),
            ("scene_system", value.scene_system),
            ("material_system2", value.material_system2),
            ("render_system_dx11", value.render_system_dx11),
            ("panorama", value.panorama),
            ("game_overlay", value.game_overlay_renderer),
            ("schema_system", value.schema_system),
            ("input_system", value.input_system),
            ("sound_system", value.sound_system),
            ("tier0", value.tier0),
            ("particles", value.particles),
            ("resource_system", value.resource_system),
            ("localize", value.localize),
            ("mesh_system", value.mesh_system),
            ("file_system_stdio", value.file_system_stdio),
            ("vphysics2", value.vphysics2),
        ] {
            console::print(format_args!("[modules] {name:<19} {address:#x}"));
        }
        let complete = value.client != 0
            && value.engine2 != 0
            && value.server != 0
            && value.scene_system != 0
            && value.material_system2 != 0
            && value.render_system_dx11 != 0
            && value.panorama != 0
            && value.schema_system != 0
            && value.input_system != 0
            && value.sound_system != 0
            && value.tier0 != 0
            && value.particles != 0
            && value.resource_system != 0
            && value.localize != 0
            && value.mesh_system != 0
            && value.file_system_stdio != 0
            && value.vphysics2 != 0;
        let _ = MODULES.set(value);
        complete
    }
}

pub mod globals {
    use super::*;

    #[derive(Clone, Copy, Default)]
    pub struct Globals {
        pub source2client: usize,
        pub panorama: usize,
        pub source2engine_to_client: usize,
        pub scene_system: usize,
        pub material_system: usize,
        pub schema_system: usize,
        pub input_system: usize,
        pub particle_system_mgr: usize,
        pub cvar: usize,
        pub source2client_prediction: usize,
        pub network_client_service: usize,
        pub resource_system: usize,
        pub localize: usize,
        pub mesh_system: usize,
        pub file_system: usize,
        pub csgo_input: usize,
        pub entity_list: usize,
        pub local_player_controller: usize,
        pub global_vars: usize,
        pub view_matrix: usize,
        pub game_rules: usize,
        pub light_data_queue: usize,
        pub particle_manager: usize,
        pub game_event_manager: usize,
        pub game_trace_manager: usize,
        pub render_game_system_storage: usize,
        pub mem_alloc: usize,
        pub material_manager: usize,
        pub game_entity_system: usize,
        pub weapon_recoil_data: usize,
        pub hud: usize,
        pub prediction_seed: usize,
        pub simulation_player: usize,
        pub prediction_player: usize,
        pub planted_c4: usize,
        pub item_system: usize,
        pub frame_input_ring_idx: usize,
        pub frame_input_ring_base: usize,
        pub prediction_state: usize,
    }

    static GLOBALS: OnceLock<Globals> = OnceLock::new();

    pub fn get() -> &'static Globals {
        GLOBALS.get_or_init(Globals::default)
    }

    pub fn cvar() -> Option<&'static crate::interfaces::EngineCvar> {
        let address = get().cvar;
        if address == 0 {
            return None;
        }
        Some(unsafe { &*(address as *const crate::interfaces::EngineCvar) })
    }

    fn pattern(name: &str) -> usize {
        let address = signatures::resolve(name);
        if address == 0 {
            console::print(format_args!("[error] unknown signature | {name}"));
        }
        address
    }

    pub fn initialize() -> bool {
        if GLOBALS.get().is_some() {
            return true;
        }
        let value = Globals {
            source2client: memory::get_module_interface("Source2Client002"),
            panorama: memory::get_module_interface("PanoramaUIEngine001"),
            source2engine_to_client: memory::get_module_interface("Source2EngineToClient001"),
            scene_system: memory::get_module_interface("SceneSystem_002"),
            material_system: memory::get_module_interface("VMaterialSystem2_001"),
            schema_system: memory::get_module_interface("SchemaSystem_001"),
            input_system: memory::get_module_interface("InputSystemVersion001"),
            particle_system_mgr: memory::get_module_interface("ParticleSystemMgr003"),
            cvar: memory::get_module_interface("VEngineCvar007"),
            source2client_prediction: memory::get_module_interface("Source2ClientPrediction001"),
            network_client_service: memory::get_module_interface("NetworkClientService_001"),
            resource_system: memory::get_module_interface("ResourceSystem013"),
            localize: memory::get_module_interface("Localize_001"),
            mesh_system: memory::get_module_interface("MeshSystem001"),
            file_system: memory::get_module_interface("VFileSystem017"),
            csgo_input: pattern("csgo_input"),
            entity_list: pattern("entity_list"),
            local_player_controller: pattern("local_player_controller"),
            global_vars: pattern("global_vars"),
            view_matrix: pattern("view_matrix"),
            game_rules: pattern("game_rules"),
            light_data_queue: pattern("light_data_queue"),
            particle_manager: pattern("particle_manager"),
            game_event_manager: pattern("game_event_manager"),
            game_trace_manager: pattern("game_trace_manager"),
            render_game_system_storage: pattern("render_game_system_storage"),
            material_manager: pattern("material_manager"),
            game_entity_system: pattern("game_entity_system"),
            weapon_recoil_data: pattern("weapon_recoil_data"),
            hud: pattern("hud"),
            prediction_seed: pattern("prediction_seed"),
            simulation_player: pattern("simulation_player"),
            prediction_player: pattern("prediction_player"),
            planted_c4: pattern("planted_c4"),
            item_system: pattern("item_system"),
            frame_input_ring_idx: pattern("frame_input_ring_idx"),
            frame_input_ring_base: pattern("frame_input_ring_base"),
            prediction_state: pattern("prediction_state"),
            mem_alloc: 0,
        };
        let mut value = value;
        let export = memory::get_module_export("tier0.dll:g_pMemAlloc");
        if export != 0 {
            value.mem_alloc = memory::read::<usize>(export);
        }
        let required = [
            ("csgo_input", value.csgo_input),
            ("entity_list", value.entity_list),
            ("local_player_controller", value.local_player_controller),
            ("global_vars", value.global_vars),
            ("view_matrix", value.view_matrix),
            ("game_rules", value.game_rules),
            ("light_data_queue", value.light_data_queue),
            ("particle_manager", value.particle_manager),
            ("game_event_manager", value.game_event_manager),
            ("game_trace_manager", value.game_trace_manager),
            ("render_game_system_storage", value.render_game_system_storage),
            ("mem_alloc", value.mem_alloc),
            ("material_manager", value.material_manager),
            ("game_entity_system", value.game_entity_system),
            ("weapon_recoil_data", value.weapon_recoil_data),
            ("hud", value.hud),
            ("prediction_seed", value.prediction_seed),
            ("simulation_player", value.simulation_player),
            ("prediction_player", value.prediction_player),
            ("planted_c4", value.planted_c4),
            ("item_system", value.item_system),
            ("network_client_service", value.network_client_service),
            ("frame_input_ring_idx", value.frame_input_ring_idx),
            ("frame_input_ring_base", value.frame_input_ring_base),
            ("prediction_state", value.prediction_state),
        ];
        let mut initialized = true;
        for (name, address) in required {
            if address == 0 {
                console::print(format_args!("[error] global address not initialized | {name}"));
                initialized = false;
            }
        }
        let _ = GLOBALS.set(value);
        initialized
    }
}

pub mod functions {
    use super::*;

    const PRESENT_INDEX: usize = 8;
    const RESIZE_BUFFERS_INDEX: usize = 13;

    #[derive(Clone, Copy, Default)]
    pub struct Functions {
        pub present: usize,
        pub resize_buffers: usize,
    }

    static FUNCTIONS: OnceLock<Functions> = OnceLock::new();

    pub fn get() -> &'static Functions {
        FUNCTIONS.get_or_init(Functions::default)
    }

    pub fn initialize() -> bool {
        if FUNCTIONS.get().is_some() {
            return true;
        }
        let value = acquire_swap_chain_functions().unwrap_or_default();
        let ok = value.present != 0 && value.resize_buffers != 0;
        let _ = FUNCTIONS.set(value);
        ok
    }

    #[repr(C)]
    struct DxgiModeDesc {
        width: u32,
        height: u32,
        refresh_numerator: u32,
        refresh_denominator: u32,
        format: u32,
        scanline_ordering: u32,
        scaling: u32,
    }

    #[repr(C)]
    struct DxgiSampleDesc {
        count: u32,
        quality: u32,
    }

    #[repr(C)]
    struct DxgiSwapChainDesc {
        buffer_desc: DxgiModeDesc,
        sample_desc: DxgiSampleDesc,
        buffer_usage: u32,
        buffer_count: u32,
        output_window: *mut c_void,
        windowed: i32,
        swap_effect: u32,
        flags: u32,
    }

    #[link(name = "d3d11")]
    extern "system" {
        #[allow(clippy::too_many_arguments)]
        fn D3D11CreateDeviceAndSwapChain(
            adapter: *mut c_void,
            driver_type: u32,
            software: usize,
            flags: u32,
            feature_levels: *const u32,
            feature_level_count: u32,
            sdk_version: u32,
            swap_chain_desc: *const DxgiSwapChainDesc,
            swap_chain: *mut *mut c_void,
            device: *mut *mut c_void,
            feature_level: *mut u32,
            context: *mut *mut c_void,
        ) -> i32;
    }

    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;

    fn release(object: *mut c_void) {
        if object.is_null() {
            return;
        }
        let vtable = unsafe { *(object as *const *const usize) };
        if vtable.is_null() {
            return;
        }
        let release_fn = unsafe { *vtable.add(2) };
        if release_fn == 0 {
            return;
        }
        let release_fn: ReleaseFn = unsafe { memory::as_fn(release_fn) };
        unsafe { release_fn(object) };
    }

    fn acquire_swap_chain_functions() -> Option<Functions> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExA, DefWindowProcA, DestroyWindow, RegisterClassExA, UnregisterClassA,
            WNDCLASSEXA, WS_OVERLAPPEDWINDOW,
        };

        const D3D_FEATURE_LEVEL_11_0: u32 = 0xb000;
        const D3D_FEATURE_LEVEL_10_0: u32 = 0xa000;
        const D3D_DRIVER_TYPE_HARDWARE: u32 = 1;
        const D3D11_SDK_VERSION: u32 = 7;
        const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
        const DXGI_USAGE_RENDER_TARGET_OUTPUT: u32 = 0x20;
        const DXGI_SWAP_EFFECT_DISCARD: u32 = 0;

        let class_name = b"calocity_dummy_window\0";
        let mut window_class = unsafe { std::mem::zeroed::<WNDCLASSEXA>() };
        window_class.cbSize = std::mem::size_of::<WNDCLASSEXA>() as u32;
        window_class.lpfnWndProc = Some(DefWindowProcA);
        window_class.hInstance = unsafe { GetModuleHandleA(std::ptr::null()) };
        window_class.lpszClassName = class_name.as_ptr();
        if unsafe { RegisterClassExA(&window_class) } == 0 {
            console::print(format_args!(
                "[error] failed to register dummy D3D11 window | {}",
                std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
            ));
            return None;
        }
        let window = unsafe {
            CreateWindowExA(
                0,
                class_name.as_ptr(),
                b"\0".as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                64,
                64,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                window_class.hInstance,
                std::ptr::null(),
            )
        };
        if window.is_null() {
            console::print(format_args!(
                "[error] failed to create dummy D3D11 window | {}",
                std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
            ));
            unsafe { UnregisterClassA(class_name.as_ptr(), window_class.hInstance) };
            return None;
        }
        let desc = DxgiSwapChainDesc {
            buffer_desc: DxgiModeDesc {
                width: 64,
                height: 64,
                refresh_numerator: 0,
                refresh_denominator: 0,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                scanline_ordering: 0,
                scaling: 0,
            },
            sample_desc: DxgiSampleDesc {
                count: 1,
                quality: 0,
            },
            buffer_usage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            buffer_count: 1,
            output_window: window,
            windowed: 1,
            swap_effect: DXGI_SWAP_EFFECT_DISCARD,
            flags: 0,
        };
        let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
        let mut swap_chain: *mut c_void = std::ptr::null_mut();
        let mut device: *mut c_void = std::ptr::null_mut();
        let mut context: *mut c_void = std::ptr::null_mut();
        let result = unsafe {
            D3D11CreateDeviceAndSwapChain(
                std::ptr::null_mut(),
                D3D_DRIVER_TYPE_HARDWARE,
                0,
                0,
                levels.as_ptr(),
                levels.len() as u32,
                D3D11_SDK_VERSION,
                &desc,
                &mut swap_chain,
                &mut device,
                std::ptr::null_mut(),
                &mut context,
            )
        };
        let mut out = Functions::default();
        if result >= 0 && !swap_chain.is_null() {
            let vtable = unsafe { *(swap_chain as *const *const usize) };
            out.present = unsafe { *vtable.add(PRESENT_INDEX) };
            out.resize_buffers = unsafe { *vtable.add(RESIZE_BUFFERS_INDEX) };
        } else {
            console::print(format_args!(
                "[error] failed to create dummy D3D11 swap chain | {result:#x}"
            ));
        }
        release(context);
        release(device);
        release(swap_chain);
        unsafe {
            DestroyWindow(window);
            UnregisterClassA(class_name.as_ptr(), window_class.hInstance);
        }
        Some(out)
    }
}
