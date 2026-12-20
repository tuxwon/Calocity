#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <optional>

namespace weapon_timing {
	struct time {
		int tick{};
		float fraction{};
		[[nodiscard]] bool reaches( int next_tick, float next_fraction ) const {
			return std::isfinite( fraction ) && std::isfinite( next_fraction ) && fraction >= 0.0f && fraction < 1.0f &&
				next_fraction >= 0.0f && next_fraction < 1.0f && ( tick > next_tick || ( tick == next_tick && fraction >= next_fraction ) );
		}
	};
	static_assert( sizeof( time ) == 8 );
	inline int cycle_ticks( float seconds ) {
		if ( !std::isfinite( seconds ) || seconds <= 0.0f || seconds > 60.0f ) return 0;
		return int( std::floor( seconds * 64.0f + 0.5f ) );
	}
	enum class mode { unknown, cycle_minus_three, instant };
	inline const char* name( mode value ) {
		return value == mode::instant ? "current tick" : value == mode::cycle_minus_three ? "cycle minus three" : "unconfirmed";
	}

	// nwcs2.dll 0x43B910 learns the server rule; 0x26A790 applies it after a
	// predicted shot. A normal server echo must never enable an override.
	class reconciliation {
	public:
		struct record { int command{}, original{}, adjusted{}; };
	private:
		std::array<record, 150> m_records{};
		std::uintptr_t m_pawn{}, m_weapon{};
		mode m_mode{};
		int m_last_command{};
	public:
		void reset( ) { *this = {}; }
		void bind( std::uintptr_t pawn, std::uintptr_t weapon ) {
			if ( pawn == m_pawn && weapon == m_weapon ) return;
			reset( ); m_pawn = pawn; m_weapon = weapon;
		}
		[[nodiscard]] mode rule( ) const { return m_mode; }
		[[nodiscard]] bool matches( std::uintptr_t pawn, std::uintptr_t weapon ) const {
			return pawn && weapon && pawn == m_pawn && weapon == m_weapon;
		}
		[[nodiscard]] std::optional<record> prediction( int command ) const {
			if ( command <= 0 ) return std::nullopt;
			const auto& value = m_records[command % m_records.size( )];
			return value.command == command ? std::optional{ value } : std::nullopt;
		}
		void remember( int command, int original, int adjusted ) {
			if ( command <= 0 ) return;
			if ( command < m_last_command && m_last_command - command >= 150 ) return;
			m_records[command % m_records.size( )] = { command, original, adjusted };
			m_last_command = (std::max)( m_last_command, command );
		}
		bool observe( int acknowledged, int received, int tick_base, int cycle ) {
			if ( acknowledged <= 0 || cycle <= 0 || tick_base < 0 || !m_pawn || !m_weapon ) return false;
			const auto& predicted = m_records[acknowledged % m_records.size( )];
			if ( predicted.command != acknowledged || received == predicted.adjusted ) return false;
			const auto before = m_mode;
			if ( received > predicted.adjusted ) {
				if ( m_mode == mode::instant && received == predicted.original ) m_mode = mode::unknown;
				else if ( std::int64_t( received ) == std::int64_t( tick_base ) + cycle - 3 ) m_mode = mode::cycle_minus_three;
			} else {
				if ( m_mode == mode::cycle_minus_three && received == predicted.original ) m_mode = mode::unknown;
				else if ( received == tick_base ) m_mode = mode::instant;
			}
			return before != m_mode;
		}
		[[nodiscard]] int adjusted_next( int original, int tick_base, int cycle ) const {
			if ( cycle <= 0 || tick_base < 0 ) return original;
			if ( m_mode == mode::instant ) return tick_base;
			const auto limit = std::int64_t( tick_base ) + cycle - 3;
			if ( m_mode != mode::cycle_minus_three || limit < 0 || limit > (std::numeric_limits<int>::max)( ) ) return original;
			return (std::min)( original, int( limit ) );
		}
	};
}
