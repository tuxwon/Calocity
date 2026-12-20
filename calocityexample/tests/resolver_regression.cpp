#include <core/features/combat/combat.hpp>
#include <bit>
#include <cmath>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace xui::binds { void register_setting( setting* ) {} }
namespace {
	void require( bool value, const char* message ) { if ( !value ) throw std::runtime_error( message ); }
	bool approximately( float a, float b ) { return std::abs( a - b ) < .0001f; }
	void selector_tests( ) {
		using namespace skeet;
		require( round_half_away_from_zero( .5f ) == 1 && round_half_away_from_zero( -.5f ) == -1 &&
			round_half_away_from_zero( 1.5f ) == 2 && round_half_away_from_zero( -1.5f ) == -2, "half-away ties" );
		require( round_half_away_from_zero( .49f ) == 0 && round_half_away_from_zero( -1.49f ) == -1, "non-tie rounding" );
		const auto below_half = std::nextafter( .5f, 0.0f );
		require( round_half_away_from_zero( below_half ) == 1 && round_half_away_from_zero( -below_half ) == -1,
			"must retain the supplied ceil/difference precision edge, not substitute std::round" );
		require( std::bit_cast<std::uint32_t>( round_half_away_from_zero( -0.0f ) ) == 0x80000000u, "negative zero rounding" );
		require( std::isnan( round_half_away_from_zero( std::numeric_limits<float>::quiet_NaN( ) ) ) &&
			std::isinf( round_half_away_from_zero( std::numeric_limits<float>::infinity( ) ) ), "nonfinite rounding" );
		ResolverRecord value{}; value.state_flags = 0x80;
		value.first.yaw = 11; value.first.pose_yaw = 60; value.first.matrices.count = 1; value.first.matrices.bones[0].position.x = 111;
		value.center.yaw = 22; value.center.pose_yaw = 0; value.center.matrices.count = 2; value.center.matrices.bones[0].position.x = 222;
		value.third.yaw = 33; value.third.pose_yaw = -60; value.third.matrices.count = 3; value.third.matrices.bones[0].position.x = 333;
		for ( int mode : { 1, 2, 3 } ) for ( float delta : { -1080.f, -540.f, -181.f, -180.f, -1.f, 0.f, 1.f, 180.f, 181.f, 540.f, 1080.f } ) {
			value.variant_mode = std::uint8_t( mode ); value.observed_yaw = delta;
			// Explicit signs after the supplied >180 wrapping, including +/-540 ties.
			const bool positive = delta == -540.f || delta == -181.f || delta == 1.f || delta == 180.f;
			for ( int attempt = 0; attempt < 256; ++attempt ) {
				const auto cycle = attempt % 3;
				const auto* expected = mode < 3 ? ( cycle == 0 ? &value.center : cycle == 1 ? &value.third : &value.first ) :
					cycle == 2 ? &value.center : ( cycle == 0 ? positive : !positive ) ? &value.first : &value.third;
				select_resolver_variant( value, std::uint8_t( attempt ) );
				require( value.selected_yaw == expected->yaw && value.selected_attempt == attempt &&
					value.selected_matrices.count == expected->matrices.count && value.selected_matrices.bones[0].position.x == expected->matrices.bones[0].position.x,
					"variant order, byte attempts or matrix copy" );
			}
		}
		value.variant_mode = 3;
		for ( float delta : { std::numeric_limits<float>::quiet_NaN( ), std::numeric_limits<float>::infinity( ), -std::numeric_limits<float>::infinity( ) } ) {
			value.observed_yaw = delta; select_resolver_variant( value, 0 ); require( value.selected_yaw == 33, "unordered yaw must select the supplied nonpositive branch" );
		}
		value.variant_mode = 1;
		for ( const auto pair : { std::pair{ -120.f, 0.f }, { -60.f, 0.f }, { 0.f, .5f }, { 60.f, 1.f }, { 120.f, 1.f },
			std::pair{ std::numeric_limits<float>::quiet_NaN( ), 0.f }, { std::numeric_limits<float>::infinity( ), 1.f }, { -std::numeric_limits<float>::infinity( ), 0.f } } ) {
			value.center.pose_yaw = pair.first; select_resolver_variant( value, 0 ); require( value.selected_pose_parameter == pair.second, "pose clamp/unordered semantics" );
		}
		for ( auto mode : { 0, 4, 255 } ) { value.variant_mode = std::uint8_t( mode ); const auto old = value.selected_attempt; select_resolver_variant( value, 254 ); require( value.selected_attempt == old, "unsupported mode changed selection" ); }
		value.variant_mode = 3; value.state_flags = 0; const auto old = value.selected_attempt;
		select_resolver_variant( value, 253 ); require( value.selected_attempt == old, "disabled state changed selection" );
	}
	void integration_tests( ) {
		using namespace features::combat;
		resolver::controller tracker;
		auto tag = tracker.bind( 0x1234, 0x8001, 1, 3 );
		require( tag && tag.attempt == 0 && tracker.bind( 0x1234, 0x8001, 1, 3 ) == tag, "stable target binding" );
		const auto other = tracker.bind( 0x5678, 0x8002, 1, 3 );
		shared::lagcomp::record raw{}; raw.valid = true; raw.pawn = tag.pawn; raw.bone_count = 2; raw.observed_yaw = 30; raw.tick = 77;
		raw.bones[0].position = { 10, 0, 5 }; raw.bones[1].position = { 0, 20, 10 }; raw.bones[0].scale = raw.bones[1].scale = 1;
		const auto first = raw.resolve_for_rage( tag );
		require( first && approximately( first->bones[0].position.x, 5 ) && approximately( first->bones[0].position.y, 8.660254f ) &&
			approximately( first->bones[0].rotation.z, .5f ) && approximately( first->bones[0].rotation.w, .8660254f ), "positive hypothesis positions and quaternion composition" );
		require( first->resolver_pose_parameter == 1 && first->tick == 77 && first->resolver_selection == tag && !raw.resolver_selection,
			"resolved metadata or original record isolation" );
		require( raw.bones[0].position.x == 10 && raw.bones[0].position.y == 0 && raw.resolve_for_rage( tag ) == first,
			"record mutation or repeated bone work for the same selection" );
		require( tracker.feedback( tag, false ) && !tracker.feedback( tag, false ), "one shot result advanced twice" );
		tag = tracker.bind( tag.pawn, 0x8001, 1, 3 ); require( tag.attempt == 1 && tracker.bind( other.pawn, 0x8002, 1, 3 ) == other, "per-target attempt isolation" );
		const auto third = raw.resolve_for_rage( tag );
		require( third && approximately( third->bones[0].position.y, -8.660254f ) && approximately( first->bones[0].position.y, 8.660254f ), "negative hypothesis compounded rotations or invalidated in-flight snapshot" );
		require( tracker.feedback( tag, true ), "confirmed hit feedback" );
		const auto success = tracker.bind( tag.pawn, 0x8001, 1, 3 ); require( success.attempt == 1 && success.generation != tag.generation && !tracker.feedback( tag, false ), "success preference or delayed result suppression" );
		require( tracker.feedback( success, false ), "second miss" ); tag = tracker.bind( tag.pawn, 0x8001, 1, 3 );
		const auto center = raw.resolve_for_rage( tag ); require( tag.attempt == 2 && center->bones[0].position.x == 10 && center->bones[0].position.y == 0 && center->resolver_pose_parameter == .5f, "center hypothesis must retain captured bones" );
		const auto respawn = tracker.bind( tag.pawn, 0x8001, 2, 3 ); require( respawn.attempt == 0 && !tracker.feedback( tag, false ), "respawn reset" );
		const auto recycled = tracker.bind( tag.pawn, 0x10001, 2, 3 ); require( recycled.attempt == 0 && recycled.generation != respawn.generation, "entity serial reuse" );
		tracker.retain( { other.pawn } ); require( !tracker.feedback( recycled, false ), "removed target feedback" );
		tracker.clear( ); require( !tracker.feedback( other, false ), "round/reset feedback" );
		require( !tracker.bind( 1, 0xffffffffu, 1, 3 ) && !tracker.bind( 1, 2, std::numeric_limits<float>::quiet_NaN( ), 3 ), "invalid target binding" );
		raw.bone_count = 129; require( !raw.resolve_for_rage( { raw.pawn, 10000, 0, 3 } ), "invalid bone count" );
	}
	void geometry_tests( ) {
		using namespace features::combat::resolver;
		shot_context shot{}; shot.selection = { 1, 1, 0, 3 }; shot.hitbox.radius = 2; shot.bone.position = { 100, 0, 0 };
		require( intersects_selected_pose( shot, {}, { 200, 0, 0 } ), "confirmed ray through selected spherical capsule" );
		require( !intersects_selected_pose( shot, {}, { 80, 0, 0 } ) && !intersects_selected_pose( shot, {}, { 200, 30, 0 } ), "occluded or spread ray advanced resolver" );
		shot.hitbox.mins = { 0, 0, -5 }; shot.hitbox.maxs = { 0, 0, 5 };
		require( intersects_selected_pose( shot, {}, { 200, 0, 0 } ) && intersects_selected_pose( shot, { 100, 0, -20 }, { 100, 0, 20 } ), "capsule body or parallel axis ray" );
		shot.hitbox.radius = 0; shot.hitbox.mins = { -2, -4, -5 }; shot.hitbox.maxs = { 2, 4, 5 };
		shot.bone.rotation.z = .38268343f; shot.bone.rotation.w = .9238795f;
		require( intersects_selected_pose( shot, {}, { 200, 0, 0 } ) && !intersects_selected_pose( shot, {}, { 80, 0, 0 } ), "oriented box interval" );
		require( !intersects_selected_pose( shot, {}, {} ) && !intersects_selected_pose( shot, {}, { std::numeric_limits<float>::quiet_NaN( ), 0, 0 } ), "invalid impact" );
		shot.selection = {}; require( !intersects_selected_pose( shot, {}, { 200, 0, 0 } ), "disabled resolver shot" );
	}
}
int main( ) {
	try { selector_tests( ); integration_tests( ); geometry_tests( ); std::cout << "Resolver selector, cached Rage records, feedback and impact geometry passed\n"; }
	catch ( const std::exception& error ) { std::cerr << error.what( ) << '\n'; return 1; }
}
