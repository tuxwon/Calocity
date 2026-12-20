#pragma once
#include <core/systems/systems.hpp>

namespace skeet {
	// This project's world-space position/scale/quaternion bone representation.
	// These are source-level adapters, not the supplied binary's memory layout.
	struct HitboxMatrices {
		std::array<systems::bones::data, 128> bones{};
		int count{};
	};
	inline void copy_hitbox_matrices( const HitboxMatrices& source, HitboxMatrices& destination ) noexcept { destination = source; }
}
