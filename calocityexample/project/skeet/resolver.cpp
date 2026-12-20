#include "resolver.hpp"
#include <cmath>
#include <numbers>

namespace skeet {
	float round_half_away_from_zero( float value ) noexcept {
		const bool negative = value < 0.0f;
		const float magnitude = negative ? -value : value;
		float rounded = static_cast<float>( std::ceil( static_cast<double>( magnitude ) ) );
		if ( rounded - magnitude > 0.5f ) rounded -= 1.0f;
		return negative ? -rounded : rounded;
	}
	void select_resolver_variant( ResolverRecord& record, std::uint8_t attempt ) noexcept {
		if ( !( record.state_flags & 0x80 ) || record.variant_mode == 0 || record.variant_mode > 3 ) return;
		const auto cycle = attempt % 3;
		const ResolverVariant* variant;
		if ( record.variant_mode < 3 ) {
			variant = cycle == 0 ? &record.center : cycle == 1 ? &record.third : &record.first;
		} else {
			float delta = record.observed_yaw - record.reference_yaw;
			if ( std::isnan( delta ) ) delta = 0.0f;
			else if ( std::fabs( delta ) > 180.0f ) {
				const float turns = round_half_away_from_zero( std::fabs( delta / 360.0f ) );
				const float correction = turns * 360.0f;
				delta = delta < 0.0f ? delta + correction : delta - correction;
			}
			const bool positive = delta > 0.0f;
			if ( cycle == 0 ) variant = positive ? &record.first : &record.third;
			else if ( cycle == 1 ) variant = positive ? &record.third : &record.first;
			else variant = &record.center;
		}
		float pose = ( variant->pose_yaw - ( -60.0f ) ) / 120.0f;
		pose += 0.0f;
		pose = pose > 0.0f ? pose : 0.0f;
		pose = pose < 1.0f ? pose : 1.0f;
		record.selected_pose_parameter = pose;
		record.selected_yaw = variant->yaw;
		copy_hitbox_matrices( variant->matrices, record.selected_matrices );
		record.selected_attempt = attempt;
	}
	bool build_yaw_variants( ResolverRecord& record, const HitboxMatrices& source,
		const math::vector3& pivot, float reference_yaw, float observed_yaw, std::uint8_t mode ) noexcept {
		if ( source.count <= 0 || source.count > int( source.bones.size( ) ) || !std::isfinite( reference_yaw ) ||
			!std::isfinite( pivot.x ) || !std::isfinite( pivot.y ) || !std::isfinite( pivot.z ) || mode == 0 || mode > 3 ) return false;
		for ( int i = 0; i < source.count; ++i ) {
			const auto& b = source.bones[i];
			if ( !std::isfinite( b.position.x ) || !std::isfinite( b.position.y ) || !std::isfinite( b.position.z ) ||
				!std::isfinite( b.scale ) || !std::isfinite( b.rotation.x ) || !std::isfinite( b.rotation.y ) ||
				!std::isfinite( b.rotation.z ) || !std::isfinite( b.rotation.w ) ) return false;
		}
		record.reference_yaw = reference_yaw; record.observed_yaw = observed_yaw;
		record.variant_mode = mode; record.state_flags = 0x80;
		record.center = { reference_yaw, 0.0f, source };
		const auto rotate = [&]( ResolverVariant& variant, float offset ) {
			variant.yaw = std::remainder( reference_yaw + offset, 360.0f ); variant.pose_yaw = offset;
			variant.matrices = source;
			const auto half = offset * ( std::numbers::pi_v<float> / 360.0f );
			const auto s = std::sin( half ), c = std::cos( half );
			math::quaternion turn{}; turn.z = s; turn.w = c;
			for ( int i = 0; i < source.count; ++i ) {
				auto& out = variant.matrices.bones[i];
				const auto& in = source.bones[i];
				out.position = pivot + turn.rotate_vector( in.position - pivot );
				out.rotation.x = c * in.rotation.x - s * in.rotation.y;
				out.rotation.y = c * in.rotation.y + s * in.rotation.x;
				out.rotation.z = c * in.rotation.z + s * in.rotation.w;
				out.rotation.w = c * in.rotation.w - s * in.rotation.z;
			}
		};
		rotate( record.first, 60.0f ); rotate( record.third, -60.0f );
		return true;
	}
}
