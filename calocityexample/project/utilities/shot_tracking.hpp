#pragma once
#include <core/features/combat/nw_rage.hpp>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <limits>

namespace shot_tracking {
	inline constexpr auto no_match = (std::numeric_limits<std::size_t>::max)();
	inline constexpr float result_grace = 1.0f, retention = 3.0f;
	// Penetration and pellet events belong to one server event batch. Do not
	// keep an active impact open for the full late-hurt retention window.
	inline constexpr float impact_batch = .025f;
	struct geometry { systems::hitboxes::entry hitbox{}; systems::bones::data bone{}; bool valid{}; };
	template<class Shots> std::size_t match_command(const Shots& shots, int number) {
		if (number > 0) for (std::size_t i = 0; i < shots.size(); ++i) if (shots[i].command_number == number) return i;
		return no_match;
	}
	template<class Shot, class Logs> bool resolve_hurt(Shot& shot, Logs& logs) {
		const bool first = !shot.resolved;
		shot.resolved = true;
		std::erase_if(logs, [&](const auto& log) { return log.is_miss && log.shot_id == shot.id; });
		return first;
	}
	template<class Shot> bool recent( const Shot& shot, float now, float window = retention )
	{
		return std::isfinite( now ) && std::isfinite( shot.time ) && now - shot.time >= -0.05f &&
			now - (std::max)( { shot.time, shot.fire_time, shot.impact_time } ) <= window;
	}
	template<class Shot> bool aligned( const Shot& shot, const math::vector3& impact )
	{
		const auto origin = shot.server_shoot_position_confirmed ? shot.server_shoot_position : shot.shoot_position;
		const auto delta = impact - origin;
		if ( !features::combat::nw_rage::finite( delta ) || delta.length_sqr() < 1 ) return false;
		math::vector3 forward{};
		math::helpers::angle_vectors_left( shot.aim_angle, &forward );
		const auto cone = std::clamp( std::atan( (std::max)( 0.f, shot.predicted_inaccuracy ) +
			(std::max)( 0.f, shot.predicted_spread ) ) * 3.f + .035f, .035f, .5f );
		return forward.dot( delta.normalized() ) >= std::cos( cone );
	}
	template<class Shots> std::size_t match_fire( const Shots& shots, float now )
	{
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (!shots[i].server_confirmed && !shots[i].resolved && recent(shots[i], now) &&
				(!shots[i].impact_confirmed || now - shots[i].impact_time <= impact_batch)) return i;
		return no_match;
	}
	template<class Shots> std::size_t match_impact( const Shots& shots, std::uint64_t active, float now, const math::vector3& impact )
	{
		// A local weapon_fire establishes the fire identity even when the bullet
		// misses outside the predicted spread cone. Angle checks are only a
		// fallback when that independent acknowledgement was not delivered.
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (shots[i].id == active && recent(shots[i], now) &&
				now - (std::max)(shots[i].fire_time, shots[i].impact_time) <= impact_batch &&
				(shots[i].server_confirmed || aligned(shots[i], impact))) return i;
		for (bool confirmed : {true, false})
			for (std::size_t i = 0; i < shots.size(); ++i)
				if (!shots[i].resolved && !shots[i].impact_confirmed && shots[i].server_confirmed == confirmed &&
					recent(shots[i], now) && (confirmed || aligned(shots[i], impact))) return i;
		return no_match;
	}
	template<class Shots> std::size_t match_hurt( const Shots& shots, std::uint64_t active, float now,
		std::uintptr_t pawn, std::uintptr_t controller )
	{
		const auto same = [&](const auto& shot) { return (pawn && shot.victim_pawn == pawn) ||
			(controller && shot.victim_controller == controller); };
		// Fire/impact/hurt events are delivered in server order. Prefer the active
		// fire so a missed first bullet cannot consume the second bullet's hurt.
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (shots[i].id == active && same(shots[i]) && recent(shots[i], now) &&
				now - (std::max)(shots[i].fire_time, shots[i].impact_time) <= .25f) return i;
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (!shots[i].resolved && shots[i].server_confirmed && same(shots[i]) && recent(shots[i], now)) return i;
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (shots[i].id == active && same(shots[i]) && recent(shots[i], now)) return i;
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (!shots[i].resolved && same(shots[i]) && recent(shots[i], now)) return i;
		// A penetrating shot can damage another player. A confirmed hurt still
		// takes precedence over a predicted miss for that fire event.
		for (std::size_t i = 0; i < shots.size(); ++i)
			if (shots[i].id == active && shots[i].server_confirmed && shots[i].impact_confirmed &&
				now - shots[i].impact_time <= .25f && recent(shots[i], now)) return i;
		return no_match;
	}
	template<class Shot> void record_impact( Shot& shot, const math::vector3& point, float now )
	{
		const auto origin = shot.server_shoot_position_confirmed ? shot.server_shoot_position : shot.shoot_position;
		if (!shot.impact_confirmed || (point - origin).length_sqr() > (shot.impact_position - origin).length_sqr()) {
			shot.impact_position = point;
		}
		shot.impact_time = now; shot.impact_confirmed = true;
	}
	template<class Shot> bool reportable( const Shot& shot, float now )
	{
		// Either event independently proves that a bullet was fired. Requiring
		// both silently loses every miss when one event stream is unavailable.
		return !shot.resolved && !shot.miss_reported && (shot.server_confirmed || shot.impact_confirmed) &&
			std::isfinite(now) &&
			now - (std::max)(shot.fire_time, shot.impact_time) >= result_grace;
	}
	inline const char* deviation( const geometry& saved, const math::vector3& origin, const math::vector3& impact,
		const math::vector3& aim, float inaccuracy, float spread )
	{
		using namespace features::combat;
		if (!saved.valid || !nw_rage::finite(origin) || !nw_rage::finite(impact) || !nw_rage::finite(aim)) return "unknown";
		const nw_rage::prepared_hitbox shape(saved.hitbox, saved.bone);
		if (!shape.valid) return "unknown";
		const auto delta = impact - origin;
		const auto distance = delta.length();
		if (distance <= .1f) return "impact mismatch";
		math::vector3 forward{}; math::helpers::angle_vectors_left(aim, &forward);
		const auto direction = delta * (1.f / distance);
		const auto angle = std::acos(std::clamp(forward.dot(direction), -1.f, 1.f));
		const auto cone = (std::max)(std::atan((std::max)(0.f, inaccuracy) + (std::max)(0.f, spread)) * 3.f, .035f);
		if (angle > cone) return "impact mismatch";
		float ideal_fraction = 1, actual_fraction = 1;
		const auto range = (std::max)(8192.f, distance + 128.f);
		if (!shape.intersect(origin, forward * range, ideal_fraction)) return "prediction error";
		if (!shape.intersect(origin, direction * range, actual_fraction)) return "spread";
		// Compare with the first boundary of the immutable shot-time hitbox,
		// including scale/translation-only shapes, never today's moving model.
		if (distance + 2.f < actual_fraction * range) return "occlusion";
		return "unknown";
	}
}
