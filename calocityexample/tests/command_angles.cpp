#include <core/features/combat/command_angles.hpp>
#include <array>
#include <cstddef>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {
	struct angle_message {
		std::array<std::byte, proto::message_impl_offset> header{};
		proto::msg_qangle value{};
		proto::msg_qangle* raw( ) { return reinterpret_cast<proto::msg_qangle*>( this ); }
	};
	static_assert( offsetof( angle_message, value ) == proto::message_impl_offset );
	void require( bool condition, const char* message ) {
		if ( !condition )
			throw std::runtime_error( message );
	}
}

int main( ) {
	using namespace features::combat::command_angles;
	try {
		angle_message body;
		angle_message history;
		proto::base_usercmd_pb base{};
		base.m_viewangles = body.raw( );
		proto::input_history_entry entry{};
		entry.m_view_angles = history.raw( );
		require( write( base.mutable_viewangles( ), { 89.0f, -150.0f, 0.0f } ), "anti-aim setup" );
		const auto body_bits = body.value.m_has_bits.bits[0];
		require( write( entry.mutable_view_angles( ), { -12.0f, 80.0f, 0.0f } ), "shot history write" );
		require( write_shot_base( &base, { -12.0f, 80.0f, 0.0f }, true, true ), "silent shot" );
		require( body.value.x( ) == 89.0f && body.value.y( ) == -150.0f &&
			body.value.m_has_bits.bits[0] == body_bits, "silent history shot changed anti-aim/movement intent" );
		require( history.value.x( ) == -12.0f && history.value.y( ) == 80.0f,
			"silent shot lost its history direction" );
		require( write_shot_base( &base, { -12.0f, 80.0f, 0.0f }, false, true ) &&
			body.value.x( ) == -12.0f && body.value.y( ) == 80.0f, "visible shot did not update base" );
		require( write_shot_base( &base, { 25.0f, 45.0f, 0.0f }, true, false ) &&
			body.value.x( ) == 25.0f && body.value.y( ) == 45.0f, "history-free fallback lost firing direction" );
		require( write( &body.value, { 179.9f, 550.0f, 17.0f } ) && body.value.x( ) == 89.0f &&
			body.value.y( ) == -170.0f && body.value.z( ) == 0.0f, "angle limits or stale roll" );
		require( write( &body.value, { -179.9f, -550.0f, 0.0f } ) &&
			body.value.x( ) == -89.0f && body.value.y( ) == 170.0f, "negative angle limits" );
		require( write( &history.value, { 0.0f, 0.0f, 12.0f }, true ) && history.value.z( ) == 12.0f,
			"explicit no-spread history roll was discarded" );
		const auto previous = body.value;
		require( !write( &body.value, { (std::numeric_limits<float>::infinity)( ), 0.0f, 0.0f } ) &&
			body.value.x( ) == previous.x( ) && body.value.y( ) == previous.y( ), "non-finite write corrupted angles" );
		require( !write( nullptr, {} ) && !write_shot_base( nullptr, {}, true, true ), "null messages" );
		std::cout << "PASS: silent/visible shots, history-free fallback, anti-aim intent, angle limits, roll and invalid inputs\n";
	} catch ( const std::exception& error ) {
		std::cerr << error.what( ) << '\n';
		return 1;
	}
	return 0;
}
