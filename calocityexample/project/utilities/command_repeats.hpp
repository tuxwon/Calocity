#pragma once
#include <algorithm>
#include <array>
#include <cstdint>
#include <cmath>
#include <optional>

namespace command_repeats {
	enum class input_block { none, sequence, client_tick, shot, buttons, angles, movement, weapon_action, mouse, flags, subticks };
	inline const char* name( input_block reason ) {
		switch ( reason ) {
		case input_block::none: return "none";
		case input_block::sequence: return "command sequence";
		case input_block::client_tick: return "client tick";
		case input_block::shot: return "shot history";
		case input_block::buttons: return "button change";
		case input_block::angles: return "aim change";
		case input_block::movement: return "movement change";
		case input_block::weapon_action: return "weapon action";
		case input_block::mouse: return "mouse input";
		case input_block::flags: return "command flags";
		default: return "subtick input";
		}
	}

	// CreateMove may edit one command more than once. Compare each edit with the
	// preceding distinct command, not the earlier edit of the same command.
	template<typename Base, typename Angles>
	struct input_history {
		struct snapshot {
			int number{};
			Base base{};
			Angles angles{};
			std::uint64_t buttons{};
			bool left_hand{};
		};
		snapshot previous{}, current{};
		void begin( int number ) {
			if ( number == current.number ) return;
			previous = number > current.number && std::int64_t( number ) == std::int64_t( current.number ) + 1 ? current : snapshot{};
			current = {}; current.number = number;
		}
	};
	// Inspect input without copying protobuf pointers or changing shot history.
	template<typename Command, typename Base, typename Angles>
	input_block inspect_input( const Command& cmd, const Base& previous, int previous_number,
		std::uint64_t previous_buttons, const Angles& previous_angles ) {
		const auto base = cmd.csgo_user_cmd.base( );
		const auto view = base ? base->viewangles( ) : nullptr;
		if ( !view || cmd.command_number <= 1 || previous_number != cmd.command_number - 1 ) return input_block::sequence;
		if ( std::int64_t( base->m_client_tick ) != std::int64_t( previous.m_client_tick ) + 1 ) return input_block::client_tick;
		// These indexes describe actions. The three is_predicting_* booleans are
		// effect-prediction options and may be true on a completely idle command.
		if ( cmd.csgo_user_cmd.attack1_start_history_index( ) >= 0 || cmd.csgo_user_cmd.attack2_start_history_index( ) >= 0 ) return input_block::shot;
		if ( cmd.buttons.value != previous_buttons || cmd.buttons.value_changed || cmd.buttons.value_scroll ) return input_block::buttons;
		if (
			!std::isfinite( view->m_x ) || !std::isfinite( view->m_y ) || !std::isfinite( view->m_z ) ||
			view->m_x != previous_angles.x || view->m_y != previous_angles.y || view->m_z != previous_angles.z ) return input_block::angles;
		if (
			!std::isfinite( base->m_forwardmove ) || !std::isfinite( base->m_leftmove ) || !std::isfinite( base->m_upmove ) ||
			base->m_forwardmove != previous.m_forwardmove || base->m_leftmove != previous.m_leftmove || base->m_upmove != previous.m_upmove ) return input_block::movement;
		if ( base->m_weaponselect || base->m_impulse ) return input_block::weapon_action;
		if ( base->m_mousedx || base->m_mousedy ) return input_block::mouse;
		if (
			base->m_cmd_flags != previous.m_cmd_flags ||
			base->m_consumed_server_angle_changes != previous.m_consumed_server_angle_changes ||
			base->m_pawn_entity_handle != previous.m_pawn_entity_handle ) return input_block::flags;
		auto moves = base->m_subtick_moves;
		if ( moves.m_current_size < 0 || moves.m_current_size > 32 ||
			( moves.m_current_size && ( !moves.m_rep || moves.m_rep->allocated_size < moves.m_current_size ) ) ) return input_block::subticks;
		for ( int i = 0; i < moves.m_current_size; ++i ) {
			const auto step = moves.mutable_at( i );
			if ( !step || ( step->m_has_bits.test( 0x1u ) && step->m_button ) ||
				( step->m_has_bits.test( 0x8u ) && step->m_analog_forward_delta != 0.0f ) ||
				( step->m_has_bits.test( 0x10u ) && step->m_analog_left_delta != 0.0f ) ||
				( step->m_has_bits.test( 0x20u ) && step->m_pitch_delta != 0.0f ) ||
				( step->m_has_bits.test( 0x40u ) && step->m_yaw_delta != 0.0f ) ) return input_block::subticks;
		}
		return input_block::none;
	}
	template<typename Command, typename Base, typename Angles>
	bool equivalent_input( const Command& cmd, const Base& previous, int previous_number,
		std::uint64_t previous_buttons, const Angles& previous_angles ) {
		return inspect_input( cmd, previous, previous_number, previous_buttons, previous_angles ) == input_block::none;
	}
	// nwcs2.dll RVA 0x435150: one slot is reserved for the next real command.
	inline int budget( std::optional<int> late, std::optional<int> per_message, std::optional<int> substitutes ) {
		if ( !late || !per_message || !substitutes || *late <= 1 || *substitutes <= 1 ) return 0;
		auto limit = (std::min)( *late, *substitutes );
		if ( *per_message > 0 ) limit = (std::min)( limit, *per_message );
		return std::clamp( limit - 1, 0, 149 );
	}

