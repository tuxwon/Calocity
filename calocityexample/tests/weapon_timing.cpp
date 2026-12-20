#include <utilities/weapon_timing.hpp>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {
	void require( bool condition, const char* message ) { if ( !condition ) throw std::runtime_error( message ); }
	void check_clock( ) {
		using weapon_timing::time;
		require( time{ 100, .25f }.reaches( 100, .25f ), "exact attack fraction is ready" );
		require( !time{ 100, .25f }.reaches( 100, .5f ), "same tick must respect attack fraction" );
		require( !time{ 99, .9f }.reaches( 100, 0.f ), "future attack tick must wait" );
		require( time{ 101, 0.f }.reaches( 100, .99f ), "later world tick is ready" );
		for ( auto invalid : { -1.f, 1.f, std::numeric_limits<float>::infinity( ), std::numeric_limits<float>::quiet_NaN( ) } ) {
			require( !time{ 101, invalid }.reaches( 100, 0.f ), "invalid clock must not permit a shot" );
			require( !time{ 101, 0.f }.reaches( 100, invalid ), "invalid attack fraction must not permit a shot" );
		}
		require( weapon_timing::cycle_ticks( .1f ) == 6, "reference rounds cycle time to nearest tick" );
		require( weapon_timing::cycle_ticks( 6.5f / 64.f ) == 7, "half cycle rounds up" );
		for ( auto invalid : { 0.f, -1.f, 61.f, std::numeric_limits<float>::quiet_NaN( ) } )
			require( weapon_timing::cycle_ticks( invalid ) == 0, "invalid cycle must disable correction" );
	}
	void check_rules( ) {
		using weapon_timing::mode;
		weapon_timing::reconciliation r;
		r.bind( 1, 2 );
		r.remember( 10, 106, 106 );
		require( !r.observe( 10, 106, 100, 6 ) && r.rule( ) == mode::unknown, "stock server echo must leave normal timing intact" );
		require( r.adjusted_next( 106, 100, 6 ) == 106, "unconfirmed rule must not adjust cooldown" );
		require( !r.observe( 11, 100, 100, 6 ), "ack requires a tagged native prediction snapshot" );
		require( !r.observe( 10, 102, 100, 6 ) && r.rule( ) == mode::unknown, "unrecognized reduction must not enable instant fire" );
		require( r.observe( 10, 100, 100, 6 ) && r.rule( ) == mode::instant, "exact current-tick server correction selects instant rule" );
		require( r.adjusted_next( 106, 100, 6 ) == 100, "instant rule uses controller tick base" );
		r.remember( 11, 107, 101 );
		require( !r.observe( 11, 101, 101, 6 ), "matching corrected timer keeps instant rule" );
		require( r.observe( 11, 107, 101, 6 ) && r.rule( ) == mode::unknown, "server reverting to original cooldown clears instant rule" );
		// The reference learns cycle-minus-three from an upward correction.
		r.remember( 12, 108, 102 );
		require( r.observe( 12, 105, 102, 6 ) && r.rule( ) == mode::cycle_minus_three, "exact upward cycle correction selects bounded rule" );
		require( r.adjusted_next( 108, 102, 6 ) == 105, "cycle rule subtracts three ticks" );
		require( r.adjusted_next( 104, 102, 6 ) == 104, "cycle rule must never extend a shorter cooldown" );
		r.remember( 13, 103, 106 );
		require( r.observe( 13, 103, 103, 6 ) && r.rule( ) == mode::unknown, "downward original echo clears cycle rule" );
		require( !r.observe( 10, 100, 100, 0 ), "missing cycle cannot activate a rule" );
		require( r.observe( 10, 100, 100, 6 ), "known snapshot can activate again" );
		r.bind( 1, 2 );
		require( r.rule( ) == mode::instant && r.matches( 1, 2 ), "binding same entities retains confirmed timing" );
		require( !r.matches( 1, 3 ) && !r.matches( 4, 2 ) && !r.matches( 0, 2 ), "readiness override must match both current entities" );
		r.bind( 1, 3 );
		require( r.rule( ) == mode::unknown && !r.prediction( 10 ), "weapon switch discards old rule and snapshots" );
		r.remember( 20, 110, 110 );
		r.bind( 4, 3 );
		require( !r.prediction( 20 ), "pawn replacement discards previous life snapshots" );
	}
	void check_ring( ) {
		weapon_timing::reconciliation r;
		r.bind( 1, 2 );
		r.remember( 1, 106, 106 );
		r.remember( 151, 206, 206 );
		require( !r.prediction( 1 ) && r.prediction( 151 )->original == 206, "wrapped slots must reject stale acknowledgements" );
		r.remember( 1, 106, 106 );
		require( r.prediction( 151 ).has_value( ), "very old reprediction must not overwrite current ring" );
		require( !r.observe( 1, 100, 100, 6 ) && !r.observe( -1, 100, 100, 6 ), "invalid acknowledgements must not enable timing" );
		r.remember( 151, 207, 207 );
		require( r.prediction( 151 )->adjusted == 207, "same-command prediction refreshes snapshot" );
		r.observe( 151, 200, 200, 6 );
		require( r.adjusted_next( 206, -1, 6 ) == 206, "invalid controller tick must leave timer intact" );
		r.remember( 152, 208, 200 );
		r.observe( 152, 203, 200, 6 );
		require( r.adjusted_next( 206, (std::numeric_limits<int>::max)( ), 6 ) == 206, "cycle correction must not overflow" );
		r.reset( );
		require( !r.matches( 1, 2 ) && r.rule( ) == weapon_timing::mode::unknown && !r.prediction( 151 ), "reset discards identity, timing and history" );
	}
}
int main( ) {
	try { check_clock( ); check_rules( ); check_ring( ); }
	catch ( const std::exception& error ) { std::cerr << error.what( ) << '\n'; return 1; }
	std::cout << "weapon timing tests passed\n";
}
