#pragma once
#include <core/settings.hpp>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>

namespace features::combat::rage_policy {
	inline constexpr std::array<int, 18> scan_order{0, 4, 5, 6, 3, 2, 13, 14, 15, 16, 17, 18, 7, 8, 9, 10, 11, 12};
	inline int region( int hitbox )
	{
		if ( hitbox == 0 ) return 0;
		if ( hitbox >= 4 && hitbox <= 6 ) return 1;
		if ( hitbox == 2 || hitbox == 3 ) return 2;
		if ( hitbox >= 13 && hitbox <= 18 ) return 3;
		if ( hitbox >= 7 && hitbox <= 10 ) return 4;
		if ( hitbox == 11 || hitbox == 12 ) return 5;
		return -1;
	}
	inline bool enabled( const settings::combat::ragebot::weapon_group& config, int hitbox )
	{
		const auto index = region( hitbox );
		return index >= 0 && config.hitboxes.values[index];
	}
	inline std::uint32_t selected_mask( const settings::combat::ragebot::weapon_group& config )
	{
		std::uint32_t result{};
		for ( const int hitbox : scan_order ) if ( enabled( config, hitbox ) ) result |= 1u << hitbox;
		return result;
	}
	inline float minimum_damage( const settings::combat::ragebot::weapon_group& config, int health, bool override_active )
	{
		const auto value = std::clamp( override_active ? config.min_damage_override_value.value : config.min_damage.value, 0, 130 );
		// 1..100 is absolute damage; 101..130 is HP + 1..30, for both controls.
		return float( value > 100 ? std::max( health, 0 ) : 0 ) + float( value > 100 ? value - 100 : value );
	}
	inline float required_hitchance( const settings::combat::ragebot::weapon_group& config )
	{
		return float( std::clamp( config.hitchance_override.value ? config.hitchance_override_value.value : config.hitchance.value, 0, 100 ) ) / 100.0f;
	}
	inline bool eligible( const settings::combat::ragebot::weapon_group& config, int hitbox, float damage, int health )
	{
		return enabled( config, hitbox ) && health > 0 && std::isfinite( damage ) && damage > 0 &&
			damage >= minimum_damage( config, health, config.min_damage_override.value );
	}
}
