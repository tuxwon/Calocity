#pragma once
#include <algorithm>
#include <cmath>
#include <numbers>

namespace features::movement::subtick_strafe_math {
	struct parameters {
		float move_speed{}, air_accelerate{}, air_max_wishspeed{}, gravity{}, stamina_recovery{};
		bool quantize{};
	};
	struct state {
		float velocity_x{}, velocity_y{}, velocity_z{}, friction{ 1.0f }, stamina{};
		float forward{}, left{}, yaw_delta{};
		bool side_switch{};
	};
	struct sample {
		float when{}, forward{}, left{}, forward_delta{}, left_delta{}, yaw_delta{};
	};
	inline int available_steps( int existing, bool reserve_shot )
	{
		return std::clamp( 32 - std::clamp( existing, 0, 32 ) - int( reserve_shot ), 0, 32 );
	}
	// Start with a small budget; the physics-aware path increases it when that
	// would otherwise lose acceleration. Legacy fallbacks use this base budget.
	inline constexpr int minimum_samples{ 8 };
	inline int sample_count( int existing, bool reserve_shot, float start = 0.0f )
	{
		if ( !std::isfinite( start ) || start < 0.0f || start >= 1.0f ) return 0;
		const auto remaining = 64 - static_cast<int>( std::nearbyint( start * 64.0f ) );
		return std::min( { minimum_samples, available_steps( existing, reserve_shot ), remaining } );
	}
	// Keep the exact takeoff time, then use distinct boundaries on the engine's
	// 1/64 grid. Late jumps must not emit a full list of zero-duration samples.
	inline float sample_fraction( float start, int index, int count )
	{
		if ( index == 0 ) return start;
		const auto first = static_cast<int>( std::nearbyint( start * 64.0f ) );
		return float( first + ( 64 - first ) * index / count ) / 64.0f;
	}
	// Compare the attainable squared-speed gain against the original dense list.
	// A fixed count loses acceleration as each interval consumes more wishspeed.
	inline float speed_gain( const state& current, const parameters& config, float start, int count )
	{
		const auto remaining = 64 - static_cast<int>( std::nearbyint( start * 64 ) );
		const auto end_vertical = current.velocity_z - config.gravity * float( remaining ) / 4096.0f;
		const auto low = std::min( current.velocity_z, end_vertical );
		const auto high = std::max( current.velocity_z, end_vertical );
		const auto same_friction = ( current.friction == 1.0f && ( high <= 0.0f || low > 140.0f ) ) ||
			( current.friction == 0.25f && low > 0.0f && high <= 140.0f );
		if ( current.stamina <= 0.0f && same_friction ) {
			// Uniform state needs only the two possible grid interval lengths.
			// Avoid replaying every candidate just to choose a sample budget.
			const auto cap = std::min( config.move_speed, config.air_max_wishspeed );
			const auto per_grid = config.air_accelerate * config.move_speed * current.friction / 4096.0f;
			auto gain = [&]( int grids ) {
				const auto acceleration = std::clamp( per_grid * grids, 0.0f, cap );
				return acceleration * ( 2.0f * cap - acceleration );
			};
			const auto grids = remaining / count;
			const auto longer = remaining % count;
			return float( count - longer ) * gain( grids ) + float( longer ) * gain( grids + 1 );
		}
		auto vertical = current.velocity_z;
		auto friction = current.friction;
		auto stamina = current.stamina;
		float result{};
		for ( int i = 0; i < count; ++i ) {
			const auto when = sample_fraction( start, i, count );
			const auto next = sample_fraction( start, i + 1, count );
			const auto dt = ( std::nearbyint( next * 64 ) - std::nearbyint( when * 64 ) ) / 4096.0f;
			const auto scale = std::clamp( 1.0f - stamina / 100.0f, 0.0f, 1.0f );
			const auto wish = config.move_speed * scale * scale;
			const auto cap = std::min( wish, config.air_max_wishspeed );
			const auto acceleration = std::clamp( config.air_accelerate * wish * friction * dt, 0.0f, cap );
			result += acceleration * ( 2.0f * cap - acceleration );
			vertical -= config.gravity * dt;
			friction = vertical > 0.0f && vertical <= 140.0f ? 0.25f : 1.0f;
			stamina = std::max( 0.0f, stamina - config.stamina_recovery * dt );
		}
		return result;
	}
	inline int adaptive_sample_count( int existing, bool reserve_shot, float start,
		const state& current, const parameters& config )
	{
		if ( !std::isfinite( start ) || start < 0.0f || start >= 1.0f ) return 0;
		const auto limit = std::min( available_steps( existing, reserve_shot ),
			64 - static_cast<int>( std::nearbyint( start * 64 ) ) );
		if ( limit <= minimum_samples ) return limit;
		// Below the wishspeed cap, target alignment also controls the gain. Keep
		// the original density there instead of using the optimal-speed estimate.
		if ( std::hypot( current.velocity_x, current.velocity_y ) <= config.air_max_wishspeed ) return limit;
		const auto reference = speed_gain( current, config, start, limit );
		for ( const int count : { 8, 12, 16, 24 } )
			if ( count < limit && speed_gain( current, config, start, count ) >= reference * 0.99f ) return count;
		return limit;
	}
	struct directions {
		float target_x{}, target_y{}, command_x{}, command_y{}, target_yaw{}, command_yaw{};
	};
	inline directions make_directions( float target_yaw, float command_yaw )
	{
		constexpr float radians = std::numbers::pi_v<float> / 180.0f;
		return { std::cos( target_yaw * radians ), std::sin( target_yaw * radians ),
			std::cos( command_yaw * radians ), std::sin( command_yaw * radians ), target_yaw, command_yaw };
	}
	// Adapted from Reverie CMovement::AirStrafer, including its 1/64 fraction grid.
	inline sample advance( state& current, const parameters& config, const directions& direction,
		float when, float next_when )
	{
		constexpr float degrees = 180.0f / std::numbers::pi_v<float>;
		const auto dt = ( std::nearbyint( next_when * 64.0f ) - std::nearbyint( when * 64.0f ) ) / 4096.0f;
		const auto stamina_scale = std::clamp( 1.0f - current.stamina / 100.0f, 0.0f, 1.0f );
		const auto wish_speed = config.move_speed * stamina_scale * stamina_scale;
		const auto capped_speed = std::min( wish_speed, config.air_max_wishspeed );
		const auto acceleration = config.air_accelerate * wish_speed * current.friction * dt;
		const auto speed = std::sqrt( current.velocity_x * current.velocity_x + current.velocity_y * current.velocity_y );
		auto wish_x = direction.target_x;
		auto wish_y = direction.target_y;
		if ( speed > 0.1f ) {
			const auto cosine = ( capped_speed - acceleration ) / speed;
			if ( cosine < 1.0f ) {
				const auto cross = current.velocity_x * direction.target_y - current.velocity_y * direction.target_x;
				const auto dot = current.velocity_x * direction.target_x + current.velocity_y * direction.target_y;
				const auto aligned = dot > 0.0f && std::abs( cross ) < speed * 0.0017453284f;
				auto positive = aligned ? current.side_switch : cross > 0.0f;
				if ( dot < 0.0f && std::abs( cross ) < speed * 0.000001f ) {
					const auto velocity_yaw = std::atan2( current.velocity_y, current.velocity_x ) * degrees;
					positive = std::remainder( direction.target_yaw - velocity_yaw, 360.0f ) > 0.0f;
				}
				const auto c = std::clamp( cosine, 0.0f, 1.0f );
				const auto s = std::sqrt( std::max( 0.0f, 1.0f - c * c ) ) * ( positive ? 1.0f : -1.0f );
				wish_x = ( current.velocity_x * c - current.velocity_y * s ) / speed;
				wish_y = ( current.velocity_y * c + current.velocity_x * s ) / speed;
			}
		}
		const auto add_speed = capped_speed - current.velocity_x * wish_x - current.velocity_y * wish_y;
		if ( add_speed > 0.0f ) {
			const auto gain = std::min( acceleration, add_speed );
			current.velocity_x += wish_x * gain;
			current.velocity_y += wish_y * gain;
		}
		const auto yaw_delta = config.quantize ? std::remainder(
			std::atan2( wish_y, wish_x ) * degrees - std::remainder( direction.command_yaw, 360.0f ), 360.0f ) : 0.0f;
		auto forward = config.quantize ? 1.0f : std::clamp( direction.command_x * wish_x + direction.command_y * wish_y, -1.0f, 1.0f );
		auto left = config.quantize ? 0.0f : std::clamp( direction.command_x * wish_y - direction.command_y * wish_x, -1.0f, 1.0f );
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
	inline sample advance( state& current, const parameters& config, float target_yaw,
		float command_yaw, float when, float next_when )
	{
		return advance( current, config, make_directions( target_yaw, command_yaw ), when, next_when );
	}
}
