#include <Windows.h>
#include <utilities/command_repeats.hpp>
#include <utilities/proto/proto.hpp>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {
	void require( bool condition, const char* message ) { if ( !condition ) throw std::runtime_error( message ); }
	template<typename T> struct message { std::byte header[proto::message_impl_offset]{}; T value{}; };
	struct angles { float x{}, y{}, z{}; };
	struct command {
		int command_number{ 11 };
		proto::csgo_usercmd_pb csgo_user_cmd{};
		struct { std::uint64_t value{}, value_changed{}, value_scroll{}; } buttons{};
	};
	void check_input( ) {
		message<proto::msg_qangle> view;
		message<proto::base_usercmd_pb> base;
		message<proto::subtick_move_step> step;
		proto::repeated_ptr_field<proto::subtick_move_step>::rep_t rep{ 1, { &step } };
		base.value.m_viewangles = reinterpret_cast<proto::msg_qangle*>( &view );
		base.value.m_client_tick = 101;
		base.value.m_forwardmove = 1.f;
		auto previous = base.value;
		previous.m_client_tick = 100;
		command cmd;
		cmd.csgo_user_cmd.m_base = reinterpret_cast<proto::base_usercmd_pb*>( &base );
		cmd.csgo_user_cmd.set_attack1_start_history_index( -1 );
		cmd.csgo_user_cmd.set_attack2_start_history_index( -1 );
		auto eligible = [&] { return command_repeats::equivalent_input( cmd, previous, 10, 0, angles{} ); };
		require( eligible( ), "steady grounded input should be repeatable" );
		for ( unsigned options = 0; options < 8; ++options ) {
			cmd.csgo_user_cmd.m_is_predicting_body_shot_fx = ( options & 1 ) != 0;
			cmd.csgo_user_cmd.m_is_predicting_head_shot_fx = ( options & 2 ) != 0;
			cmd.csgo_user_cmd.m_is_predicting_kill_ragdolls = ( options & 4 ) != 0;
			require( eligible( ), "FX prediction options must not prevent idle charging" );
		}
		require( cmd.csgo_user_cmd.m_is_predicting_body_shot_fx && cmd.csgo_user_cmd.m_is_predicting_head_shot_fx &&
			cmd.csgo_user_cmd.m_is_predicting_kill_ragdolls, "charging must retain FX prediction options" );
		command_repeats::input_history<proto::base_usercmd_pb, angles> history;
		history.begin( 10 ); history.current = { 10, previous, {}, 0, false };
		history.begin( 11 );
		command_repeats::window edits;
		edits.record( 10, false, 3 );
		auto repeat_edit = [&] {
			history.begin( cmd.command_number );
			const auto& p = history.previous;
			const auto ok = command_repeats::equivalent_input( cmd, p.base, p.number, p.buttons, p.angles );
			history.current = { cmd.command_number, base.value, {}, cmd.buttons.value, false };
			return edits.record( cmd.command_number, ok, 3 );
		};
		require( repeat_edit( ) && repeat_edit( ) && history.previous.number == 10,
			"editing the same command must retain the preceding distinct baseline and repeat decision" );
		require( edits.advertise( 11, 3 ) == 10, "subtick overwrites must not cancel charging" );
		cmd.csgo_user_cmd.set_attack1_start_history_index( 0 );
		require( !eligible( ) && cmd.csgo_user_cmd.attack1_start_history_index( ) == 0, "shot history must force a real command and remain intact" );
		require( !repeat_edit( ) && edits.advertise( 11, 3 ) == 11, "a firing overwrite must immediately release the current command" );
		require( command_repeats::inspect_input( cmd, previous, 10, 0, angles{} ) == command_repeats::input_block::shot,
			"charging diagnostics must distinguish actual shot history from FX options" );
		cmd.csgo_user_cmd.set_attack1_start_history_index( -1 );
		require( !repeat_edit( ), "an already advertised real command cannot become hidden on a later overwrite" );
		history.begin( 12 ); require( history.previous.number == 11, "a new command must advance the baseline once" );
		history.begin( 30 ); require( history.previous.number == 0, "command gaps must discard the baseline" );
		history.begin( 1 ); require( history.previous.number == 0, "command rollback must discard the baseline" );
		cmd.buttons.value_changed = 1;
		require( !eligible( ), "attack edge must be immediate" ); cmd.buttons.value_changed = 0;
		cmd.buttons.value_scroll = 2;
		require( !eligible( ), "scroll input must be immediate" ); cmd.buttons.value_scroll = 0;
		view.value.m_y = 30.f;
		require( !eligible( ) && view.value.m_y == 30.f, "aim changes must be immediate and retain camera intent" ); view.value.m_y = 0.f;
		base.value.m_forwardmove = 0.f;
		require( !eligible( ), "changed movement must flush" ); base.value.m_forwardmove = 1.f;
		base.value.m_weaponselect = 7;
		require( !eligible( ), "weapon selection must flush" ); base.value.m_weaponselect = 0;
		base.value.m_subtick_moves = { nullptr, 1, 1, &rep };
		require( eligible( ), "zero alignment sample is harmless" );
		step.value.set_button( 2 ); step.value.set_pressed( true );
		require( !eligible( ) && step.value.button( ) == 2 && step.value.m_pressed, "subtick jump must be preserved" );
		step.value.m_has_bits.clear( 0x3u );
		require( eligible( ), "cleared protobuf fields must not become phantom button events" );
		step.value = {}; step.value.set_analog_left_delta( 0.1f );
		require( !eligible( ), "strafe deltas must be immediate" );
		step.value = {}; step.value.set_yaw_delta( 0.1f );
		require( !eligible( ), "subtick aim must be immediate" );
		step.value = {}; base.value.m_forwardmove = std::numeric_limits<float>::infinity( ); previous.m_forwardmove = base.value.m_forwardmove;
		require( !eligible( ), "nonfinite input must never be repeated" );
	}
	void check_window( ) {
		command_repeats::window w;
		require( !w.record( 100, true, 2 ), "missing predecessor must not charge" );
		require( w.advertise( 100, 2 ) == 100, "first command must be real" );
		require( w.record( 101, true, 2 ) && w.record( 102, true, 2 ), "budget should allow two repeats" );
		require( w.advertise( 102, 2 ) == 100, "packet range must stop at preceding real command" );
		require( !w.record( 103, true, 2 ) && w.advertise( 103, 2 ) == 103, "exhausted budget must flush pending commands" );
		require( w.first_to_send( 103, 103, 2 ) == 101, "release must reinsert repeats even after server substitutes advanced past them" );
		require( w.first_to_send( 99, 103, 2 ) == 99, "expansion must preserve existing earlier pending commands" );
		require( w.first_to_send( 103, 103, 1 ) == 103, "replay must respect changed server limits" );
		w.record( 104, true, 2 );
		require( !w.record( 105, false, 2 ) && w.advertise( 105, 2 ) == 105, "real firing input must immediately release backlog" );
		require( !w.record( 105, true, 2 ), "already advertised command cannot become a repeat" );
		w.record( 106, true, 2 ); w.record( 107, true, 2 );
		require( w.advertise( 107, 1 ) == 107, "reduced budget must flush" );
		require( !w.record( 110, true, 2 ), "sequence gap must discard stale records" );
		require( !w.record( 1, true, 2 ) && w.advertise( 1, 2 ) == 1, "new connection sequence must reset" );
		w.reset( );
		for ( int n = 1; n < 5000; ++n ) {
			const auto repeat = w.record( n, n % 7 != 0, 3 );
			const auto visible = w.advertise( n, 3 );
			require( visible > 0 && visible <= n && n - visible <= 3, "ring wrap must retain valid bounded ranges" );
			if ( !repeat ) require( visible == n, "real commands must survive ring wrap" );
		}
		require( w.advertise( 5001, 3 ) == 5001, "unknown command must pass through" );
		w.reset( ); w.record( 100, false, 149 );
		for ( int n = 101; n <= 249; ++n ) require( w.record( n, true, 149 ), "maximum budget must fit the complete ring" );
		require( w.advertise( 249, 149 ) == 100, "149 repeats must still find their preceding real command" );
		require( !w.record( 250, true, 149 ) && w.advertise( 250, 149 ) == 250, "full ring must force a real command" );
		require( w.first_to_send( 250, 250, 149 ) == 101, "full ring must retain the complete repeated prefix" );
	}
}
int main( ) {
	try {
		using namespace command_repeats;
		require( budget( 4, 8, 3 ) == 2 && budget( 4, 2, 8 ) == 1, "budget must obey all engine caps" );
		require( budget( 4, 0, 8 ) == 3, "nonpositive message cap follows DLL behavior" );
		require( budget( std::nullopt, 8, 8 ) == 0 && budget( 4, std::nullopt, 8 ) == 0 && budget( 4, 8, std::nullopt ) == 0, "missing convars must disable repeats" );
		require( budget( 1, 8, 8 ) == 0 && budget( -2, 8, 8 ) == 0 && budget( 4, 8, 0 ) == 0, "unsupported or prohibited limits must pass through" );
		require( budget( 1000, 1000, 1000 ) == 149, "budget must fit command history" );
		check_input( ); check_window( );
		require( prediction_mode( 103, 100, 202, 200, false, false, 0 ) == false, "normal prediction must retain tick progression" );
		require( prediction_mode( 100, 100, 200, 200, true, false, 1 ) == true, "eligible late command must use zero-time prediction" );
		require( !prediction_mode( 99, 100, 200, 200, true, false, 1 ), "over-budget late command must be rejected" );
		require( !prediction_mode( 100, 100, 200, 200, false, false, 2 ) && !prediction_mode( 100, 100, 200, 200, true, true, 2 ), "airborne and jumping late commands must be rejected" );
		require( !prediction_mode( 100, 100, 201, 200, true, false, 2 ) && !prediction_mode( 100, 100, 200, 200, true, false, 0 ), "late prediction requires matching tick and enabled budget" );
		std::cout << "command repeat tests passed\n";
		return 0;
	} catch ( const std::exception& e ) { std::cerr << e.what( ) << '\n'; return 1; }
}
