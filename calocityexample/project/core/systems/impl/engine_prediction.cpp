#include <utilities/memory/memory.hpp>
#include <utilities/logging/logging.hpp>
#include <signatures/game_addresses.hpp>
#include <core/features/combat/double_tap.hpp>
#include "../systems.hpp"

namespace systems {
	namespace {
		bool update_prediction_buttons( input::usercmd* cmd ) {
			return g_input.sync_buttons(cmd);
		}
	}
	bool prediction::prepare_command( input::usercmd* cmd, const local::snapshot& local )
	{
		this->m_command_prepared = false;
		this->m_late_command = false;
		if ( this->m_command_active || !cmd || cmd->command_number <= 0 || !local.pawn || !local.controller ) return false;
		const auto prediction = addresses::globals::source2client_prediction;
		if ( !prediction || memory::safe_read<bool>( prediction + 0x34 ).value_or( true ) ||
			memory::safe_read<bool>( prediction + 0xD4 ).value_or( true ) ) return false;
		const auto manager = memory::call<std::uintptr_t>( PATTERN( patterns::get_usercmd_base ), local.controller );
		const auto sequence = manager ? memory::safe_read<int>( manager + 0x5910 ) : std::nullopt;
		if ( !sequence || *sequence != cmd->command_number ) return false;
		// Predict pending commands, but leave the command being edited out of Update.
		memory::write<int>( manager + 0x5910, cmd->command_number - 1 );
		memory::call_vfunc<void>( prediction, 11, 0 );
		memory::write<int>( manager + 0x5910, *sequence );
		const auto count = memory::safe_read<int>( prediction + 0x50 ).value_or( 0 );
		const auto contexts = memory::safe_read<std::uintptr_t>( prediction + 0x58 ).value_or( 0 );
		const auto tick = memory::read<int>( local.controller + SCHEMA( "CBasePlayerController", "m_nTickBase"_hash ) );
		const auto server_tick = memory::safe_read<int>( prediction + 0x44 ).value_or( -1 );
		bool valid{};
		if ( contexts && count > 0 && count <= 64 ) {
			for ( int i = 0; i < count; ++i ) {
				const auto context = memory::safe_read<movement_prediction::prediction_context>(
					contexts + i * sizeof( movement_prediction::prediction_context ) );
				if ( !context || context->controller != local.controller ) continue;
				const auto mode = command_repeats::prediction_mode( cmd->command_number, context->last_executed, tick, server_tick,
					( memory::read<std::uint32_t>( local.pawn + SCHEMA( "C_BaseEntity", "m_fFlags"_hash ) ) & cstypes::entity_flags::on_ground ) != 0,
					( cmd->buttons.value & cstypes::command_buttons::in_jump ) != 0, features::combat::g_double_tap.repeat_budget( ) );
				valid = context->predictable_count > 0 && mode.has_value( );
				this->m_late_command = valid && *mode;
				break;
			}
		}
		this->m_movement = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pMovementServices"_hash ) );
		if ( !this->m_movement ) return false;
		this->capture_prestate( local.pawn, this->m_movement );
		if ( !valid ) {
			static bool reported{};
			if ( !reported ) {
				logging::console::print( "[prediction] movement command rejected: command {}, tick {}, server tick {}, contexts {}",
					cmd->command_number, tick, server_tick, count );
				reported = true;
			}
			return false;
		}
		this->m_globals = memory::safe_read<std::uintptr_t>( addresses::globals::global_vars ).value_or( 0 );
		this->m_player_slot = PATTERN( patterns::prediction_movement_player );
		if ( !this->m_globals || !this->m_player_slot || !PATTERN( patterns::prediction_process_movement ) ||
			!PATTERN( patterns::movement_process_impacts ) || !PATTERN( patterns::movement_force_button ) ) return false;
		this->m_prediction = prediction;
		this->m_modern_jump = this->m_movement + SCHEMA( "CCSPlayer_MovementServices", "m_ModernJump"_hash );
		this->m_prestate.command_tick = tick;
		const auto ground = memory::read<std::uint32_t>( local.pawn + SCHEMA( "C_BaseEntity", "m_hGroundEntity"_hash ) );
		this->m_prestate.ground_tick = ground != 0xFFFFFFFFu && ground != 0xFFFFFFFEu ? tick : -1;
		this->m_prestate.ground_fraction = 0.0f;
		this->m_prestate.landed_tick = -1;
		this->m_prestate.landed_fraction = 0.0f;
		this->m_prestate.next_jump_fraction = 0.0f;
		this->m_prestate.movement_buttons = memory::read<std::uintptr_t>( this->m_movement +
			SCHEMA( "CPlayer_MovementServices", "m_nButtons"_hash ) + 8 );
		const auto penalty = CONVAR( "sv_jump_spam_penalty_time" );
		const auto from_global = PATTERN( patterns::prediction_from_global );
		if ( penalty && from_global ) {
			const auto identity = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "CEntityInstance", "m_pEntity"_hash ) );
			const auto world = identity ? memory::read<std::uint32_t>( identity + 0x38 ) : 0u;
			int world_tick{};
			memory::call<void>( from_global, &world_tick, tick, world );
			const auto last_tick = memory::read<int>( this->m_modern_jump + SCHEMA( "CCSPlayerModernJump", "m_nLastActualJumpPressTick"_hash ) );
			const auto last_fraction = memory::read<float>( this->m_modern_jump + SCHEMA( "CCSPlayerModernJump", "m_flLastActualJumpPressFrac"_hash ) );
			this->m_prestate.next_jump_fraction = movement_prediction::next_jump_fraction( last_tick, last_fraction, world_tick, penalty->get<float>( ) );
		}
		this->m_prediction_command = cmd;
		this->m_command_prepared = true;
		return true;
	}
	bool prediction::start_command( input::usercmd* cmd, const local::snapshot& local )
	{
		if ( !this->m_command_prepared || this->m_command_active || cmd != this->m_prediction_command ||
			!update_prediction_buttons( cmd ) ) return false;
		this->m_old_time = memory::read<float>( this->m_globals + 48 );
		this->m_old_frame = memory::read<float>( this->m_globals + 52 );
		this->m_old_tick = memory::read<int>( this->m_globals + 68 );
		this->m_old_interpolation = memory::read<float>( this->m_globals + 80 );
		this->m_old_thread = memory::read<int>( this->m_globals + 88 );
		this->m_old_in_prediction = memory::read<bool>( this->m_prediction + 0x34 );
		this->m_old_player = memory::read<std::uintptr_t>( this->m_player_slot );
		this->m_command_active = true;
		memory::call_vfunc<void>( this->m_movement, 37, cmd );
		const auto next_tick = this->m_prestate.command_tick + ( this->m_late_command ? 0 : 1 );
		memory::write<int>( local.controller + SCHEMA( "CBasePlayerController", "m_nTickBase"_hash ), next_tick );
		memory::write<int>( this->m_globals + 68, next_tick );
		memory::write<float>( this->m_globals + 48, float( next_tick ) * cstypes::tick_interval );
		const auto frame_time = this->m_late_command ? 0.0f : cstypes::tick_interval;
		memory::write<float>( this->m_globals + 52, frame_time );
		memory::write<float>( this->m_globals + 80, 0.0f );
		memory::write<int>( this->m_globals + 88, int( GetCurrentThreadId( ) ) );
		memory::write<bool>( this->m_prediction + 0x34, true );
		// Preserve input in the same engine-owned backup ranges as Reverie.
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x1E0 ), reinterpret_cast<void*>( this->m_movement + 0x58 ), 0x30 );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x210 ), reinterpret_cast<void*>( this->m_movement + 0x190 ), 8 );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x218 ), reinterpret_cast<void*>( this->m_movement + 0x1A0 ), 12 );
		memory::write<std::uintptr_t>( this->m_player_slot, local.pawn );
		memory::call_vfunc<void>( this->m_movement, 50, frame_time );
		this->m_move_data.reset( );
		this->m_move_data.flags = this->m_late_command ? 3u : 0u;
		this->m_move_data.target_tick = next_tick;
		this->m_move_data.tick = this->m_prestate.command_tick;
		this->m_move_data.end_fraction = 1.0f;
		memory::call_vfunc<void>( this->m_movement, 39, cmd, &this->m_move_data );
		memory::write<std::uint64_t>( this->m_movement + 0x198, 0 );
		this->m_capture_landing = true;
		memory::call<void>( PATTERN( patterns::prediction_process_movement ), this->m_movement, cmd, &this->m_move_data );
		this->m_capture_landing = false;
		memory::call_vfunc<void>( this->m_movement, 43, cmd, &this->m_move_data );
		memory::call<void>( PATTERN( patterns::movement_process_impacts ), this->m_movement, cmd, &this->m_move_data );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x238 ), reinterpret_cast<void*>( this->m_movement + 0x198 ), 8 );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x58 ), reinterpret_cast<void*>( this->m_movement + 0x1E0 ), 0x30 );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x190 ), reinterpret_cast<void*>( this->m_movement + 0x210 ), 8 );
		std::memcpy( reinterpret_cast<void*>( this->m_movement + 0x1A0 ), reinterpret_cast<void*>( this->m_movement + 0x218 ), 12 );
		const auto landed_tick = memory::read<int>( this->m_modern_jump + SCHEMA( "CCSPlayerModernJump", "m_nLastLandedTick"_hash ) );
		const auto landed_fraction = memory::read<float>( this->m_modern_jump + SCHEMA( "CCSPlayerModernJump", "m_flLastLandedFrac"_hash ) );
		if ( this->m_prestate.landed_tick < 0 ) {
			this->m_prestate.landed_tick = landed_tick;
			this->m_prestate.landed_fraction = landed_fraction;
		}
		static bool reported{};
		if ( !reported ) {
			logging::console::print( "[prediction] engine movement active: command {}, tick {}", cmd->command_number, this->m_prestate.command_tick );
			reported = true;
		}
		return true;
	}
	void prediction::end_command( )
	{
		if ( !this->m_command_active ) return;
		update_prediction_buttons( this->m_prediction_command );
		memory::call_vfunc<void>( this->m_movement, 30, this->m_prediction_command );
		const auto forced = memory::read<std::uint64_t>( this->m_movement + 0x238 );
		for ( std::uint64_t button = 1; button; button <<= 1 )
			if ( forced & button ) memory::call<void>( PATTERN( patterns::movement_force_button ), this->m_movement, button, false );
		memory::call_vfunc<void>( this->m_movement, 31 );
		memory::write<std::uintptr_t>( this->m_player_slot, this->m_old_player );
		memory::call_vfunc<void>( this->m_movement, 47 );
		memory::write<float>( this->m_globals + 48, this->m_old_time );
		memory::write<float>( this->m_globals + 52, this->m_old_frame );
		memory::write<int>( this->m_globals + 68, this->m_old_tick );
		memory::write<float>( this->m_globals + 80, this->m_old_interpolation );
		memory::write<int>( this->m_globals + 88, this->m_old_thread );
		memory::write<bool>( this->m_prediction + 0x34, this->m_old_in_prediction );
		this->m_prediction_command = nullptr;
		this->m_command_prepared = false;
		this->m_command_active = false;
	}
	void prediction::capture_landing( std::uintptr_t jump, const movement_prediction::move_data* data )
	{
		if ( !this->m_capture_landing || jump != this->m_modern_jump || !data || this->m_prestate.landed_tick >= 0 ) return;
		auto fraction = data->end_fraction;
		const auto height = data->abs_origin.z - data->pre_air_position_z;
		const auto velocity = data->pre_air_velocity_z;
		const auto acceleration = data->pre_air_acceleration_z;
		const auto discriminant = velocity * velocity + 2.0f * acceleration * height;
		if ( height < 0.0f && velocity < 0.0f && acceleration < 0.0f && discriminant >= 0.0f ) {
			const auto time = std::clamp( ( -velocity - std::sqrt( discriminant ) ) / acceleration, 0.0f, cstypes::tick_interval );
			fraction = data->start_fraction + time / cstypes::tick_interval;
		}
		if ( fraction < data->start_fraction || fraction > data->end_fraction ) return;
		this->m_prestate.landed_tick = data->tick;
		this->m_prestate.landed_fraction = fraction;
	}
	void prediction::capture_ground( std::uintptr_t movement, const movement_prediction::move_data* data, const void* trace )
	{
		if ( !this->m_capture_landing || movement != this->m_movement || !data || !trace ) return;
		const auto entity = memory::read<std::uintptr_t>( reinterpret_cast<std::uintptr_t>( trace ) + 8 );
		if ( !entity || this->m_prestate.ground_tick == data->tick ) return;
		this->m_prestate.ground_tick = data->tick;
		this->m_prestate.ground_fraction = data->end_fraction;
	}
}
