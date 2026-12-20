#pragma once
#include <core/settings.hpp>
#include <algorithm>
#include <cmath>
#include <cstdint>

namespace features::combat::antiaim_angles {
	using options = settings::combat::antiaim;
	inline float bounded( float value, float low, float high, float fallback = 0.0f )
	{
		return std::clamp( std::isfinite( value ) ? value : fallback, low, high );
	}
	inline std::uint32_t command_index( int command_number )
	{
		return static_cast<std::uint32_t>( std::max( 1, command_number ) - 1 );
	}
	inline std::uint32_t phase( int command_number, int interval )
	{
		return command_index( command_number ) / static_cast<std::uint32_t>( std::clamp( interval, 1, 64 ) );
	}
	inline float pitch( const options& cfg, float view_pitch, int command_number )
	{
		switch ( cfg.pitch.value ) {
		case options::pitch_mode::down: return 89.0f;
		case options::pitch_mode::up: return -89.0f;
		case options::pitch_mode::zero: return 0.0f;
		case options::pitch_mode::custom: return bounded( cfg.custom_pitch, -89.0f, 89.0f );
		case options::pitch_mode::jitter: {
			const auto first = bounded( cfg.pitch_jitter_min, -89.0f, 89.0f, -89.0f );
			const auto second = bounded( cfg.pitch_jitter_max, -89.0f, 89.0f, 89.0f );
			return phase( command_number, cfg.pitch_jitter_interval ) & 1u ?
				std::max( first, second ) : std::min( first, second );
		}
		default: return bounded( view_pitch, -89.0f, 89.0f );
		}
	}
	inline float yaw( const options& cfg, float view_yaw, int command_number, int manual_side = 0 )
	{
		float base = -180.0f;
		switch ( cfg.yaw_base.value ) {
		case options::yaw_base_mode::forward: base = 0.0f; break;
		case options::yaw_base_mode::left: base = 90.0f; break;
		case options::yaw_base_mode::right: base = -90.0f; break;
		default: break;
		}
		// Manual directions stay relative to the real view, regardless of yaw base.
		if ( manual_side ) base = manual_side < 0 ? 90.0f : -90.0f;
		auto result = std::isfinite( view_yaw ) ? std::remainder( view_yaw, 360.0f ) : 0.0f;
		result += base + bounded( cfg.yaw_offset, -180.0f, 180.0f );
		if ( cfg.auto_yaw_adjust.value ) result += bounded( cfg.roll_compensation, -90.0f, 90.0f, 33.0f );
		if ( !manual_side || !cfg.static_manual.value ) {
			const auto block = phase( command_number, cfg.yaw_jitter_interval );
			const auto range = bounded( cfg.yaw_jitter_range, 0.0f, 180.0f, 30.0f );
			switch ( cfg.yaw_modifier.value ) {
			case options::yaw_modifier_mode::centered_jitter:
				result += block & 1u ? range : -range; break;
			case options::yaw_modifier_mode::offset_jitter:
				result += block & 1u ? range : 0.0f; break;
			case options::yaw_modifier_mode::random_jitter: {
				// Stateless mixing keeps reprediction/repeated edits deterministic.
				auto bits = block ^ 0x9e3779b9u;
				bits ^= bits >> 16; bits *= 0x7feb352du;
				bits ^= bits >> 15; bits *= 0x846ca68bu; bits ^= bits >> 16;
				result += ( float( bits & 0x00ffffffu ) / 16777215.0f * 2.0f - 1.0f ) * range;
				break;
			}
			case options::yaw_modifier_mode::spin:
				result += static_cast<float>( std::remainder( double( command_index( command_number ) ) *
					cstypes::tick_interval * bounded( cfg.spin_speed, -720.0f, 720.0f, 180.0f ), 360.0 ) );
				break;
			default: break;
			}
		}
		return std::remainder( result, 360.0f );
	}
}
