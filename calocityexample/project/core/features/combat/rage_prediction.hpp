#pragma once
#include <utilities/math/math.hpp>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <limits>
#include <optional>

namespace features::combat::rage_prediction {
inline constexpr float tick_interval = 1.f / 64.f;
inline constexpr std::uint32_t grounded = 1u;

struct state {
	math::vector3 origin{}, velocity{}, view_offset{};
	int tick{};
	float fraction{};
	std::uint32_t flags{};
	float stamina{}, duck_amount{}, accuracy_penalty{};
};
struct parameters {
	float friction{5.2f}, stop_speed{80.f}, acceleration{5.5f};
	// Already includes the ground weapon/scoped/duck acceleration scaling.
	float acceleration_base{250.f}, max_speed{250.f}, surface_friction{1.f};
	float stamina_recovery{60.f};
	float inaccuracy_stand{}, inaccuracy_crouch{}, inaccuracy_move{};
	float recovery_time{.4f}, recovery_log_factor{2.302585093f}, move_exponent{.25f};
	bool walking{}, scoped{};
	float scoped_max_speed{130.f};
	int max_ticks{16};
	float support_depth{2.f}, walkable_normal{.7f};
};
struct trace_result {
	float fraction{1.f};
	math::vector3 end{}, normal{};
	bool allsolid{}, valid{true};
};
struct result {
	state endpoint{};
	math::vector3 eye{};
	float inaccuracy{};
	int ticks{}, trace_calls{};
};

inline bool finite(const math::vector3& v) {
	return std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z);
}
inline float horizontal_speed(const math::vector3& v) { return std::hypot(v.x, v.y); }
inline float stance_target(const state& s, const parameters& p) {
	return (s.flags & 2u) ? p.inaccuracy_crouch : p.inaccuracy_stand;
}
inline float basic_accuracy(const state& s, const parameters& p) {
	const auto ratio = std::clamp((horizontal_speed(s.velocity) - p.max_speed * .34f) / (p.max_speed * .61f), 0.f, 1.f);
	const auto movement = p.walking || ratio == 0.f ? ratio : std::pow(ratio, p.move_exponent);
	return s.accuracy_penalty + p.inaccuracy_move * movement;
}

namespace detail {
inline bool valid(const state& s, const parameters& p) {
	const float values[]{s.fraction,s.stamina,s.duck_amount,s.accuracy_penalty,p.friction,p.stop_speed,p.acceleration,
		p.acceleration_base,p.max_speed,p.surface_friction,p.stamina_recovery,p.inaccuracy_stand,p.inaccuracy_crouch,
		p.inaccuracy_move,p.recovery_time,p.recovery_log_factor,p.move_exponent,p.scoped_max_speed,p.support_depth,p.walkable_normal};
	for (float v : values) if (!std::isfinite(v)) return false;
	return finite(s.origin) && finite(s.velocity) && finite(s.view_offset) && (s.flags & grounded) &&
		s.tick >= 0 && s.tick <= (std::numeric_limits<int>::max)() - 16 && s.fraction >= 0 && s.fraction < 1 &&
		s.stamina >= 0 && s.stamina <= 100 && s.duck_amount >= 0 && s.duck_amount <= 1 && s.accuracy_penalty >= 0 &&
		p.friction >= 0 && p.stop_speed >= 0 && p.acceleration >= 0 && p.acceleration_base > 0 && p.max_speed > 0 &&
		p.surface_friction >= 0 && p.stamina_recovery >= 0 && p.inaccuracy_stand >= 0 && p.inaccuracy_crouch >= 0 &&
		p.inaccuracy_move >= 0 && p.recovery_time > 0 && p.recovery_log_factor > 0 && p.move_exponent > 0 &&
		p.scoped_max_speed > 5 && p.max_ticks > 0 && p.max_ticks <= 16 && p.support_depth > 0 &&
		p.walkable_normal > 0 && p.walkable_normal <= 1;
}
inline bool valid(const trace_result& trace) {
	if (!trace.valid || trace.allsolid || !std::isfinite(trace.fraction) || trace.fraction < 0 || trace.fraction > 1 ||
		!finite(trace.end) || !finite(trace.normal)) return false;
	if (trace.fraction < 1) {
		const float length_squared = trace.normal.x * trace.normal.x + trace.normal.y * trace.normal.y + trace.normal.z * trace.normal.z;
		if (std::abs(length_squared - 1.f) > .02f) return false;
	}
	return true;
}
inline bool valid(const trace_result& trace,const math::vector3& start,const math::vector3& end) {
	if (!valid(trace)) return false;
	const float dx=trace.end.x-(start.x+(end.x-start.x)*trace.fraction);
	const float dy=trace.end.y-(start.y+(end.y-start.y)*trace.fraction);
	const float dz=trace.end.z-(start.z+(end.z-start.z)*trace.fraction);
	return dx*dx+dy*dy+dz*dz <= .015625f;
}
inline math::vector3 add(const math::vector3& a, const math::vector3& b) { return {a.x+b.x,a.y+b.y,a.z+b.z}; }
inline math::vector3 scaled(const math::vector3& a, float scale) { return {a.x*scale,a.y*scale,a.z*scale}; }
inline float dot(const math::vector3& a, const math::vector3& b) { return a.x*b.x+a.y*b.y+a.z*b.z; }
}

