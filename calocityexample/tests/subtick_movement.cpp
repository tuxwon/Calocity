#include <core/features/movement/subtick_strafe_math.hpp>
#include <utilities/input_camera.hpp>
#include <array>
#include <cmath>
#include <iostream>
#include <stdexcept>
#include "strafe_reference.hpp"

namespace {
	void require( bool condition, const char* message ) {
		if ( !condition ) throw std::runtime_error( message );
	}
	bool near( float a, float b ) { return std::abs( a - b ) < 0.0001f; }
}

int main( ) {
	using namespace features::movement::subtick_strafe_math;
	try {
		require( available_steps( 0, false ) == 32 && available_steps( 30, true ) == 1 &&
			available_steps( 31, true ) == 0 && available_steps( 32, false ) == 0,
			"subtick budget overwrote existing actions or shot reservation" );
		require( sample_count( 0, false ) == 8 && sample_count( 2, true ) == 8 &&
			sample_count( 30, true ) == 1 && sample_count( 31, true ) == 0 &&
			sample_count( 0, false, 63.0f / 64 ) == 1 && sample_count( 0, false, 1.0f ) == 0,
			"strafe sample budget must bound engine work and retain action capacity" );
		for (int grid = 0; grid < 128; ++grid) {
			const auto start = float(grid) / 128;
			const auto count = sample_count( 0, false, start );
			float duration{};
			for (int i = 0; i < count; ++i) {
				const auto when = sample_fraction( start, i, count );
				const auto next = sample_fraction( start, i + 1, count );
				const auto dt = std::nearbyint( next * 64 ) - std::nearbyint( when * 64 );
				require( when >= start && when < 1.0f && dt > 0, "sample has no native simulation time" );
				duration += dt;
			}
			require( near( duration, 64 - std::nearbyint( start * 64 ) ), "sample schedule lost airborne time" );
		}
		const parameters config{ 250.0f, 12.0f, 30.0f, 800.0f, 60.0f, false };
		const state normal{ 250.0f, 0.0f, -20.0f, 1.0f };
		require( adaptive_sample_count( 0, true, 0.0f, normal, config ) == 24,
			"normal-server acceleration must not use the regressed eight-sample cap" );
		// Compare the optimized vector solver with the original trigonometric
		// solver, independently of adaptive sampling and on the same time spans.
		for ( const bool quantize : { false, true } )
		for ( const float speed : { 0.0f, 0.05f, 5.0f, 30.0f, 250.0f, 1000.0f } )
		for ( const float yaw : { -179.0f, -90.0f, 0.0f, 45.0f, 179.0f } )
		for ( const float target : { -180.0f, -90.0f, -0.05f, 0.0f, 0.05f, 90.0f, 180.0f } ) {
			auto physics = config;
			physics.quantize = quantize;
			constexpr float radians = std::numbers::pi_v<float> / 180.0f;
			state expected{ speed * std::cos( yaw * radians ), speed * std::sin( yaw * radians ), 120.0f, 0.25f, 12.0f };
			auto actual = expected;
			const auto old = strafe_reference::reference_advance( expected, physics, target, 135.0f, 0.0f, .125f );
			const auto value = advance( actual, physics, make_directions( target, 135.0f ), 0.0f, .125f );
			require( std::abs( actual.velocity_x - expected.velocity_x ) < .001f &&
				std::abs( actual.velocity_y - expected.velocity_y ) < .001f &&
				std::abs( value.forward - old.forward ) < .0001f && std::abs( value.left - old.left ) < .0001f &&
				std::abs( std::remainder( value.yaw_delta - old.yaw_delta, 360.0f ) ) < .001f,
				"optimized solver changed original movement direction or acceleration" );
		}
		// A full jump must retain at least 99% of the original squared-speed gain.
		// Checking only that speed increased allowed the previous regression.
		for ( const bool quantize : { false, true } )
		for ( const float acceleration : { 12.0f, 100.0f, 1000.0f } )
		for ( const float speed : { 0.0f, 20.0f, 250.0f, 1000.0f } )
		for ( const float stamina : { 0.0f, 20.0f } ) {
			auto physics = config;
			physics.air_accelerate = acceleration;
			physics.quantize = quantize;
			state original{ speed, 0.0f, 240.0f, 1.0f, stamina };
			auto adaptive = original;
			for ( int tick = 0; tick < 40; ++tick ) {
				const auto count = adaptive_sample_count( tick == 0 ? 2 : 0, true, 0.0f, adaptive, physics );
				const auto dense = available_steps( tick == 0 ? 2 : 0, true );
				const auto direction = make_directions( 0.0f, 135.0f );
				for ( int i = 0; i < dense; ++i )
					strafe_reference::reference_advance( original, physics, 0.0f, 135.0f,
						float(i) / dense, float(i + 1) / dense );
				for ( int i = 0; i < count; ++i )
					advance( adaptive, physics, direction, sample_fraction( 0.0f, i, count ), sample_fraction( 0.0f, i + 1, count ) );
			}
			const auto previous_gain = original.velocity_x * original.velocity_x + original.velocity_y * original.velocity_y - speed * speed;
			const auto current_gain = adaptive.velocity_x * adaptive.velocity_x + adaptive.velocity_y * adaptive.velocity_y - speed * speed;
			require( current_gain >= previous_gain * .99f - .1f, "adaptive sampling regressed original jump acceleration" );
		}
		state stopped{};
		const auto first = advance( stopped, config, 0.0f, 0.0f, 0.0f, 1.0f / 32.0f );
		require( near( stopped.velocity_x, 1.46484375f ) && near( stopped.velocity_y, 0.0f ),
			"air acceleration does not match the reference 1/64 fraction grid" );
		require( near( stopped.velocity_z, -0.390625f ) && near( stopped.stamina, 0.0f ), "gravity or stamina bounds" );
		require( near( first.forward, 1.0f ) && near( first.left, 0.0f ), "forward wish" );
		state rotated{};
		const auto strafe = advance( rotated, config, 0.0f, 90.0f, 0.0f, 1.0f / 32.0f );
		require( near( strafe.forward, 0.0f ) && near( strafe.left, -1.0f ),
			"movement did not rotate into anti-aim command frame" );
		state exhausted{};
		exhausted.stamina = 100.0f;
		exhausted.velocity_z = 100.0f;
		advance( exhausted, config, 0.0f, 0.0f, 0.0f, 1.0f / 32.0f );
		require( near( exhausted.velocity_x, 0.0f ) && near( exhausted.friction, 0.25f ) &&
			exhausted.stamina < 100.0f, "stamina recovery or ascent friction" );

		for ( const bool quantize : { false, true } ) {
			auto physics = config;
			physics.quantize = quantize;
			state flight{ 250.0f, 0.0f, -10.0f, 1.0f, 0.0f, 0.2f, -0.3f };
			float forward = flight.forward, left = flight.left, yaw = 0.0f;
			const auto count = sample_count( 0, true );
			for ( int i = 0; i < count; ++i ) {
				const auto step = advance( flight, physics, 0.0f, 180.0f,
					sample_fraction( 0.0f, i, count ), sample_fraction( 0.0f, i + 1, count ) );
				forward += step.forward_delta;
				left += step.left_delta;
				yaw += step.yaw_delta;
				require( step.when >= 0.0f && step.when < 1.0f &&
					std::isfinite( step.yaw_delta ) && std::abs( step.forward ) <= 1.0f && std::abs( step.left ) <= 1.0f,
					"invalid or unbounded movement sample" );
				require( near( forward, step.forward ) && near( left, step.left ) && near( yaw, flight.yaw_delta ),
					"subtick deltas failed to reconstruct movement/yaw" );
			}
			require( std::hypot( flight.velocity_x, flight.velocity_y ) > 250.0f, "strafe did not gain speed" );
			if ( !quantize ) require( near( yaw, 0.0f ), "analog mode changed view yaw" );
		}

		alignas( math::vector3 ) std::array<std::byte, 0x700> input{};
		auto& camera = *reinterpret_cast<math::vector3*>( input.data( ) + input_camera::live_angles_offset );
		camera = { 12.0f, 30.0f, 0.0f };
		math::vector3 command{ 89.0f, -150.0f, 0.0f }, queued{ 20.0f, 40.0f, 0.0f };
		int calls{};
		input_camera::preserve_live_view( camera, [&] {
			++calls;
			camera = command;
			queued.y = 50.0f;
		} );
		require( calls == 1 && near( camera.x, 12.0f ) && near( camera.y, 30.0f ), "anti-aim leaked into live camera" );
		require( near( command.x, 89.0f ) && near( queued.y, 50.0f ), "camera restore overwrote command or queued input" );
		camera.x += 3.0f;
		input_camera::preserve_live_view( camera, [&] { camera = command; } );
		require( near( camera.x, 15.0f ), "camera restoration locked out subsequent mouse input" );
		std::cout << "PASS: adaptive acceleration retention, optimized/reference solver equivalence, subtick budget, "
			"rotated/quantized movement, delta replay and live camera isolation\n";
	} catch ( const std::exception& error ) {
		std::cerr << error.what( ) << '\n';
		return 1;
	}
	return 0;
}
