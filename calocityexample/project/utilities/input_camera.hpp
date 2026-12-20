#pragma once
#include <cstddef>
#include <utility>
#include <utilities/math/math.hpp>

namespace input_camera {
	// CCSGOInput::current_move_data.viewangles, verified by the supplied SDK.
	inline constexpr std::ptrdiff_t live_angles_offset{ 0x688 };

	template <typename Submit>
	void preserve_live_view( math::vector3& live_angles, Submit&& submit )
	{
		const auto camera = live_angles;
		std::forward<Submit>( submit )( );
		// Restore the live field only; SetViewAngles can overwrite queued samples.
		live_angles = camera;
	}
}
