#pragma once
// Original angle-based solver retained as an independent regression oracle.
#include <core/features/movement/subtick_strafe_math.hpp>
namespace strafe_reference {
using namespace features::movement::subtick_strafe_math;
	inline sample reference_advance( state& current, const parameters& config, float target_yaw,
		float command_yaw, float when, float next_when )
	{
		constexpr float radians = std::numbers::pi_v<float> / 180.0f;
		constexpr float degrees = 180.0f / std::numbers::pi_v<float>;
		const auto dt = ( std::nearbyint( next_when * 64.0f ) - std::nearbyint( when * 64.0f ) ) / 4096.0f;
		const auto stamina_scale = std::clamp( 1.0f - current.stamina / 100.0f, 0.0f, 1.0f );
		const auto wish_speed = config.move_speed * stamina_scale * stamina_scale;
		const auto capped_speed = std::min( wish_speed, config.air_max_wishspeed );
		const auto acceleration = config.air_accelerate * wish_speed * current.friction * dt;
		const auto speed = std::hypot( current.velocity_x, current.velocity_y );
		const auto velocity_yaw = std::atan2( current.velocity_y, current.velocity_x ) * degrees;
		const auto delta = std::remainder( target_yaw - velocity_yaw, 360.0f );
		auto wish_yaw = target_yaw;
		if ( speed > 0.1f ) {
			const auto cosine = ( capped_speed - acceleration ) / speed;
			if ( cosine < 1.0f ) {
				const auto ideal = std::acos( std::clamp( cosine, 0.0f, 1.0f ) ) * degrees;
				const auto positive = std::abs( delta ) < 0.1f ? current.side_switch : delta > 0.0f;
				wish_yaw = velocity_yaw + ( positive ? ideal : -ideal );
			}
		}
		const auto wish_x = std::cos( wish_yaw * radians );
		const auto wish_y = std::sin( wish_yaw * radians );
		const auto add_speed = capped_speed - current.velocity_x * wish_x - current.velocity_y * wish_y;
		if ( add_speed > 0.0f ) {
			const auto gain = std::min( acceleration, add_speed );
			current.velocity_x += wish_x * gain;
			current.velocity_y += wish_y * gain;
		}
		const auto move_yaw = config.quantize ? std::remainder( command_yaw, 360.0f ) : wish_yaw;
		const auto yaw_delta = config.quantize ? std::remainder( wish_yaw - move_yaw, 360.0f ) : 0.0f;
		const auto rotation = ( command_yaw - std::remainder( move_yaw, 360.0f ) ) * radians;
		auto forward = std::clamp( std::cos( rotation ), -1.0f, 1.0f );
		auto left = std::clamp( -std::sin( rotation ), -1.0f, 1.0f );
		if ( std::abs( forward ) < 0.001f ) forward = 0.0f;
		if ( std::abs( left ) < 0.001f ) left = 0.0f;
		const sample result{ when, forward, left, forward - current.forward, left - current.left,
			yaw_delta - current.yaw_delta };
		current.forward = forward;
		current.left = left;
		current.yaw_delta = yaw_delta;
		current.velocity_z -= config.gravity * dt;
		current.friction = current.velocity_z > 0.0f && current.velocity_z <= 140.0f ? 0.25f : 1.0f;
		current.stamina = std::max( 0.0f, current.stamina - config.stamina_recovery * dt );
		current.side_switch = !current.side_switch;
		return result;
	}
}