	class window {
		struct entry { int number{}; bool repeat{}; };
		std::array<entry, 150> m_entries{};
		int m_last{}, m_advertised{};
	public:
		void reset( ) { *this = {}; }
		[[nodiscard]] int trailing( int number ) const {
			int count{};
			while ( number > 0 && count < 149 ) {
				const auto& e = m_entries[number % m_entries.size( )];
				if ( e.number != number ) return -1;
				if ( !e.repeat ) return count;
				++count; --number;
			}
			// The release command can overwrite the preceding real slot at full capacity.
			return count == 149 ? count : -1;
		}
		bool record( int number, bool eligible, int limit ) {
			if ( number <= 0 ) { reset( ); return false; }
			if ( number < m_last || ( m_last && number - m_last > 1 ) ) reset( );
			const auto count = trailing( number - 1 );
			const auto repeat = eligible && number > m_advertised && count >= 0 && count < std::clamp( limit, 0, 149 );
			m_entries[number % m_entries.size( )] = { number, repeat };
			m_last = number;
			return repeat;
		}
		int advertise( int actual, int limit ) {
			if ( actual <= 0 ) return actual;
			if ( actual < m_advertised ) { reset( ); return actual; }
			const auto count = trailing( actual );
			// An unknown slot or reduced budget flushes the pending range.
			const auto result = count > 0 && count <= limit ? actual - count : actual;
			m_advertised = (std::max)( m_advertised, result );
			return m_advertised;
		}
		[[nodiscard]] int first_to_send( int first, int last, int limit ) const {
			if ( first <= 0 || last < first || last <= 1 || limit <= 0 ) return first;
			const auto& e = m_entries[last % m_entries.size( )];
			if ( e.number != last || e.repeat ) return first;
			const auto count = trailing( last - 1 );
			return count > 0 && count <= limit ? (std::min)( first, last - count ) : first;
		}
	};

	// A late command updates input at the server tick, with no extra movement tick.
	inline std::optional<bool> prediction_mode( int command, int last_executed, int tick, int server_tick,
		bool grounded, bool jumping, int repeat_budget ) {
		if ( command <= 0 || server_tick < 0 ) return std::nullopt;
		if ( command > last_executed ) {
			if ( std::int64_t( tick ) == std::int64_t( server_tick ) + command - last_executed - 1 ) return false;
			return std::nullopt;
		}
		const auto late = std::int64_t( last_executed ) - command + 1;
		if ( repeat_budget > 0 && late <= repeat_budget && grounded && !jumping && tick == server_tick ) return true;
		return std::nullopt;
	}
}
