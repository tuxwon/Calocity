#pragma once
#include <utilities/math/math.hpp>
#include <utilities/cstypes.hpp>
#include <algorithm>
#include <cmath>
#include <numbers>
#include <array>

namespace air_stop {
	inline bool should_brake( bool enabled, bool scout, bool on_ground, bool ready, bool target,
		bool shot_viable, float speed )
	{
		// Keep ownership below accurate speed as well: neutral input must not be
		// replaced by strafing on the next command. Hitchance does not own movement.
		(void)shot_viable;
		return enabled && scout && !on_ground && ready && target && std::isfinite( speed ) && speed >= 0;
	}
	struct result { math::vector2 movement{}; math::vector3 velocity{}; float yaw_delta{}, stop_fraction{1}; bool valid{}; };
	inline result counter_move( const math::vector3& velocity, float command_yaw, float move_speed,
		float acceleration, float friction, bool quantized = false, float duration = 1.f, float accurate_speed = -1.f,
		float max_wishspeed = 30.f )
	{
		result out{}; out.velocity = velocity;
		if ( !std::isfinite( velocity.x ) || !std::isfinite( velocity.y ) || !std::isfinite( velocity.z ) ||
			!std::isfinite( command_yaw ) || !std::isfinite( move_speed ) || !std::isfinite( acceleration ) ||
			!std::isfinite( friction ) || !std::isfinite(duration) || duration <= 0 || duration > 1 ||
			!std::isfinite(accurate_speed) || !std::isfinite(max_wishspeed) || max_wishspeed <= 0 ||
			move_speed <= 0 || acceleration <= 0 || friction <= 0 ) return out;
		if (accurate_speed < 0) accurate_speed = move_speed * .34f * .99f;
		const auto full_gain = acceleration * move_speed * friction * cstypes::tick_interval;
		const auto speed = std::hypot( velocity.x, velocity.y );
		if (!std::isfinite(full_gain) || full_gain <= 0 || !std::isfinite(speed)) return out;
		out.valid = true;
		out.stop_fraction = duration;
		if ( speed <= accurate_speed || speed <= .001f ) return out;
		// nwcs2 +45BBE0: reduce only the excess over max_speed * .34 * .99.
		// No ground friction or attempt to force a stationary airborne player.
		const auto magnitude = (std::min)( 1.0f, (speed - accurate_speed) / (full_gain * duration) );
		const auto x = -velocity.x / speed, y = -velocity.y / speed;
		const auto yaw = std::remainder( command_yaw, 360.0f ) * std::numbers::pi_v<float> / 180.0f;
		out.movement = { magnitude * ( x * std::cos( yaw ) + y * std::sin( yaw ) ),
			magnitude * ( y * std::cos( yaw ) - x * std::sin( yaw ) ) };
		auto gain = (std::min)( speed, full_gain * magnitude * duration );
		if (quantized) {
			// Use full forward input in the counter-velocity yaw, then release it
			// on the native timing grid when only part of a tick is needed.
			// Recovered path uses full counter-input for quantized movement. Keep
			// a timed release only when custom acceleration could reverse velocity.
			out.stop_fraction = full_gain * duration > speed ?
				(std::min)(duration, std::floor(speed / full_gain * 64.f) / 64.f) : duration;
			out.movement = {out.stop_fraction > 0 ? 1.f : 0.f, 0};
			out.yaw_delta = out.stop_fraction > 0 ? std::remainder(std::atan2(y, x) * 180.f / std::numbers::pi_v<float> - command_yaw, 360.f) : 0;
			gain = (std::min)(speed, full_gain * out.stop_fraction);
		}
		out.velocity.x += x * gain; out.velocity.y += y * gain;
		return out;
	}
	struct sample { float when{}; math::vector2 movement{}; float yaw{}; };
	struct plan { std::array<sample, 4> samples{}; int count{}; math::vector3 velocity{}; bool valid{}; };
	inline plan make_plan(const math::vector3& velocity, float yaw, float max_speed, float acceleration,
		float friction, bool quantized, float stamina, float duck_amount, float gravity,
		float stamina_recovery = 60.f, float max_wishspeed = 30.f)
	{
		plan out{}; out.velocity = velocity;
		if (!std::isfinite(stamina) || !std::isfinite(duck_amount) || !std::isfinite(gravity) || gravity <= 0 ||
			!std::isfinite(stamina_recovery) || stamina_recovery < 0) return out;
		// The recovered air branch splits at the first native grid point after
		// the apex, then recalculates stamina and acceleration for the remainder.
		float apex = 1.f;
		if (velocity.z > 0 && velocity.z < gravity * cstypes::tick_interval)
			apex = std::ceil(velocity.z / (gravity * cstypes::tick_interval) * 64.f) / 64.f;
		const int segments = apex < 1.f ? 2 : 1;
		for (int i = 0; i < segments; ++i) {
			const float start = i ? apex : 0.f, duration = i ? 1.f - apex : apex;
			const auto scale = std::clamp(1.f - stamina / 100.f, 0.f, 1.f);
			const auto move_speed = max_speed * scale * scale * (1.f - .66f * std::clamp(duck_amount, 0.f, 1.f));
			const auto brake = counter_move(out.velocity, yaw, move_speed, acceleration, i ? 1.f : friction,
				quantized, duration, max_speed * .34f * .99f, max_wishspeed);
			if (!brake.valid) return out;
			out.samples[out.count++] = {start, brake.movement, brake.yaw_delta};
			if (brake.stop_fraction > 0 && brake.stop_fraction < duration)
				out.samples[out.count++] = {start + brake.stop_fraction, {}, 0};
			out.velocity = brake.velocity;
			stamina = (std::max)(0.f, stamina - stamina_recovery * duration * cstypes::tick_interval);
		}
		out.valid = true;
		return out;
	}
}
