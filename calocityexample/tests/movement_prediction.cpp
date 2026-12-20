#include <Windows.h>
#include <utilities/movement_prediction.hpp>
#include <utilities/subtick_steps.hpp>
#include <array>
#include <iostream>
#include <stdexcept>

namespace {
	void require( bool condition, const char* message ) { if ( !condition ) throw std::runtime_error( message ); }
	bool approximately( float a, float b ) { return std::abs( a - b ) < 0.0001f; }
	struct step_message {
		std::array<std::byte, proto::message_impl_offset> header{};
		proto::subtick_move_step value{};
	};
	struct step_rep { int capacity{ 32 }; void* elements[32]{}; };
	struct command_fixture {
		proto::base_usercmd_pb base{};
		std::array<step_message, 32> messages{};
		step_rep rep{};
		command_fixture( bool buttons_only = false ) {
			base.m_subtick_moves.m_rep = reinterpret_cast<proto::repeated_ptr_field<proto::subtick_move_step>::rep_t*>( &rep );
			base.m_subtick_moves.m_current_size = 32;
			base.m_subtick_moves.m_total_size = 32;
			for ( int i = 0; i < 32; ++i ) {
				rep.elements[i] = &messages[i];
				auto& step = messages[i].value;
				step.set_when( float( i ) / 32.0f );
				step.set_analog_forward_delta( 0.01f * i );
				step.set_analog_left_delta( -0.02f * i );
				step.set_pitch_delta( 0.03f * i );
				step.set_yaw_delta( -0.04f * i );
				if ( buttons_only || i == 3 || i == 12 || i == 20 ) {
					step.set_button( 2 ); step.set_pressed( i % 2 != 0 );
				}
			}
		}
		std::array<float, 4> totals( ) {
			std::array<float, 4> result{};
			for ( int i = 0; i < base.subtick_moves_size( ); ++i ) {
				const auto step = base.mutable_subtick_moves( i );
				result[0] += step->m_analog_forward_delta; result[1] += step->m_analog_left_delta;
				result[2] += step->m_pitch_delta; result[3] += step->m_yaw_delta;
			}
			return result;
		}
	};
}
int main( ) {
	try {
		using namespace movement_prediction;
		require( approximately( next_jump_fraction( 100, 0.25f, 110, 0.1f ), 0.0f ), "expired jump cooldown" );
		require( approximately( next_jump_fraction( 100, 0.25f, 106, 0.1f ), 42.0f / 64.0f ), "fractional jump cooldown" );
		require( approximately( next_jump_fraction( 100, 0.5f, 100, 0.0f ), 33.0f / 64.0f ), "strict next-fraction boundary" );
		require( jump_when( 100, 100, 0.0f, 99, 0.75f, 0.0f ) == 0.0f, "takeoff delayed by a tick" );
		require( jump_when( 100, 100, 0.0f, 99, 0.75f, 0.25f ) == 0.25f, "ground jump ignored cooldown" );
		require( jump_when( 100, -1, 0.0f, 100, 0.28f, 0.0f ) == 0.28f, "engine landing fraction rounded or delayed" );
		require( jump_when( 100, 100, 0.375f, 99, 0.0f, 0.0f ) == 0.375f, "ground contact fallback" );
		require( !jump_when( 100, -1, 0.0f, 99, 0.5f, 0.0f ), "stale landing reused" );
		require( !jump_when( 100, -1, 0.0f, 100, 1.0f, 0.0f ), "end-of-tick landing moved into wrong command" );
		require( !jump_when( 100, 100, 0.0f, 100, 0.0f, 1.0f ), "cooldown beyond command was ignored" );

		move_data data{};
		data.subticks = { 17, reinterpret_cast<void*>( 0x1000 ), 32, 0x40 };
		data.attacks = { 2, reinterpret_cast<void*>( 0x2000 ), 8, 0x10 };
		data.touches = { 4, reinterpret_cast<void*>( 0x3000 ), 16, 0x20 };
		data.velocity = { 1.0f, 2.0f, 3.0f }; data.tick = 100; data.end_fraction = 0.5f;
		data.reset( );
		require( data.subticks.size == 0 && data.subticks.elements == reinterpret_cast<void*>( 0x1000 ) && data.subticks.capacity == 32,
			"move reset lost engine-owned subtick storage" );
		require( data.attacks.size == 0 && data.touches.size == 0 && data.touches.flags == 0x20 && data.tick == 0 && data.velocity.x == 0.0f,
			"move reset retained command state or changed live storage flags" );
		move_data empty{}; empty.reset( );
		require( empty.touches.flags == 0x80, "empty touch list allocation policy" );

		command_fixture command;
		const auto before = command.totals( );
		require( subtick_steps::reserve( &command.base, 3, 0.5f ), "full strafer list blocked landing release/press and shot" );
		require( command.base.subtick_moves_size( ) == 29, "incorrect action reservation size" );
		const auto after = command.totals( );
		for ( int i = 0; i < 4; ++i ) require( approximately( before[i], after[i] ), "reservation changed accumulated movement/angles" );
		for ( int protected_index : { 0, 3, 12, 15, 16, 20 } ) {
			bool found{};
			for ( int i = 0; i < command.base.subtick_moves_size( ); ++i ) found |= command.rep.elements[i] == &command.messages[protected_index];
			require( found, "reservation deleted a button or landing-boundary sample" );
		}
		command_fixture buttons( true );
		require( !subtick_steps::reserve( &buttons.base, 2, 0.5f ) && buttons.base.subtick_moves_size( ) == 32,
			"reservation discarded a button event" );
		std::cout << "PASS: engine movement layout/reset, jump cooldown, takeoff/landing timing and lossless subtick reservation\n";
	} catch ( const std::exception& error ) { std::cerr << error.what( ) << '\n'; return 1; }
	return 0;
}
