#include <utilities/memory/memory.hpp>
#include <utilities/addresses/addresses.hpp>
#include <utilities/logging/logging.hpp>
#include <core/systems/systems.hpp>
#include <core/features/features.hpp>
#include <core/settings.hpp>
#include "../movement.hpp"
#include <signatures/game_addresses.hpp>
#include <utilities/subtick_steps.hpp>
namespace features::movement {
	void jumpbug::on_create_move( systems::input::usercmd* cmd )
	{
		this->m_active_this_tick = false;
		if ( systems::g_prediction.command_prepared( ) && !systems::g_prediction.command_active( ) )
			return; // Landing timing is available after this command has been predicted.
		if ( !settings::g_movement.jumpbug.value )
		{
			return;
		}
		if ( features::movement::g_edgebug.active_this_tick( ) )
		{
			return;
		}
		auto& buttons = cmd->buttons;
		if ( !( buttons.value & cstypes::command_buttons::in_jump ) )
		{
			return;
		}
		const auto local = systems::g_local.get( );
		if ( !local.pawn )
		{
			return;
		}
		const auto move_type = memory::read<std::uint8_t>( local.pawn + SCHEMA( "C_BaseEntity", "m_nActualMoveType"_hash ) );
		if ( move_type == cstypes::move_type::ladder || move_type == cstypes::move_type::noclip )
		{
			return;
		}
		const auto& prestate = systems::g_prediction.pre( );
		if ( prestate.flags & cstypes::entity_flags::on_ground )
		{
			return;
		}
		if ( prestate.networked_velocity.z > 0.0f )
		{
			return;
		}
		if ( systems::g_prediction.command_active( ) )
		{
			const auto when = movement_prediction::jump_when( prestate.command_tick, prestate.ground_tick,
				prestate.ground_fraction, prestate.landed_tick, prestate.landed_fraction, prestate.next_jump_fraction );
			const auto base = cmd->csgo_user_cmd.mutable_base( );
			if ( !when || !base || !subtick_steps::reserve( base, 4 + int( settings::g_combat.m_ragebot.enabled.value ), *when ) ) return;
			const auto moves = base->mutable_subtick_moves( );
			const auto original_count = moves->size( );
			proto::subtick_move_step* steps[4]{};
			for ( auto& step : steps ) {
				step = systems::g_input.acquire_subtick_step( moves );
				if ( !step ) { moves->m_current_size = original_count; return; }
			}
			steps[0]->set_button( cstypes::command_buttons::in_duck );
			steps[0]->set_pressed( true ); steps[0]->set_when( 0.0f );
			steps[1]->set_button( cstypes::command_buttons::in_duck );
			steps[1]->set_pressed( false ); steps[1]->set_when( *when );
			steps[2]->set_button( cstypes::command_buttons::in_jump );
			steps[2]->set_pressed( false ); steps[2]->set_when( *when );
			steps[3]->set_button( cstypes::command_buttons::in_jump );
			steps[3]->set_pressed( true ); steps[3]->set_when( *when );
			subtick_steps::sort( base );
			this->m_landing_fraction = *when;
			this->m_active_this_tick = true;
			return;
		}
		const auto movement_services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pMovementServices"_hash ) );
		if ( !movement_services )
		{
			return;
		}
		const auto duck_amount = memory::read<float>( movement_services + SCHEMA( "CCSPlayer_MovementServices", "m_flDuckAmount"_hash ) );
		const auto duck_speed = memory::read<float>( movement_services + SCHEMA( "CCSPlayer_MovementServices", "m_flDuckSpeed"_hash ) );
		const auto holding_duck = ( buttons.value & cstypes::command_buttons::in_duck ) != 0;
		const auto mins = memory::read<math::vector3>( local.pawn + SCHEMA( "C_BaseModelEntity", "m_Collision"_hash ) + SCHEMA( "CCollisionProperty", "m_vecMins"_hash ) );
		auto maxs = memory::read<math::vector3>( local.pawn + SCHEMA( "C_BaseModelEntity", "m_Collision"_hash ) + SCHEMA( "CCollisionProperty", "m_vecMaxs"_hash ) );
		auto trace_origin = prestate.networked_origin;
		{
			if ( holding_duck && duck_amount > 0.0f )
			{
				const auto standing_height{ 72.0f };
				const auto duck_hull_diff = standing_height - maxs.z;
				trace_origin.z -= duck_hull_diff * 0.5f;
				maxs.z = standing_height;
			}
		}
		auto trace_mask{ 0ull };
		{
			const auto pawn_ptr = memory::read<std::uintptr_t>( movement_services + 56 );
			trace_mask = memory::read<std::uintptr_t>( pawn_ptr + 0xd48 );
			if ( !pawn_ptr || ( memory::read<std::uint32_t>( pawn_ptr + 0x3f8 ) & 0x10 ) )
			{
				trace_mask |= 0x20;
			}
		}
		const auto filter = systems::g_tracing.make_player_movement_filter( local.pawn, trace_mask, 11 );
		const auto sv_gravity = CONVAR ("sv_gravity")->get<float>( );
		const auto sv_standable_normal = CONVAR ("sv_standable_normal")->get<float>( );
		const auto gravity_scale = memory::read<float>( local.pawn + SCHEMA( "C_BaseEntity", "m_flGravityScale"_hash ) );
		auto velocity = prestate.networked_velocity;
		velocity.z -= ( gravity_scale * sv_gravity * cstypes::tick_interval ) * 0.5f;
		math::vector3 trace_start = trace_origin;
		math::vector3 trace_end{};
		trace_end.x = trace_origin.x + velocity.x * cstypes::tick_interval;
		trace_end.y = trace_origin.y + velocity.y * cstypes::tick_interval;
		trace_end.z = trace_origin.z + velocity.z * cstypes::tick_interval;
		trace_end.z -= 2.0f;
		const auto result = systems::g_tracing.trace_player_bbox( trace_start, trace_end, { mins, maxs }, filter, movement_services );
		const auto valid_trace = ( result.fraction > 0.0f && result.fraction < 1.0f );
		if ( !valid_trace || result.normal.z < sv_standable_normal )
		{
			return;
		}
		const auto dot = velocity.x * result.normal.x + velocity.y * result.normal.y;
		this->m_active_this_tick = result.normal.z >= 0.98f || dot >= 0.0f;
		const auto when = std::clamp( result.fraction, 0.001f, 0.99f );
		this->m_landing_fraction = when;
		const auto base = cmd->csgo_user_cmd.mutable_base( );
		if ( !base )
		{
			return;
		}
		if (result.normal.z < 0.985f)
		{
			this->m_active_this_tick = false;
		}
		const auto subtick_moves = base->mutable_subtick_moves( );
		if ( const auto duck_down = systems::g_input.acquire_subtick_step( subtick_moves ) )
		{
			duck_down->set_button( cstypes::command_buttons::in_duck );
			duck_down->set_pressed( true );
			duck_down->set_when( 0.0f );
			duck_down->set_analog_forward_delta( 0.0f );
			duck_down->set_analog_left_delta( 0.0f );
		}
		if ( const auto duck_up = systems::g_input.acquire_subtick_step( subtick_moves ) )
		{
			duck_up->set_button( cstypes::command_buttons::in_duck );
			duck_up->set_pressed( false );
			duck_up->set_when( when );
			duck_up->set_analog_forward_delta( 0.0f );
			duck_up->set_analog_left_delta( 0.0f );
		}
		if ( const auto jump_up = systems::g_input.acquire_subtick_step( subtick_moves ) )
		{
			jump_up->set_button( cstypes::command_buttons::in_jump );
			jump_up->set_pressed( false );
			jump_up->set_when( when );
			jump_up->set_analog_forward_delta( 0.0f );
			jump_up->set_analog_left_delta( 0.0f );
		}
		if ( const auto jump_down = systems::g_input.acquire_subtick_step( subtick_moves ) )
		{
			jump_down->set_button( cstypes::command_buttons::in_jump );
			jump_down->set_pressed( true );
			jump_down->set_when( when );
			jump_down->set_analog_forward_delta( 0.0f );
			jump_down->set_analog_left_delta( 0.0f );
		}
	}
}
