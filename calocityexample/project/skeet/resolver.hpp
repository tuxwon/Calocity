#pragma once
#include "core.hpp"

namespace skeet {
	struct ResolverVariant {
		float yaw{};
		float pose_yaw{};
		HitboxMatrices matrices{};
	};
	struct ResolverRecord {
		float reference_yaw{}, observed_yaw{};
		std::uint8_t variant_mode{}, selected_attempt{};
		std::uint32_t state_flags{};
		float selected_yaw{}, selected_pose_parameter{};
		HitboxMatrices selected_matrices{};
		ResolverVariant first{}, center{}, third{};
	};
	float round_half_away_from_zero( float value ) noexcept;
	void select_resolver_variant( ResolverRecord& record, std::uint8_t attempt ) noexcept;
	// Local yaw hypotheses: the supplied selector did not include an animation
	// reconstruction routine. Preserve the captured center and rotate side poses.
	bool build_yaw_variants( ResolverRecord& record, const HitboxMatrices& source,
		const math::vector3& pivot, float reference_yaw, float observed_yaw, std::uint8_t mode ) noexcept;
}
