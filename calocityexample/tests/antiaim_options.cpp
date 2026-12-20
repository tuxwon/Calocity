#include <core/features/combat/antiaim_angles.hpp>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {
	void require( bool condition, const char* message ) { if ( !condition ) throw std::runtime_error( message ); }
	bool angle_near( float a, float b ) { return std::abs( std::remainder( a - b, 360.0f ) ) < .0001f; }
	std::vector<xui::setting*>& registered_settings( ) { static std::vector<xui::setting*> values; return values; }
}
namespace xui::binds {
	void register_setting( setting* value ) { registered_settings( ).push_back( value ); }
	std::span<setting* const> all( ) { return registered_settings( ); }
}

int main( ) {
	using namespace features::combat::antiaim_angles;
	using cfg_type = settings::combat::antiaim;
	static_assert( int( cfg_type::pitch_mode::none ) == 0 && int( cfg_type::pitch_mode::down ) == 1 &&
		int( cfg_type::pitch_mode::up ) == 2, "old pitch configs must keep their numeric meanings" );
	try {
		auto& cfg = settings::g_combat.m_antiaim;
		require( pitch( cfg, 12, 1 ) == 89 && angle_near( yaw( cfg, 10, 1 ), -137 ), "legacy default angles changed" );
		cfg.pitch = cfg_type::pitch_mode::none;
		require( pitch( cfg, 12, 1 ) == 12, "disabled pitch lost view pitch" );
		cfg.pitch = cfg_type::pitch_mode::up;
		require( pitch( cfg, 12, 1 ) == -89, "up pitch" );
		cfg.pitch = cfg_type::pitch_mode::zero;
		require( pitch( cfg, 12, 1 ) == 0, "zero pitch" );
		cfg.pitch = cfg_type::pitch_mode::custom; cfg.custom_pitch = 37.5f;
		require( pitch( cfg, 12, 1 ) == 37.5f, "custom pitch" );
		cfg.custom_pitch = 300;
		require( pitch( cfg, 12, 1 ) == 89, "custom pitch exceeded command limits" );
		cfg.pitch = cfg_type::pitch_mode::jitter;
		cfg.pitch_jitter_min = 50; cfg.pitch_jitter_max = -20; cfg.pitch_jitter_interval = 2;
		require( pitch( cfg, 12, 1 ) == -20 && pitch( cfg, 12, 2 ) == -20 && pitch( cfg, 12, 3 ) == 50,
			"pitch jitter ordering/timing" );
		cfg.auto_yaw_adjust.value = false;
		for ( auto base : { cfg_type::yaw_base_mode::backward, cfg_type::yaw_base_mode::forward,
			cfg_type::yaw_base_mode::left, cfg_type::yaw_base_mode::right } ) {
			cfg.yaw_base = base;
			const auto expected = base == cfg_type::yaw_base_mode::backward ? -180.f :
				base == cfg_type::yaw_base_mode::forward ? 0.f : base == cfg_type::yaw_base_mode::left ? 90.f : -90.f;
			require( angle_near( yaw( cfg, 25, 1 ), 25 + expected ), "yaw base is not relative to real view" );
		}
		cfg.yaw_base = cfg_type::yaw_base_mode::forward; cfg.yaw_offset = 47;
		require( angle_near( yaw( cfg, 170, 1 ), -143 ), "yaw offset/wrapping" );
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::centered_jitter;
		cfg.yaw_jitter_range = 30; cfg.yaw_jitter_interval = 2;
		require( angle_near( yaw( cfg, 0, 1 ), 17 ) && yaw( cfg, 0, 1 ) == yaw( cfg, 0, 2 ) &&
			angle_near( yaw( cfg, 0, 3 ), 77 ), "centered jitter interval/amount" );
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::offset_jitter;
		require( angle_near( yaw( cfg, 0, 1 ), 47 ) && angle_near( yaw( cfg, 0, 3 ), 77 ), "offset jitter" );
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::random_jitter;
		bool varied{};
		const auto initial = yaw( cfg, 0, 1 );
		for ( int command = 1; command <= 1000; ++command ) {
			const auto angle = yaw( cfg, 0, command );
			require( angle >= 17 && angle <= 77 && angle == yaw( cfg, 0, command ), "random jitter range/reprediction" );
			if ( command & 1 ) require( angle == yaw( cfg, 0, command + 1 ), "random jitter ignored interval" );
			varied |= angle != initial;
		}
		require( varied, "random jitter is constant" );
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::spin; cfg.yaw_offset = 0; cfg.spin_speed = 90;
		require( angle_near( yaw( cfg, 0, 1 ), 0 ) && angle_near( yaw( cfg, 0, 65 ), 90 ), "spin uses the wrong clock" );
		cfg.spin_speed = -90;
		require( angle_near( yaw( cfg, 0, 65 ), -90 ), "reverse spin" );
		cfg.static_manual.value = true; cfg.yaw_offset = 20;
		require( angle_near( yaw( cfg, 0, 65, -1 ), 110 ) && angle_near( yaw( cfg, 0, 65, 1 ), -70 ),
			"static manual directions did not override yaw base/modifier" );
		cfg.static_manual.value = false;
		require( angle_near( yaw( cfg, 0, 65, -1 ), 20 ), "manual modifier opt-in" );
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::none; cfg.auto_yaw_adjust.value = true; cfg.roll_compensation = -15;
		require( angle_near( yaw( cfg, 0, 1 ), 5 ), "custom roll compensation" );
		cfg.pitch = cfg_type::pitch_mode::custom; cfg.custom_pitch = std::numeric_limits<float>::quiet_NaN();
		cfg.yaw_offset = std::numeric_limits<float>::infinity(); cfg.roll_compensation = std::numeric_limits<float>::quiet_NaN();
		cfg.yaw_jitter_interval = (std::numeric_limits<int>::min)(); cfg.yaw_modifier = cfg_type::yaw_modifier_mode::spin;
		cfg.spin_speed = std::numeric_limits<float>::infinity();
		require( std::isfinite( pitch( cfg, 0, -1 ) ) && std::isfinite( yaw( cfg, 0, (std::numeric_limits<int>::max)() ) ),
			"invalid config/large command emitted non-finite angles" );

		// Exercise actual registration/serialization without touching user files.
		config::initialize( );
		cfg.pitch = cfg_type::pitch_mode::custom; cfg.custom_pitch = -42.5f;
		cfg.pitch_jitter_min = -30; cfg.pitch_jitter_max = 60; cfg.pitch_jitter_interval = 5;
		cfg.yaw_base = cfg_type::yaw_base_mode::left; cfg.yaw_offset = 73;
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::random_jitter;
		cfg.yaw_jitter_range = 65; cfg.yaw_jitter_interval = 7; cfg.spin_speed = -330;
		cfg.roll_compensation = 19; cfg.static_manual.value = true;
		const auto saved = config::to_json( );
		cfg.custom_pitch = 0; cfg.pitch_jitter_min = 0; cfg.pitch_jitter_max = 0; cfg.pitch_jitter_interval = 1;
		cfg.yaw_base = cfg_type::yaw_base_mode::backward; cfg.yaw_offset = 0;
		cfg.yaw_modifier = cfg_type::yaw_modifier_mode::none; cfg.yaw_jitter_range = 0; cfg.yaw_jitter_interval = 1;
		cfg.spin_speed = 0; cfg.roll_compensation = 0; cfg.static_manual.value = false;
		require( config::from_json( saved ) && cfg.custom_pitch == -42.5f && cfg.pitch_jitter_min == -30 &&
			cfg.pitch_jitter_max == 60 && cfg.pitch_jitter_interval == 5 && cfg.yaw_offset == 73 &&
			cfg.yaw_base == cfg_type::yaw_base_mode::left && cfg.yaw_modifier == cfg_type::yaw_modifier_mode::random_jitter &&
			cfg.yaw_jitter_range == 65 && cfg.yaw_jitter_interval == 7 && cfg.spin_speed == -330 &&
			cfg.roll_compensation == 19 && cfg.static_manual.value, "new anti-aim settings did not survive config roundtrip" );
		std::cout << "PASS: legacy defaults, pitch modes, yaw bases/offsets, jitter timing, deterministic random, "
			"spin, manual overrides, finite limits and config roundtrip\n";
	} catch ( const std::exception& error ) { std::cerr << error.what( ) << '\n'; return 1; }
}
