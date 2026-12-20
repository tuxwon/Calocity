#include <core/features/combat/resolver.hpp>
#include <core/features/combat/combat.hpp>
#include <algorithm>
#include <cmath>

namespace features::combat::resolver {
	stamp controller::bind( std::uintptr_t pawn, std::uint32_t handle, float spawn, std::uint8_t mode ) {
		if ( !pawn || !handle || handle == 0xffffffffu || !std::isfinite( spawn ) || mode == 0 || mode > 3 ) return {};
		std::scoped_lock lock( m_mutex );
		auto& target = m_targets[pawn];
		if ( !target.selected || target.handle != handle || target.spawn != spawn || target.selected.mode != mode )
			target = { handle, spawn, { pawn, ++m_generation, 0, mode } };
		return target.selected;
	}
	bool controller::feedback( const stamp& selection, bool hit ) {
		if ( !selection ) return false;
		std::scoped_lock lock( m_mutex );
		const auto found = m_targets.find( selection.pawn );
		if ( found == m_targets.end( ) || found->second.selected != selection ) return false;
		auto& current = found->second.selected;
		if ( !hit ) current.attempt = std::uint8_t( ( current.attempt + 1 ) % 3 );
		current.generation = ++m_generation;
		return true;
	}
	void controller::retain( const std::unordered_set<std::uintptr_t>& active ) {
		std::scoped_lock lock( m_mutex );
		std::erase_if( m_targets, [&]( const auto& target ) { return !active.contains( target.first ); } );
	}
	void controller::forget( std::uintptr_t pawn ) { std::scoped_lock lock( m_mutex ); m_targets.erase( pawn ); }
	void controller::clear( ) { std::scoped_lock lock( m_mutex ); m_targets.clear( ); }
	bool intersects_selected_pose( const shot_context& shot, const math::vector3& origin, const math::vector3& impact ) noexcept {
		const auto finite = []( const math::vector3& v ) { return std::isfinite( v.x ) && std::isfinite( v.y ) && std::isfinite( v.z ); };
		if ( !shot.selection || !finite( origin ) || !finite( impact ) || !finite( shot.bone.position ) ||
			!finite( shot.hitbox.mins ) || !finite( shot.hitbox.maxs ) || !std::isfinite( shot.hitbox.radius ) ) return false;
		const auto direction = impact - origin;
		const auto dot = []( const math::vector3& a, const math::vector3& b ) { return double( a.x ) * b.x + double( a.y ) * b.y + double( a.z ) * b.z; };
		if ( dot( direction, direction ) < 1.0e-8 ) return false;
		if ( shot.hitbox.radius > .001f ) {
			const auto a = shot.bone.rotation.rotate_vector( shot.hitbox.mins ) + shot.bone.position;
			const auto b = shot.bone.rotation.rotate_vector( shot.hitbox.maxs ) + shot.bone.position;
			if ( !finite( a ) || !finite( b ) ) return false;
			const auto axis = b - a, relative = origin - a;
			const auto aa = dot( direction, direction ), ee = dot( axis, axis ), bb = dot( direction, axis );
			const auto cc = dot( direction, relative ), ff = dot( axis, relative );
			double s{}, t{};
			if ( ee <= 1.0e-8 ) s = std::clamp( -cc / aa, 0.0, 1.0 );
			else {
				const auto denominator = aa * ee - bb * bb;
				if ( denominator > 1.0e-8 ) s = std::clamp( ( bb * ff - cc * ee ) / denominator, 0.0, 1.0 );
				t = ( bb * s + ff ) / ee;
				if ( t < 0.0 ) { t = 0.0; s = std::clamp( -cc / aa, 0.0, 1.0 ); }
				else if ( t > 1.0 ) { t = 1.0; s = std::clamp( ( bb - cc ) / aa, 0.0, 1.0 ); }
			}
			const auto x = double( relative.x ) + direction.x * s - axis.x * t;
			const auto y = double( relative.y ) + direction.y * s - axis.y * t;
			const auto z = double( relative.z ) + direction.z * s - axis.z * t;
			return x * x + y * y + z * z <= double( shot.hitbox.radius ) * shot.hitbox.radius;
		}
		auto inverse = shot.bone.rotation; inverse.x = -inverse.x; inverse.y = -inverse.y; inverse.z = -inverse.z;
		const auto start = inverse.rotate_vector( origin - shot.bone.position ), delta = inverse.rotate_vector( direction );
		if ( !finite( start ) || !finite( delta ) ) return false;
		double enter{}, leave{ 1.0 };
		const auto axis = [&]( double p, double d, double minimum, double maximum ) {
			if ( minimum > maximum ) return false;
			if ( std::abs( d ) < 1.0e-8 ) return p >= minimum && p <= maximum;
			auto a = ( minimum - p ) / d, b = ( maximum - p ) / d;
			if ( a > b ) std::swap( a, b );
			enter = (std::max)( enter, a ); leave = (std::min)( leave, b ); return enter <= leave;
		};
		return axis( start.x, delta.x, shot.hitbox.mins.x, shot.hitbox.maxs.x ) &&
			axis( start.y, delta.y, shot.hitbox.mins.y, shot.hitbox.maxs.y ) && axis( start.z, delta.z, shot.hitbox.mins.z, shot.hitbox.maxs.z );
	}
}
namespace features::combat {
	std::shared_ptr<shared::lagcomp::record> shared::lagcomp::record::resolve_for_rage( const resolver::stamp& selection ) {
		if ( !valid || !selection || selection.pawn != pawn ) return {};
		if ( resolved_cache && resolved_cache->resolver_selection == selection ) return resolved_cache;
		skeet::HitboxMatrices source{}; source.count = bone_count;
		if ( bone_count <= 0 || bone_count > 128 ) return {};
		std::copy_n( bones, bone_count, source.bones.begin( ) );
		skeet::ResolverRecord variants{};
		if ( !skeet::build_yaw_variants( variants, source, origin, rotation.y, observed_yaw, selection.mode ) ) return {};
		skeet::select_resolver_variant( variants, selection.attempt );
		auto selected = std::make_shared<record>( *this );
		selected->resolved_cache.reset( ); selected->is_applied = false;
		std::copy_n( variants.selected_matrices.bones.begin( ), bone_count, selected->bones );
		selected->resolver_selection = selection; selected->resolver_pose_parameter = variants.selected_pose_parameter;
		selected->rotation.y = variants.selected_yaw;
		resolved_cache = std::move( selected );
		return resolved_cache;
	}
}