// Trace performs a world hull sweep using caller-captured player bounds/filter.
// No engine addresses, mutable game objects or command buffers enter the kernel.
template<class Trace>
std::optional<result> forecast(const state& initial, const parameters& p, Trace&& trace) {
	if (!detail::valid(initial,p)) return std::nullopt;
	result out{}; out.endpoint = initial;
	auto& s = out.endpoint;
	const auto support = [&]() {
		const math::vector3 end{s.origin.x,s.origin.y,s.origin.z-p.support_depth};
		++out.trace_calls;
		const auto hit = trace(s.origin,end);
		if (!detail::valid(hit,s.origin,end) || hit.fraction >= 1 || hit.normal.z < p.walkable_normal) return false;
		// Snap only within the bounded support probe; never step upward.
		if (hit.end.z > s.origin.z + .03125f || hit.end.z < end.z - .03125f) return false;
		s.origin = hit.end;
		s.velocity.z = 0;
		return true;
	};
	if (!support()) return std::nullopt;
	const auto completed = [&]() -> std::optional<result> {
		out.eye = detail::add(s.origin,s.view_offset);
		out.inaccuracy = basic_accuracy(s,p);
		return finite(out.eye) && std::isfinite(out.inaccuracy) && out.inaccuracy >= 0 ? std::optional<result>(out) : std::nullopt;
	};
	const auto target_speed = p.max_speed * .34f * .99f;
	if (horizontal_speed(s.velocity) <= target_speed) return completed();
	for (int tick = 0; tick < p.max_ticks; ++tick) {
		const float dt = (1.f - s.fraction) * tick_interval;
		const auto speed = horizontal_speed(s.velocity);
		if (!std::isfinite(speed)) return std::nullopt;
		const auto after_friction = (std::max)(0.f,speed - (std::max)(speed,p.stop_speed)*p.friction*p.surface_friction*dt);
		auto acceleration = p.acceleration;
		if (p.scoped && after_friction > p.scoped_max_speed-5.f)
			acceleration *= std::clamp(1.f-(after_friction-(p.scoped_max_speed-5.f))/5.f,0.f,1.f);
		const auto stamina_scale = std::clamp(1.f-s.stamina/100.f,0.f,1.f);
		const auto wish_speed = p.max_speed*stamina_scale*stamina_scale*(1.f-.66f*s.duck_amount);
		const auto wish_base_scale = (std::max)(250.f,wish_speed)/250.f;
		const auto brake = (std::min)(after_friction,acceleration*p.acceleration_base*wish_base_scale*p.surface_friction*dt);
		const auto remaining_speed = (std::max)(0.f,after_friction-brake);
		if (speed > 0) { s.velocity.x *= remaining_speed/speed; s.velocity.y *= remaining_speed/speed; }
		s.velocity.z = 0;
		float remaining_time = dt;
		bool moved = remaining_speed <= .0001f;
		for (int bump=0; bump<4 && !moved; ++bump) {
			const auto end = detail::add(s.origin,detail::scaled(s.velocity,remaining_time));
			++out.trace_calls;
			const auto hit = trace(s.origin,end);
			if (!detail::valid(hit,s.origin,end)) return std::nullopt;
			s.origin = hit.end;
			if (hit.fraction >= 1) { moved=true; break; }
			// Steps and steep upward motion need the native movement solver.
			if (std::abs(hit.normal.z) > .01f) return std::nullopt;
			const auto into = detail::dot(s.velocity,hit.normal);
			if (into >= -.0001f) return std::nullopt;
			s.velocity.x -= hit.normal.x*into; s.velocity.y -= hit.normal.y*into;
			remaining_time *= 1.f-hit.fraction;
			moved = horizontal_speed(s.velocity) <= .0001f || remaining_time <= .000001f;
		}
		if (!moved || !finite(s.origin) || !finite(s.velocity) || !support()) return std::nullopt;
		s.stamina = (std::max)(0.f,s.stamina-p.stamina_recovery*dt);
		const auto stance = stance_target(s,p);
		s.accuracy_penalty = stance + (std::max)(0.f,s.accuracy_penalty-stance)*std::exp(-p.recovery_log_factor*dt/p.recovery_time);
		++s.tick; s.fraction=0; ++out.ticks;
		if (horizontal_speed(s.velocity) <= target_speed) return completed();
	}
	return std::nullopt;
}
}
