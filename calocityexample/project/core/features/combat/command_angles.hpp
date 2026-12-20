#pragma once
#include <algorithm>
#include <cmath>
#include <utilities/math/math.hpp>
#include <utilities/proto/proto.hpp>

namespace features::combat::command_angles {
	inline bool write( proto::msg_qangle* destination, const math::vector3& angles, bool preserve_roll = false )
	{
		if ( !destination || !std::isfinite( angles.x ) || !std::isfinite( angles.y ) ||
			!std::isfinite( angles.z ) )
			return false;
		destination->set_x( std::clamp( angles.x, -89.0f, 89.0f ) );
		destination->set_y( std::remainder( angles.y, 360.0f ) );
		destination->set_z( preserve_roll ? angles.z : 0.0f );
		return true;
	}

	inline bool write_shot_base( proto::base_usercmd_pb* base, const math::vector3& angles,
		bool silent, bool has_shot_history )
	{
		if ( !base )
			return false;
		// History supplies the shot direction without changing camera/movement intent.
		if ( silent && has_shot_history )
			return true;
		// A command without history still needs a usable firing direction.
		return write( base->mutable_viewangles( ), angles );
	}
}
