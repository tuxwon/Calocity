#include <utilities/memory/memory.hpp>
#include <utilities/addresses/addresses.hpp>
#include <utilities/diag.hpp>
#include <utilities/hooking/hooking.hpp>
#include <utilities/logging/logging.hpp>
#include <utilities/security/security.hpp>
#include <core/rendering/rendering.hpp>
#include <core/systems/systems.hpp>
#include <core/features/features.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/input_camera.hpp>
#include <core/features/combat/double_tap.hpp>
#include <intrin.h>
#include "../hooks.hpp"
namespace hooks {
	namespace {
		struct move_packet_scope {
			bool active{}, serialized{};
			int first{}, last{};
		};
		thread_local move_packet_scope current_packet{};
	}
	bool cheat::initialize () {
		if (!hooking::manager::create ({
			{ &m_present, &present, xs ("present"), addresses::functions::present },
			{ &m_resize_buffers, &resize_buffers, xs ("resize_buffers"), addresses::functions::resize_buffers }
			})) {
			return false;
		}
		// Hook the interface wrapper, leaving the manager lookup's scan site intact.
		const auto client_vtable = addresses::globals::source2client ?
			memory::safe_read<std::uintptr_t>( addresses::globals::source2client ).value_or( 0 ) : 0;
		auto sequence_query = client_vtable ? memory::safe_read<std::uintptr_t>( client_vtable + 18 * sizeof( std::uintptr_t ) ).value_or( 0 ) : 0;
		const auto sequence_body = PATTERN( patterns::usercmd_sequence );
		const auto tail_opcode = sequence_query ? memory::safe_read<std::uint8_t>( sequence_query + 0x1C ) : std::nullopt;
		const auto tail_offset = sequence_query ? memory::safe_read<std::int32_t>( sequence_query + 0x1D ) : std::nullopt;
		if ( !sequence_body || !tail_opcode || *tail_opcode != 0xE9 || !tail_offset ||
			sequence_query + 0x21 + *tail_offset != sequence_body ) sequence_query = 0;
		const hooking::manager::entry feature_hooks[] {
			{ &m_cmd_interpreter, &cmd_interpreter, xs ("cmd_interpreter"), PATTERN (patterns::cmd_interpreter) },
			{ &m_frame_stage_notify, &frame_stage_notify, xs ("frame_stage_notify"), PATTERN (patterns::frame_stage_notify) },
			{ &m_create_move, &create_move, xs ("create_move"), PATTERN (patterns::create_move) },
			{ &m_send_move, &send_move, xs ("send_move"), PATTERN (patterns::send_move) },
			{ &m_usercmd_sequence, &usercmd_sequence, xs ("usercmd_sequence"), sequence_query },
			{ &m_build_move_packet, &build_move_packet, xs ("build_move_packet"), PATTERN (patterns::build_move_packet) },
			{ &m_serialize_move_packet, &serialize_move_packet, xs ("serialize_move_packet"), PATTERN (patterns::serialize_move_packet) },
			{ &m_run_prediction_command, &run_prediction_command, xs ("run_prediction_command"), PATTERN (patterns::run_prediction_command) },
			{ &m_record_landing, &record_landing, xs ("record_landing"), PATTERN (patterns::movement_record_landing) },
			{ &m_set_ground_entity, &set_ground_entity, xs ("set_ground_entity"), PATTERN (patterns::movement_set_ground) },
			{ &m_add_entity, &add_entity, xs ("add_entity"), PATTERN (patterns::add_entity) },
			{ &m_remove_entity, &remove_entity, xs ("remove_entity"), PATTERN (patterns::remove_entity) },
			{ &m_render_view, &render_view, xs ("render_view"), PATTERN (patterns::render_view) },
			{ &m_calc_viewmodel_view, &calc_viewmodel_view, xs ("calc_viewmodel_view"), PATTERN (patterns::calc_viewmodel_view) },
			{ &m_draw_skybox_array, &draw_skybox_array, xs ("draw_skybox_array"), PATTERN (patterns::draw_skybox_array) },
			{ &m_light_scene_object, &light_scene_object, xs ("light_scene_object"), PATTERN (patterns::light_scene_object) },
			{ &m_draw_scene_object_array, &draw_scene_object_array, xs ("draw_scene_object_array"), PATTERN (patterns::draw_scene_object_array) },
			{ &m_draw_scene_object, &draw_scene_object, xs ("draw_scene_object"), PATTERN (patterns::draw_scene_object) },
			{ &m_is_glowing, &is_glowing, xs ("is_glowing"), PATTERN (patterns::is_glowing) },
			{ &m_get_glow_color, &get_glow_color, xs ("get_glow_color"), PATTERN (patterns::get_glow_color) },
			{ &m_generate_primitives, &generate_primitives, xs ("generate_primitives"), PATTERN (patterns::generate_primitives) },
			{ &m_parse_report_hit, &parse_report_hit, xs ("parse_report_hit"), PATTERN (patterns::parse_report_hit) },
			{ &m_setup_fog, &setup_fog, xs ("setup_fog"), PATTERN (patterns::setup_fog) },
			{ &m_set_shader_param, &set_shader_param, xs ("set_shader_param"), PATTERN (patterns::set_shader_param) },
			{ &m_set_postprocess_vec, &set_postprocess_vec, xs ("set_postprocess_vec"), PATTERN (patterns::set_postprocess_vec) },
			{ &m_override_view, &override_view, xs ("override_view"), PATTERN (patterns::override_view) },
			{ &m_update_fov_sensitivity, &update_fov_sensitivity, xs ("update_fov_sensitivity"), PATTERN (patterns::update_fov_sensitivity) },
			{ &m_render_scope, &render_scope, xs ("render_scope"), PATTERN (patterns::render_scope) },
			{ &m_render_crosshair, &render_crosshair, xs ("render_crosshair"), PATTERN (patterns::render_crosshair) },
			{ &m_prepare_scene_material, &prepare_scene_material, xs ("prepare_scene_material"), PATTERN (patterns::prepare_scene_material) },
			{ &m_post_network_data_received, &post_network_data_received, xs ("post_network_data_received"), PATTERN (patterns::post_network_data_received) },
			{ &m_draw_overhead, &draw_overhead, xs ("draw_overhead"), PATTERN (patterns::draw_overhead) },
			{ &m_draw_legs, &draw_legs, xs ("draw_legs"), PATTERN (patterns::draw_legs) },
			{ &m_get_transforms_for_hitbox_list, &get_transforms_for_hitbox_list, xs ("get_transforms_for_hitbox_list"), PATTERN (patterns::get_transforms_for_hitbox_list) },
			{ &m_sort_primitives, &sort_primitives, xs ("sort_primitives"), PATTERN (patterns::sort_primitives) },
			{ &m_get_interpolated_shoot_position, &get_interpolated_shoot_position, xs ("get_interpolated_shoot_position"), PATTERN (patterns::get_interpolated_shoot_position) },
			{ &m_level_initialization, &level_initialization, xs ("level_initialization"), PATTERN (patterns::level_initialization) },
			{ &m_level_shutdown, &level_shutdown, xs ("level_shutdown"), PATTERN (patterns::level_shutdown) },
			{ &m_read_frame_input, &read_frame_input, xs ("read_frame_input"), PATTERN (patterns::read_frame_input) },
			{ &m_process_input_event, &process_input_event, xs ("process_input_event"), PATTERN (patterns::process_input_event) },
			{ &m_render_decals, &render_decals, xs ("render_decals"), PATTERN (patterns::render_decals) },
			{ &m_render_smoke, &render_smoke, xs ("render_smoke"), PATTERN (patterns::render_smoke) },
			{ &m_draw_flash_effect, &draw_flash_effect, xs ("draw_flash_effect"), PATTERN (patterns::draw_flash_effect) },
			{ &m_set_info, &set_info, xs ("set_info"), PATTERN (patterns::set_info) }
		};
		auto unavailable_hooks = 0u;
		for (const auto& entry : feature_hooks) {
			if (!hooking::manager::create ({ entry })) {
				++unavailable_hooks;
				logging::console::print (xs ("skipping unavailable hook: {}"), entry.name);
			}
		}
		if (unavailable_hooks) {
			logging::console::print (
				xs ("feature hooks initialized with {} unavailable"),
				unavailable_hooks);
		}
		const auto store = PATTERN( patterns::move_packet_range_store );
		if ( store ) {
			const auto first_offset = memory::safe_read<std::uint32_t>( store + 3 ).value_or( 0 );
			const auto last_offset = memory::safe_read<std::uint32_t>( store + 10 ).value_or( 0 );
			if ( first_offset >= 0x100 && first_offset < 0x400000 && last_offset == first_offset + 4 ) m_packet_range_offset = first_offset;
		}
		const auto ack_store = PATTERN( patterns::acknowledged_command_store );
		if ( ack_store ) {
			const auto offset = memory::safe_read<std::uint32_t>( ack_store + 5 ).value_or( 0 );
			const auto substitute_offset = memory::safe_read<std::uint32_t>( ack_store + 13 ).value_or( 0 );
			if ( offset >= 0x100 && offset < 0x400000 && substitute_offset == offset + 4 ) m_packet_ack_offset = offset;
		}
		features::combat::g_double_tap.set_available( m_usercmd_sequence.is_enabled( ) && m_build_move_packet.is_enabled( ) &&
			m_serialize_move_packet.is_enabled( ) && m_run_prediction_command.is_enabled( ) && m_frame_stage_notify.is_enabled( ) && m_packet_ack_offset &&
			m_packet_range_offset && PATTERN( patterns::move_packet_sequence_return ) && PATTERN( patterns::prediction_weapon_time ) );
		return true;
	}
	void cheat::shutdown( )
	{
		m_wnd_proc.reset( );
		m_om_set_render_targets.reset( );
		m_present.reset( );
		m_resize_buffers.reset( );
		m_cmd_interpreter.reset( );
		m_frame_stage_notify.reset( );
		m_create_move.reset( );
		m_send_move.reset( );
		m_usercmd_sequence.reset( );
		m_build_move_packet.reset( );
		m_serialize_move_packet.reset( );
		m_run_prediction_command.reset( );
		features::combat::g_double_tap.set_available( false );
		m_record_landing.reset( );
		m_set_ground_entity.reset( );
		m_add_entity.reset( );
		m_remove_entity.reset( );
		m_render_view.reset( );
		m_calc_viewmodel_view.reset( );
		m_draw_skybox_array.reset( );
		m_light_scene_object.reset( );
		m_draw_scene_object_array.reset( );
		m_draw_scene_object.reset( );
		m_is_glowing.reset( );
		m_get_glow_color.reset( );
		m_generate_primitives.reset( );
		m_parse_report_hit.reset( );
		m_setup_fog.reset( );
		m_set_shader_param.reset( );
		m_set_postprocess_vec.reset( );
		m_override_view.reset( );
		m_update_fov_sensitivity.reset( );
		m_render_scope.reset( );
		m_render_crosshair.reset( );
		m_prepare_scene_material.reset( );
		m_post_network_data_received.reset( );
		m_draw_overhead.reset( );
		m_draw_legs.reset( );
		m_get_transforms_for_hitbox_list.reset( );
		m_sort_primitives.reset( );
		m_get_interpolated_shoot_position.reset( );
		m_level_initialization.reset( );
		m_read_frame_input.reset( );
		m_process_input_event.reset( );
		m_render_decals.reset( );
		m_render_smoke.reset( );
		m_render_smoke_map.reset( );
		m_render_smoke_unmap.reset( );
		m_draw_flash_effect.reset( );
		m_set_info.reset( );
	}
	HRESULT __fastcall cheat::present( IDXGISwapChain* thisptr, UINT sync_interval, UINT flags )
	{
		rendering::g_context.on_present( thisptr );
		if ( !m_wnd_proc.is_enabled( ) && rendering::g_context.get_window( ) )
		{
			if ( m_wnd_proc.create( reinterpret_cast< void* >( GetWindowLongPtrW( rendering::g_context.get_window( ), GWLP_WNDPROC ) ), &wnd_proc ) )
			{
				m_wnd_proc.enable( );
			}
		}
		if ( !m_om_set_render_targets.is_enabled( ) && rendering::g_context.is_initialized( ) )
		{
			const auto om_addr = memory::get_vfunc( reinterpret_cast< std::uintptr_t >( rendering::g_context.get_context( ) ), 33 );
			if ( m_om_set_render_targets.create( reinterpret_cast< void* >( om_addr ), &om_set_render_targets ) )
			{
				m_om_set_render_targets.enable( );
			}
		}
		return m_present.call<HRESULT>( thisptr, sync_interval, flags );
	}
	HRESULT __fastcall cheat::resize_buffers( IDXGISwapChain* thisptr, UINT buffer_count, UINT width, UINT height, DXGI_FORMAT new_format, UINT swap_chain_flags )
	{
		rendering::g_context.on_resize_buffers( );
		const auto result = m_resize_buffers.call<long>( thisptr, buffer_count, width, height, new_format, swap_chain_flags );
		if ( SUCCEEDED( result ) )
		{
			rendering::g_context.on_resize_buffers_post( thisptr );
		}
		return result;
	}
	LRESULT __stdcall cheat::wnd_proc( HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam )
	{
		if ( msg == WM_ACTIVATE && LOWORD( wparam ) != WA_INACTIVE && rendering::g_menu.is_open( ) && rendering::g_context.get_window( ) == hwnd )
		{
			if ( addresses::globals::input_system )
			{
				memory::call_vfunc<void>( addresses::globals::input_system, 76, false );
			}
			SetCursor( LoadCursor( nullptr, IDC_ARROW ) );
			rendering::g_menu.apply_saved_cursor( );
		}
		if ( msg == WM_KEYDOWN && !( lparam & ( 1 << 30 ) ) && static_cast< int >( wparam ) == settings::g_misc.menu_key )
		{
			rendering::g_menu.toggle( );
			return 0;
		}
		xui::wndproc( msg, wparam, lparam );
		if ( rendering::g_menu.is_open( ) )
		{
			switch ( msg )
			{
			case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_LBUTTONDBLCLK:
			case WM_RBUTTONDOWN: case WM_RBUTTONUP: case WM_RBUTTONDBLCLK:
			case WM_MBUTTONDOWN: case WM_MBUTTONUP: case WM_MBUTTONDBLCLK:
			case WM_MOUSEWHEEL: case WM_MOUSEHWHEEL:
			case WM_MOUSEMOVE:
				return 0;
			default:
				break;
			}
		}
		return m_wnd_proc.call<LRESULT>( hwnd, msg, wparam, lparam );
	}
	void __stdcall cheat::om_set_render_targets( ID3D11DeviceContext* ctx, UINT num_views, ID3D11RenderTargetView* const* rtvs, ID3D11DepthStencilView* dsv )
	{
		m_om_set_render_targets.call<void>( ctx, num_views, rtvs, dsv );
	}
	void __fastcall cheat::cmd_interpreter( std::uintptr_t render_thread, std::uintptr_t item, std::uint8_t flag )
	{
		m_cmd_interpreter.call<void>( render_thread, item, flag );
	}
	void __fastcall cheat::frame_stage_notify( std::uintptr_t thisptr, int stage )
	{
		if ( systems::g_entities.is_empty( ) )
		{
			systems::g_entities.force_update( );
		}
		systems::g_local.update( );
		if ( stage == 7 ) features::combat::g_double_tap.on_network_update( );
		if ( systems::g_local.get( ).is_valid( ) && systems::g_view.has_camera( ) )
		{
			if ( stage == 7 )
			{
				features::changer::g_agents.on_frame_stage_notify( );
				features::changer::g_gloves.on_frame_stage_notify( );
				features::world::g_scene.on_frame_stage_notify( );
				features::world::g_weather.on_frame_stage_notify( );
				features::misc::g_other.on_frame_stage_notify( );
				features::misc::g_impacts.on_frame_stage_notify( );
			}
		}
		{
			static auto was_active{ false };
			const auto is_active = settings::g_misc.m_removals.skybox_3d.value;
			if ( is_active != was_active )
			{
				CONVAR ("r_draw3dskybox")->m_value.i1 = is_active;
				was_active = is_active;
			}
		}
		if ( stage == 6 )
		{
			features::misc::g_dlight.on_frame_stage_notify( );
		}
		m_frame_stage_notify.call<void>( thisptr, stage );
		if ( stage == 12 )
		{
			systems::g_view.update_matrix( );
			systems::g_frame_data.update( );
		}
		if (systems::g_local.get ().is_valid () && systems::g_view.has_camera ()) {
			if (stage == 6) {
				{
					diag::exception_scope scope{ "skins: settled weapon refresh" };
					features::changer::g_guns.on_frame_stage_notify( );
					features::changer::g_knives.on_frame_stage_notify( );
				}
				features::combat::g_shared.lc( ).run( );
				features::misc::g_scoreboard_weapons.on_frame_stage_notify ();
				features::misc::g_other.do_kill_feed_preservation( );
			}
		}
	}
	void __fastcall cheat::create_move( std::uintptr_t thisptr, int slot, bool active )
	{
		const auto local = systems::g_local.get( );
		if ( !local.pawn || !local.controller )
		{
			features::combat::g_double_tap.reset( );
			return m_create_move.call<void>( thisptr, slot, active );
		}
		const auto cmd = systems::g_input.get_current_cmd( local.controller );
		if ( cmd && systems::g_input.is_subtick_overwrite( cmd ) )
		{
			systems::g_input.set_weapon_select( cmd, thisptr );
		}
		m_create_move.call<void>( thisptr, slot, active );
		{
			features::combat::g_shared.invalidate_if_needed( );
			features::combat::g_legit.invalidate_if_needed( );
			features::combat::g_misc.quickpeek( ).reset_if_needed( );
		}
		if ( !local.is_alive || !systems::g_view.has_camera( ) )
		{
			features::combat::g_double_tap.reset( );
			return;
		}
		const auto movement_services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pMovementServices"_hash ) );
		if ( !movement_services )
		{
			return;
		}
		const auto last_cmd_processed = memory::read<std::uint32_t>( movement_services + SCHEMA( "CPlayer_MovementServices", "m_nLastCommandNumberProcessed"_hash ) );
		if ( !last_cmd_processed )
		{
			return;
		}
		systems::g_input.update( );
		{
			const auto current_cmd = systems::g_input.get( );
			if ( !current_cmd || !current_cmd->csgo_user_cmd.has_base( ) )
			{
				return;
			}
			diag::exception_scope exception_scope{ "create_move: desubtick" };
			// Keep player intent before anti-aim rotates movement/buttons into
			// command space; those generated directions are not new key presses.
			const auto movement_input_buttons = current_cmd->buttons.value;
			systems::g_input.desubtick( current_cmd );
			systems::g_prediction.capture_prestate( local.pawn, movement_services );
			diag::set_exception_phase( "create_move: update pending prediction" );
			systems::g_prediction.prepare_command( current_cmd, local );
			features::combat::g_rage.begin_command( );
			{
				diag::set_exception_phase( "create_move: shared update" );
				features::movement::g_airstrafe.store_angles( );
				features::combat::g_shared.update( );
				diag::set_exception_phase( "create_move: combat misc" );
				features::combat::g_misc.antiaim( ).on_create_move( current_cmd );
			}
			{
				diag::set_exception_phase( "create_move: pre-combat movement" );
				features::movement::g_slowwalk.on_create_move( current_cmd );
				features::movement::g_edgebug.on_create_move( current_cmd );
				features::movement::g_edgejump.on_create_move( current_cmd );
				features::movement::g_edgestop.on_create_move( current_cmd );
				features::movement::g_jumpbug.on_create_move( current_cmd );
				features::movement::g_bhop.before_prediction( current_cmd );
				features::movement::g_fastladder.on_create_move( current_cmd );
				features::combat::g_rage.prepare_air_stop( current_cmd );
				if (features::combat::g_rage.air_stop_this_command())
					features::combat::g_misc.autostop().on_create_move( current_cmd );
				diag::set_exception_phase( "create_move: pre-prediction strafe" );
				features::movement::g_subtick_strafer.on_create_move( current_cmd, movement_input_buttons );
				diag::set_exception_phase( "create_move: predict edited command" );
				if ( systems::g_prediction.start_command( current_cmd, local ) )
				{
					features::combat::g_shared.update( );
					features::movement::g_jumpbug.on_create_move( current_cmd );
				}
				features::movement::g_bhop.on_create_move( current_cmd );
				{
					diag::set_exception_phase( "create_move: rage" );
					features::combat::g_rage.on_create_move( current_cmd );
					diag::set_exception_phase( "create_move: legit" );
					features::combat::g_legit.on_create_move( current_cmd );
				}
				diag::set_exception_phase( "create_move: post-combat movement" );
				features::combat::g_misc.duckpeek( ).on_create_move( current_cmd );
				features::movement::g_test_strafer.on_create_move( current_cmd );
				features::movement::g_airstrafe.on_create_move( current_cmd );
				features::misc::g_projectile_trajectory.on_create_move( current_cmd );
			}
			if (!features::combat::g_rage.air_stop_this_command())
				features::combat::g_misc.autostop( ).on_create_move( current_cmd );
			diag::set_exception_phase( "create_move: quickpeek" );
			features::combat::g_misc.quickpeek( ).on_create_move( current_cmd );
		}
		diag::set_exception_phase( "create_move: finish prediction" );
		const auto predicted = systems::g_prediction.command_active( );
		systems::g_prediction.end_command( );
		diag::exception_scope exception_scope{ "create_move: input apply" };
		const auto& antiaim = features::combat::g_misc.antiaim( );
		const auto suppress_alignment = antiaim.is_rotating_command( )
			&& !features::combat::g_rage.should_stop( );
		systems::g_input.apply( suppress_alignment );
		diag::set_exception_phase( "create_move: double tap" );
		features::combat::g_double_tap.finish_command( systems::g_input.get( ), predicted );
	}
	int __fastcall cheat::usercmd_sequence( std::uintptr_t client_interface, int slot )
	{
		const auto actual = m_usercmd_sequence.call<int>( client_interface, slot );
		if ( slot != 0 || !current_packet.active || reinterpret_cast<std::uintptr_t>( _ReturnAddress( ) ) != PATTERN( patterns::move_packet_sequence_return ) ) return actual;
		return features::combat::g_double_tap.network_sequence( systems::g_local.get( ).controller, actual );
	}
	void __fastcall cheat::build_move_packet( std::uintptr_t client )
	{
		if ( client ) features::combat::g_double_tap.set_network_client( client, m_packet_ack_offset );
		if ( !client || current_packet.active || !features::combat::g_double_tap.repeat_budget( ) ) return m_build_move_packet.call<void>( client );
		current_packet = { true };
		m_build_move_packet.call<void>( client );
		// The stock builder stores its original first command after serializing.
		// Keep its packet bookkeeping consistent with the expanded serialized range.
		if ( current_packet.serialized && m_packet_range_offset ) {
			const auto first = memory::safe_read<int>( client + m_packet_range_offset ).value_or( 0 );
			const auto last = memory::safe_read<int>( client + m_packet_range_offset + 4 ).value_or( 0 );
			if ( first > 0 && last == current_packet.last && current_packet.first < first )
				memory::write<int>( client + m_packet_range_offset, current_packet.first );
		}
		current_packet = {};
	}
	bool __fastcall cheat::serialize_move_packet( std::uintptr_t client, std::uintptr_t message, int slot, int first, int last )
	{
		if ( !current_packet.active || slot != 0 ) return m_serialize_move_packet.call<bool>( client, message, slot, first, last );
		const auto expanded_first = features::combat::g_double_tap.first_to_send( first, last );
		auto serialized_first = expanded_first;
		auto result = m_serialize_move_packet.call<bool>( client, message, slot, expanded_first, last );
		if ( !result && expanded_first != first ) {
			serialized_first = first;
			result = m_serialize_move_packet.call<bool>( client, message, slot, first, last );
		}
		current_packet.serialized = result;
		current_packet.first = serialized_first;
		current_packet.last = last;
		if ( result && serialized_first < first ) {
			static bool reported{};
			if ( !reported ) {
				logging::console::print( "[double tap] repeat release serialized: {}..{} (original first {})", serialized_first, last, first );
				reported = true;
			}
		}
		return result;
	}
	std::uintptr_t __fastcall cheat::run_prediction_command( std::uintptr_t movement, std::uintptr_t command, std::uintptr_t arg3, std::uintptr_t arg4 )
	{
		const auto local = systems::g_local.get( );
		const auto owner = movement ? memory::safe_read<std::uintptr_t>( movement + 0x38 ).value_or( 0 ) : 0;
		const auto number = command ? memory::safe_read<int>( command + 8 ).value_or( 0 ) : 0;
		const auto before = owner && owner == local.pawn && number > 0 ? features::combat::g_double_tap.capture_weapon( number ) : features::combat::double_tap::weapon_state{};
		const auto result = m_run_prediction_command.call<std::uintptr_t>( movement, command, arg3, arg4 );
		if ( before ) features::combat::g_double_tap.after_run_command( before, features::combat::g_double_tap.capture_weapon( number ) );
		return result;
	}
	void __fastcall cheat::send_move( std::uintptr_t thisptr, int slot )
	{
		if ( slot != 0 || !thisptr )
			return m_send_move.call<void>( thisptr, slot );
		auto& live_angles = *reinterpret_cast<math::vector3*>( thisptr + input_camera::live_angles_offset );
		input_camera::preserve_live_view( live_angles, [&] { m_send_move.call<void>( thisptr, slot ); } );
	}
	void __fastcall cheat::record_landing( std::uintptr_t jump, movement_prediction::move_data* data, float fall_speed )
	{
		systems::g_prediction.capture_landing( jump, data );
		m_record_landing.call<void>( jump, data, fall_speed );
	}
	std::int64_t __fastcall cheat::set_ground_entity( std::uintptr_t movement, movement_prediction::move_data* data, void* trace )
	{
		const auto result = m_set_ground_entity.call<std::int64_t>( movement, data, trace );
		systems::g_prediction.capture_ground( movement, data, trace );
		return result;
	}
	void __fastcall cheat::add_entity( std::uintptr_t thisptr, std::uintptr_t entity, std::uint32_t handle )
	{
		systems::g_entities.on_add_entity( entity, handle );
		m_add_entity.call<void>( thisptr, entity, handle );
	}
	void __fastcall cheat::remove_entity( std::uintptr_t thisptr, std::uintptr_t entity, std::uint32_t handle )
	{
		systems::g_entities.on_remove_entity( entity, handle );
		m_remove_entity.call<void>( thisptr, entity, handle );
	}
	void __fastcall cheat::render_view( std::uintptr_t thisptr )
	{
		m_render_view.call<void>( thisptr );
		systems::g_view.update( thisptr + 0x10 );
		systems::g_frame_data.update( );
	}
	void __fastcall cheat::calc_viewmodel_view( std::uintptr_t thisptr, std::uintptr_t a2, std::uintptr_t a3 )
	{
		const auto& cfg = settings::g_misc.m_viewmodel_adjust;
		if ( cfg.enabled.value )
		{
			memory::write<float>( thisptr + 0x80, cfg.offset_x.value );
			memory::write<float>( thisptr + 0x84, cfg.offset_y.value );
			memory::write<float>( thisptr + 0x88, cfg.offset_z.value );
			memory::write<float>( thisptr + 0x90, cfg.fov.value );
		}
		m_calc_viewmodel_view.call<void>( thisptr, a2, a3 );
	}
	void __fastcall cheat::draw_skybox_array( std::uintptr_t thisptr, std::uintptr_t a2, std::uintptr_t mesh_array, int mesh_count, int a5, std::uintptr_t a6, std::uintptr_t a7, std::uintptr_t a8 )
	{
		features::world::g_scene.on_draw_skybox_array_pre( mesh_array, mesh_count );
		m_draw_skybox_array.call<void>( thisptr, a2, mesh_array, mesh_count, a5, a6, a7, a8 );
		features::world::g_scene.on_draw_skybox_array_post( );
	}
	std::uintptr_t __fastcall cheat::light_scene_object( std::uintptr_t thisptr, std::uintptr_t object, std::uintptr_t a3 )
	{
		features::world::g_scene.on_light_scene_object_pre( object );
		features::misc::g_dlight.apply_scene_color( object );
		const auto result = m_light_scene_object.call<std::uintptr_t>( thisptr, object, a3 );
		features::world::g_scene.on_light_scene_object_post( object );
		return result;
	}
	void __fastcall cheat::draw_scene_object_array( std::uintptr_t thisptr, std::uintptr_t a2, std::uintptr_t object_array )
	{
		m_draw_scene_object_array.call<void>( thisptr, a2, object_array );
		diag::exception_scope exception_scope{ "world: aggregate records" };
		features::world::g_scene.on_draw_scene_object_array( object_array );
	}
	std::uintptr_t __fastcall cheat::draw_scene_object( std::uintptr_t a1, std::uintptr_t a2, std::uintptr_t batch, int batch_count, int a5, std::uintptr_t a6, std::uintptr_t a7, std::uintptr_t a8 )
	{
		{
			diag::exception_scope exception_scope{ "world: primitive tint" };
			features::world::g_scene.on_draw_scene_object( batch, batch_count );
		}
		return m_draw_scene_object.call<std::uintptr_t>( a1, a2, batch, batch_count, a5, a6, a7, a8 );
	}
	bool __fastcall cheat::is_glowing( std::uintptr_t glow_property )
	{
		if ( glow_property )
		{
			const auto owner_entity = memory::read<std::uintptr_t>( glow_property + 0x18 );
			if ( owner_entity )
			{
				const auto owner_hash = fnv1a::runtime_hash( systems::g_entities.get_schema_name( owner_entity ) );
				if ( owner_hash )
				{
					if ( features::esp::player::g_glow.on_is_glowing( owner_entity, owner_hash ) )
					{
						return true;
					}
					if ( features::esp::item::g_glow.on_is_glowing( owner_entity, owner_hash ) )
					{
						return true;
					}
				}
			}
		}
		return m_is_glowing.call<bool>( glow_property );
	}
	void __fastcall cheat::get_glow_color( std::uintptr_t glow_property, float* color )
	{
		if ( glow_property )
		{
			const auto owner_entity = memory::read<std::uintptr_t>( glow_property + 0x18 );
			if ( owner_entity )
			{
				const auto owner_hash = fnv1a::runtime_hash( systems::g_entities.get_schema_name( owner_entity ) );
				if ( owner_hash )
				{
					if ( features::esp::player::g_glow.on_get_glow_color( owner_entity, owner_hash, color ) )
					{
						return;
					}
					if ( features::esp::item::g_glow.on_get_glow_color( owner_entity, owner_hash, color ) )
					{
						return;
					}
				}
			}
		}
		m_get_glow_color.call<void>( glow_property, color );
	}
	void __fastcall cheat::generate_primitives( std::uintptr_t thisptr, std::uintptr_t scene_object, std::uintptr_t scene_view, std::uintptr_t primitive_buffer )
	{
		diag::exception_scope exception_scope{ "chams: generate primitives" };
		if ( scene_object )
		{
			const auto owner_handle = memory::read<std::uint32_t>( scene_object + 0xc0 );
			if ( owner_handle )
			{
				const auto owner_entity = systems::g_entities.lookup( owner_handle );
				if ( owner_entity )
				{
					const auto owner_hash = fnv1a::runtime_hash( systems::g_entities.get_schema_name( owner_entity ) );
					if ( owner_hash )
					{
						if ( features::esp::player::g_chams.on_generate_primitives( owner_entity, owner_hash, scene_object, primitive_buffer, m_generate_primitives.original<void( __fastcall* )( std::uintptr_t, std::uintptr_t, std::uintptr_t, std::uintptr_t )>( ), thisptr, scene_view ) )
						{
							return;
						}
						if ( features::esp::item::g_chams.on_generate_primitives( owner_entity, owner_hash, scene_object, primitive_buffer, m_generate_primitives.original<void( __fastcall* )( std::uintptr_t, std::uintptr_t, std::uintptr_t, std::uintptr_t )>( ), thisptr, scene_view ) )
						{
							return;
						}
					}
				}
			}
		}
		m_generate_primitives.call<void>( thisptr, scene_object, scene_view, primitive_buffer );
	}
	std::uintptr_t __fastcall cheat::parse_report_hit( std::uintptr_t thisptr, std::uint8_t deleting )
	{
		features::misc::g_impacts.on_report_hit( thisptr );
		return m_parse_report_hit.call<std::uintptr_t>( thisptr, deleting );
	}
	std::uintptr_t __fastcall cheat::setup_fog( __m128i* output, int* mode )
	{
		if ( features::world::g_scene.on_setup_fog( output, mode ) )
		{
			return 0;
		}
		return m_setup_fog.call<std::uintptr_t>( output, mode );
	}
	std::uintptr_t __fastcall cheat::set_shader_param( __m128i* map, std::uint32_t hash, __m128i* value )
	{
		features::world::g_scene.on_set_shader_param( value, hash );
		return m_set_shader_param.call<std::uintptr_t>( map, hash, value );
	}
	std::uintptr_t __fastcall cheat::set_postprocess_vec( __m128i* map, std::uint32_t hash, __m128i* value )
	{
		constexpr std::uint32_t dof_ranges{ 0x2ACAB07C };
		if ( settings::g_world.m_scene.dof.value && hash != dof_ranges )
		{
			__m128i* dof_value{};
			features::world::g_scene.on_set_shader_param( dof_value, dof_ranges );
			if ( dof_value )
			{
				m_set_postprocess_vec.call<std::uintptr_t>( map, dof_ranges, dof_value );
			}
		}
		features::world::g_scene.on_set_shader_param( value, hash );
		return m_set_postprocess_vec.call<std::uintptr_t>( map, hash, value );
	}
	void __fastcall cheat::override_view( std::uintptr_t thisptr, std::uintptr_t view_setup )
	{
		m_override_view.call<void>( thisptr, view_setup );
		features::misc::g_camera.on_override_view( view_setup );
		features::misc::g_removals.on_override_view( view_setup );
		features::combat::g_misc.duckpeek( ).on_override_view( view_setup );
	}
	void __fastcall cheat::update_fov_sensitivity( std::uintptr_t thisptr )
	{
		m_update_fov_sensitivity.call<void>( thisptr );
		features::misc::g_camera.update_fov_sensitivity( thisptr );
	}
	void __fastcall cheat::render_scope( std::uintptr_t a1, std::uintptr_t a2 )
	{
		m_render_scope.call<void>( a1, a2 );
		if ( settings::g_misc.m_removals.scope.value )
		{
			memory::write<std::uint8_t>( a2 + 4, 0 );
		}
	}
	bool __fastcall cheat::render_crosshair( std::uintptr_t a1 )
	{
		if ( settings::g_misc.m_removals.crosshair.value )
		{
			return false;
		}
		return m_render_crosshair.call<bool>( a1 );
	}
	float __fastcall cheat::prepare_scene_material( std::uintptr_t material, void* a2, float a3 )
	{
		features::misc::g_removals.on_prepare_scene_material( material );
		return m_prepare_scene_material.call<float>( material, a2, a3 );
	}
	void __fastcall cheat::post_network_data_received( std::uintptr_t thisptr )
	{
		m_post_network_data_received.call<void>( thisptr );
	}
	bool __fastcall cheat::draw_overhead( std::uintptr_t pawn, std::uint32_t player_slot )
	{
		if ( settings::g_misc.m_removals.overhead.value && pawn == systems::g_local.get( ).pawn )
		{
			return false;
		}
		return m_draw_overhead.call<bool>( pawn, player_slot );
	}
	std::uintptr_t __fastcall cheat::draw_legs( std::uintptr_t a1, std::uintptr_t a2, std::uintptr_t a3, std::uintptr_t a4, std::uintptr_t a5 )
	{
		if ( settings::g_misc.m_removals.legs.value )
		{
			return 0;
		}
		return m_draw_legs.call<std::uintptr_t>( a1, a2, a3, a4, a5 );
	}
	bool __fastcall cheat::get_transforms_for_hitbox_list( std::uintptr_t a1, std::uintptr_t a2, int* a3 )
	{
		if ( !features::combat::g_shared.autowalling( ) )
		{
			return m_get_transforms_for_hitbox_list.call<bool>( a1, a2, a3 );
		}
		const auto record = features::combat::g_shared.current_autowall_record( );
		if ( !record || !record->valid )
		{
			return m_get_transforms_for_hitbox_list.call<bool>( a1, a2, a3 );
		}
		const auto count = memory::safe_read<int>( reinterpret_cast< std::uintptr_t >( a3 ) ).value_or( 0 );
		const auto shape_array = memory::safe_read<std::uintptr_t>( reinterpret_cast< std::uintptr_t >( a3 ) + 8 ).value_or( 0 );
		const auto entity_bone_cache = memory::safe_read<std::uintptr_t>( a1 + 0x1c0 ).value_or( 0 );
		const auto model_handle = memory::safe_read<std::uintptr_t>( a1 + 0x1e0 ).value_or( 0 );
		const auto model = model_handle ? memory::safe_read<std::uintptr_t>( model_handle ).value_or( 0 ) : 0;
		if ( count <= 0 || count > 256 || !shape_array || !entity_bone_cache || !model )
		{
			return false;
		}
		static const auto get_bone_index = PATTERN( patterns::get_bone_index );
		if ( !get_bone_index )
		{
			return false;
		}
		for ( auto i = 0; i < count; ++i )
		{
			const auto shape_ptr = shape_array + 16ull * i;
			const auto bone_index = memory::call<int>( get_bone_index, model, shape_ptr );
			if ( bone_index >= 0 &&
				( bone_index >= 256 ||
					!memory::safe_read<systems::bones::data>( entity_bone_cache + sizeof( systems::bones::data ) * bone_index ) ) )
			{
				return false;
			}
		}
		const auto target_scene = record->game_scene_node ? record->game_scene_node : memory::read<std::uintptr_t>( record->pawn + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
		const auto target_bone_cache = target_scene ? memory::safe_read<std::uintptr_t>( target_scene + SCHEMA( "CSkeletonInstance", "m_modelState"_hash ) + 0x80 ).value_or( 0 ) : 0;
		const auto result = m_get_transforms_for_hitbox_list.call<bool>( a1, a2, a3 );
		if ( !result )
		{
			return false;
		}
		const auto is_plausible = [ ]( std::uintptr_t ptr ) noexcept -> bool
			{
				return ptr >= 0x10000ull && ptr < 0x00007FFFFFFFFFFFull;
			};
		if ( !is_plausible( entity_bone_cache ) || !is_plausible( target_bone_cache ) || entity_bone_cache != target_bone_cache )
		{
			return result;
		}
		const auto output_array = memory::safe_read<std::uintptr_t>( a2 + 16 ).value_or( 0 );
		if ( !output_array || count <= 0 )
		{
			return result;
		}
		for ( auto i = 0; i < count; ++i )
		{
			const auto shape_ptr = shape_array + 16ull * i;
			const auto bone_index = memory::call<int>( get_bone_index, model, shape_ptr );
			if ( bone_index < 0 || bone_index >= record->bone_count )
			{
				continue;
			}
			const auto dst = output_array + 32ull * i;
			std::memcpy( reinterpret_cast< void* >( dst ), &record->bones[ bone_index ], 32 );
		}
		return true;
	}
	void __fastcall cheat::sort_primitives( std::uintptr_t thisptr, std::uintptr_t a2, std::uintptr_t a3, std::uint32_t a4 )
	{
		m_sort_primitives.call<void>( thisptr, a2, a3, a4 );
		diag::exception_scope exception_scope{ "chams: sort primitives" };
		features::esp::player::g_chams.on_sort_primitives( a3, a4 );
	}
	float* __fastcall cheat::get_interpolated_shoot_position( std::uintptr_t thisptr, float* out, int* tick_frac )
	{
		const auto result = m_get_interpolated_shoot_position.call<float*>( thisptr, out, tick_frac );
		if ( features::combat::g_rage.is_firing_this_tick( ) )
		{
			features::misc::g_impacts.on_get_interpolated_shoot_position( thisptr, out );
		}
		return result;
	}
	std::uintptr_t __fastcall cheat::level_initialization( std::uintptr_t a1, const char* new_map )
	{
		features::combat::g_double_tap.reset( );
		if ( new_map && new_map[ 0 ] )
		{
			const char* leaf = std::strrchr( new_map, '/' );
			rendering::g_widgets.s_map_name = leaf ? leaf + 1 : new_map;
		}
		else
		{
			rendering::g_widgets.s_map_name.clear( );
		}
		features::world::g_scene.reset_skybox_state( );
		features::misc::g_impacts.on_level_change( );
		features::misc::g_scoreboard_weapons.on_level_change( );
		return m_level_initialization.call<std::uintptr_t>( a1, new_map );
	}
	std::uintptr_t __fastcall cheat::level_shutdown( std::uintptr_t a1 )
	{
		features::combat::g_double_tap.reset( );
		rendering::g_widgets.s_map_name.clear();
		features::misc::g_dlight.on_level_shutdown( );
		systems::g_local.reset();
		return m_level_shutdown.call<std::uintptr_t>( a1 );
	}
	void __fastcall cheat::read_frame_input( std::uintptr_t a1, std::uint32_t a2 )
	{
		m_read_frame_input.call<void>( a1, a2 );
	}
	void __fastcall cheat::process_input_event( std::uintptr_t csgo_input, int slot, float frametime )
	{
		systems::g_legit_input.on_process_input_event( csgo_input, slot );
		m_process_input_event.call<void>( csgo_input, slot, frametime );
	}
	std::uintptr_t __fastcall cheat::render_decals( std::uintptr_t render_context, std::uintptr_t** render_view, bool pass_flag_a, bool pass_flag_b )
	{
		if ( settings::g_misc.m_removals.decals.value )
		{
			return 0;
		}
		return m_render_decals.call<std::uintptr_t>( render_context, render_view, pass_flag_a, pass_flag_b );
	}
	void __fastcall cheat::render_smoke( std::uintptr_t a1, std::uintptr_t a2, int a3, int a4, std::uintptr_t a5, std::uintptr_t a6 )
	{
		static std::once_flag alright;
		std::call_once( alright, [ & ]
			{
				if ( !a2 )
				{
					return;
				}
				if ( m_render_smoke_map.create( reinterpret_cast< void* >( memory::get_vfunc( a2, 32 ) ), &render_smoke_map ) )
				{
					m_render_smoke_map.enable( );
				}
				if ( m_render_smoke_unmap.create( reinterpret_cast< void* >( memory::get_vfunc( a2, 33 ) ), &render_smoke_unmap ) )
				{
					m_render_smoke_unmap.enable( );
				}
			} );
		if ( settings::g_misc.m_removals.smoke.value )
		{
			return;
		}
		m_render_smoke.call<void>( a1, a2, a3, a4, a5, a6 );
	}
	std::uintptr_t __fastcall cheat::render_smoke_map( std::uintptr_t thisptr, std::size_t size, std::uintptr_t* out_ptr )
	{
		const auto result = m_render_smoke_map.call<std::uintptr_t>( thisptr, size, out_ptr );
		features::world::g_smoke.on_map( result, size, out_ptr && *out_ptr ? *out_ptr : 0 );
		return result;
	}
	void __fastcall cheat::render_smoke_unmap( std::uintptr_t thisptr, std::uintptr_t ctx, std::size_t size )
	{
		features::world::g_smoke.on_unmap( ctx );
		m_render_smoke_unmap.call<void>( thisptr, ctx, size );
	}
	char __fastcall cheat::set_info( std::uintptr_t rcx, std::uintptr_t a2 )
	{
		const auto& cfg = settings::g_misc.m_name_changer;
		const auto should_override = cfg.clantag.value || cfg.override_name.value || features::misc::other::s_name_change_pending;
		if ( should_override && a2 )
		{
			const auto arg_list = memory::safe_read<std::uintptr_t>( a2 + 0x440 ).value_or( 0 );
			const auto key = arg_list
				? memory::safe_read<const char*>( arg_list + 0x8 ).value_or( nullptr )
				: nullptr;
			if ( key && _stricmp( key, "name" ) == 0 )
			{
				constexpr std::uint64_t fcvar_protected = 1ull << 5;
				constexpr std::uint64_t fcvar_userinfo = 1ull << 9;
				constexpr std::uint64_t fcvar_registry_restricted = 1ull << 10;
				if ( addresses::globals::cvar )
				{
					if ( const auto name_cvar = addresses::globals::cvar->find( "name"_hash ) )
					{
						const auto flags_address = reinterpret_cast<std::uintptr_t>( name_cvar ) + offsetof( c_convar, m_flags );
						if ( const auto flags = memory::safe_read<std::uint64_t>( flags_address ) )
						{
							static_cast<void>( memory::safe_write<std::uint64_t>( flags_address,
								( *flags | fcvar_userinfo ) & ~( fcvar_protected | fcvar_registry_restricted ) ) );
						}
					}
				}
				const auto& display = features::misc::other::s_display_name;
				if ( !display.empty( ) )
				{
					static_cast<void>( memory::safe_write<const char*>( arg_list + 0x10, display.c_str( ) ) );
				}
			}
		}
		return m_set_info.call<char>( rcx, a2 );
	}
	void __fastcall cheat::draw_flash_effect( std::uintptr_t a1, int a2, std::uintptr_t* a3, std::uintptr_t a4, __m128* a5 )
	{
		if ( settings::g_misc.m_removals.flash_alpha.value < 100.0f && settings::g_misc.m_removals.flash_alpha.value != 0.0f )
		{
			const auto view_pawn = systems::g_local.get( ).view_pawn( );
			if ( view_pawn )
			{
				const auto max = settings::g_misc.m_removals.flash_alpha.value / 100.0f * 255.0f;
				memory::write<float>( view_pawn + SCHEMA( "C_CSPlayerPawnBase", "m_flFlashMaxAlpha"_hash ), max );
			}
		}
		if ( settings::g_misc.m_removals.flash_alpha.value != 0.0f )
		{
			m_draw_flash_effect.call<void>( a1, a2, a3, a4, a5 );
		}
	}
}
