#pragma once
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <utilities/math/math.hpp>

namespace movement_prediction {
	struct native_vector {
		int size{};
		void* elements{};
		unsigned capacity{};
		int flags{};
	};
	struct move_data {
		std::uint8_t flags{};
		int player_handle{};
		math::vector3 abs_viewangles{}, viewangles{}, last_movement_impulses{};
		float forward{}, left{}, up{};
		math::vector3 velocity{}, angles{}, input_rotated{};
		native_vector subticks{}, attacks{};
		bool has_subticks{};
		float weapon_switch_time{};
		native_vector touches{};
		math::vector3 collision_normal{}, ground_normal{}, abs_origin{};
		int tick{}, target_tick{};
		float start_fraction{}, end_fraction{};
		math::vector3 wish_velocity{}, old_angles{}, walk_wish_velocity{}, acceleration{}, frame_delta{};
		float max_speed{}, client_max_speed{}, friction_deceleration{};
		float pre_air_position_z{}, pre_air_velocity_z{}, pre_air_acceleration_z{};
		bool in_air{}, gamecode_move_player{}, in_setup_move{};
		void reset( ) {
			const auto saved_subticks = subticks, saved_attacks = attacks, saved_touches = touches;
			*this = {};
			subticks = saved_subticks; subticks.size = 0;
			attacks = saved_attacks; attacks.size = 0;
			touches = saved_touches; touches.size = 0;
			if ( !touches.elements ) touches.flags = 0x80;
		}
	};
	static_assert( sizeof( native_vector ) == 24 );
	static_assert( offsetof( move_data, player_handle ) == 4 );
	static_assert( offsetof( move_data, tick ) == 212 );
	static_assert( offsetof( move_data, target_tick ) == 216 );
	static_assert( offsetof( move_data, pre_air_position_z ) == 300 );
	static_assert( offsetof( move_data, pre_air_velocity_z ) == 304 );
	static_assert( offsetof( move_data, pre_air_acceleration_z ) == 308 );

	struct prediction_context {
		int slot_state{}, slot{}, spectating{}, state{};
		void* unknown{};
		std::uintptr_t controller{};
		std::byte padding0[16]{};
		std::int16_t dirty_count{}, dirty_capacity{};
		int padding1{};
		void* dirty_data{};
		std::int16_t padding2{}, bone_flag{};
		int field{}, predictable_count{}, padding3{};
		void* predictables{};
		std::byte padding4[24]{};
		float error_time{};
		int error_ticks{}, user_errors{}, errors{}, last_executed{}, first_predicted{}, last_predicted{};
		float predicted_view[3]{};
		int intermediate_command{}, padding5{}, data_count{}, padding6{};
		void* data{};
		int data_max{}, padding7{};
	};
	static_assert( offsetof( prediction_context, controller ) == 0x18 );
	static_assert( offsetof( prediction_context, last_executed ) == 0x80 );
	static_assert( sizeof( prediction_context ) == 0xB8 );

	inline float next_jump_fraction( int last_press_tick, float last_press_fraction, int world_tick, float penalty_seconds ) {
		const auto fraction = float( last_press_tick - world_tick ) + last_press_fraction + penalty_seconds * 64.0f;
		return (std::max)( 0.0f, ( std::floor( fraction * 64.0f ) + 1.0f ) / 64.0f );
	}
	inline std::optional<float> jump_when( int command_tick, int ground_tick, float ground_fraction,
		int landed_tick, float landed_fraction, float next_allowed ) {
		if ( !std::isfinite( next_allowed ) || next_allowed >= 1.0f ) return std::nullopt;
		if ( ground_tick == command_tick && ground_fraction == 0.0f ) {
			landed_tick = command_tick;
			landed_fraction = 0.0f;
		} else if ( landed_tick < command_tick && ground_tick == command_tick ) {
			landed_tick = command_tick;
			landed_fraction = ground_fraction;
		}
		if ( landed_tick != command_tick || !std::isfinite( landed_fraction ) || landed_fraction < 0.0f || landed_fraction >= 1.0f )
			return std::nullopt;
		return (std::max)( landed_fraction, next_allowed );
	}
}
