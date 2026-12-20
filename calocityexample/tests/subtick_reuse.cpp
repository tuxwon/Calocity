#include <core/systems/systems.hpp>
#include <utilities/subtick_steps.hpp>
#include <core/features/movement/subtick_strafe_math.hpp>
#include <signatures/game_addresses.hpp>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <new>
#include <stdexcept>

namespace { std::size_t heap_allocations{}; }
void* operator new( std::size_t size ) {
	++heap_allocations;
	if ( auto result = std::malloc( size ? size : 1 ) ) return result;
	throw std::bad_alloc{};
}
void operator delete( void* value ) noexcept { std::free( value ); }
void operator delete( void* value, std::size_t ) noexcept { std::free( value ); }

namespace {
	void require( bool value, const char* message ) { if ( !value ) throw std::runtime_error( message ); }
	template<typename T> struct message { std::array<std::byte, proto::message_impl_offset> header{}; T value{}; };
	struct rep { int allocated{}; void* elements[64]{}; };
	struct fixture {
		message<proto::base_usercmd_pb> base{};
		systems::input::usercmd command{};
		std::array<message<proto::subtick_move_step>, 64> steps{};
		rep storage{};
		int native_allocations{};
		message<proto::in_button_state_pb> buttons{};
		int button_allocations{};
		fixture( ) {
			command.csgo_user_cmd.m_base = reinterpret_cast<proto::base_usercmd_pb*>( &base );
			base.value.m_subtick_moves.m_rep = reinterpret_cast<proto::repeated_ptr_field<proto::subtick_move_step>::rep_t*>( &storage );
			base.value.m_subtick_moves.m_arena = this;
			base.value.m_subtick_moves.m_total_size = 64;
		}
	};
	void* allocate_step( void* arena ) {
		auto& test = *static_cast<fixture*>( arena );
		++test.native_allocations;
		require( test.storage.allocated < 64, "subtick allocation grew without a bound" );
		return &test.steps[test.storage.allocated];
	}
	void* allocate_buttons(void* arena) {
		auto& test = *static_cast<fixture*>(arena);
		++test.button_allocations;
		return &test.buttons;
	}
	std::uintptr_t push_step( std::uintptr_t list, std::uintptr_t raw_step ) {
		auto& values = *reinterpret_cast<proto::repeated_ptr_field<proto::subtick_move_step>*>( list );
		values.m_rep->elements[values.m_current_size++] = reinterpret_cast<void*>( raw_step );
		++values.m_rep->allocated_size;
		return raw_step;
	}
}
namespace xui::binds { void register_setting( setting* ) {} }
namespace logging::console { void print_raw( const char* ) {} }
namespace memory {
	std::uintptr_t resolve_signature( const signatures::signature_t& signature ) {
		if ( &signature == &patterns::subtick_move_alloc ) return reinterpret_cast<std::uintptr_t>( &allocate_step );
		if ( &signature == &patterns::utl_vector_push ) return reinterpret_cast<std::uintptr_t>( &push_step );
		if ( &signature == &patterns::button_state_alloc ) return reinterpret_cast<std::uintptr_t>( &allocate_buttons );
		throw std::runtime_error( "unexpected native service in subtick reuse test" );
	}
}
namespace systems {
	std::uint32_t schemas::lookup( const char*, std::uint32_t ) { std::abort( ); }
	std::uintptr_t entities::lookup( std::uint32_t ) const { std::abort( ); }
}

int main( ) {
	using namespace features::movement::subtick_strafe_math;
	fixture test;
	systems::input input;
	// Sparse commands must have their actual edited buttons available to
	// prediction, even before the later CRC/input apply stage creates a PB.
	{
		const auto arena = reinterpret_cast<std::uintptr_t>(&test) | 2;
		std::memcpy(test.base.header.data() + 8, &arena, sizeof(arena));
		test.command.buttons.value = 3;
		test.command.buttons.value_changed = 1;
		test.command.buttons.value_scroll = 2;
		require(input.sync_buttons(&test.command) && test.button_allocations == 1,
			"sparse prediction command did not allocate its button PB");
		require(test.buttons.value.buttonstate1() == 3 && test.buttons.value.buttonstate2() == 1 &&
			test.buttons.value.buttonstate3() == 2, "prediction button PB lost held/changed/scroll states");
		test.command.buttons.value = 2;
		require(input.sync_buttons(&test.command) && test.button_allocations == 1 && test.buttons.value.buttonstate1() == 2,
			"re-edited prediction command reallocated or retained old buttons");
		fixture indirect;
		auto indirect_arena = reinterpret_cast<std::uintptr_t>(&indirect);
		const auto bits = reinterpret_cast<std::uintptr_t>(&indirect_arena) | 1;
		std::memcpy(indirect.base.header.data() + 8, &bits, sizeof(bits));
		require(input.sync_buttons(&indirect.command) && indirect.button_allocations == 1,
			"prediction button allocator did not honor indirect native arena");
		require(!input.sync_buttons(nullptr), "invalid prediction command accepted");
	}
	auto& moves = test.base.value.m_subtick_moves;
	for ( int i = 0; i < 32; ++i ) {
		const auto step = input.acquire_subtick_step( &moves );
		require( step != nullptr, "initial command allocation failed" );
		step->set_when( float( i ) / 32 ); step->set_button( 0 );
		step->set_analog_forward_delta( .1f ); step->set_yaw_delta( .2f );
	}
	// The arena can hold 64 messages; reaching the command limit must still stop.
	require( !input.acquire_subtick_step( &moves ) && test.native_allocations == 32, "allocator must enforce the 32-step command limit" );
	const auto attack = moves.mutable_at( 3 );
	attack->set_button( 1 ); attack->set_pressed( true );
	const auto attack_copy = *attack;
	const auto attack2 = moves.mutable_at( 6 );
	attack2->set_button( 1ull << 11 ); attack2->set_pressed( false );
	const auto jump = moves.mutable_at( 9 ); jump->set_button( 2 ); jump->set_pressed( true );
	input.desubtick( &test.command );
	require( moves.size( ) == 2 && moves.mutable_at( 0 ) == attack && moves.mutable_at( 1 ) == attack2, "old analog and jump samples must be removed, retaining both shot transitions in order" );
	require( std::memcmp( attack, &attack_copy, sizeof( attack_copy ) ) == 0, "shot timing and native aim deltas must survive cleanup" );
	for ( int i = 0; i < test.storage.allocated; ++i )
		for ( int j = i + 1; j < test.storage.allocated; ++j )
			require( test.storage.elements[i] != test.storage.elements[j], "compaction duplicated an arena-owned message pointer" );
	const auto allocation_baseline = test.native_allocations;
	const auto heap_baseline = heap_allocations;
	const auto start = std::chrono::steady_clock::now( );
	constexpr int edits = 100000;
	for ( int edit = 0; edit < edits; ++edit ) {
		input.desubtick( &test.command );
		// Recreate bhop transitions, then fill only the available strafe budget.
		for ( bool pressed : { false, true } ) {
			const auto step = input.acquire_subtick_step( &moves );
			step->set_button( 2 ); step->set_pressed( pressed ); step->set_when( .5f );
		}
		const auto samples = available_steps( moves.size( ), true );
		for ( int i = 0; i < samples; ++i ) {
			const auto step = input.acquire_subtick_step( &moves );
			step->set_when( float( i ) / samples ); step->set_analog_forward_delta( .1f );
		}
		subtick_steps::sort( &test.base.value );
		require( moves.size( ) == 31, "repeated command edits accumulated strafe/jump samples or consumed the shot reservation" );
		for ( int i = 1; i < moves.size( ); ++i ) require( moves.mutable_at( i - 1 )->when( ) <= moves.mutable_at( i )->when( ), "subtick order is invalid" );
	}
	const auto elapsed = std::chrono::duration<double, std::milli>( std::chrono::steady_clock::now( ) - start ).count( );
	require( test.native_allocations == allocation_baseline, "repeated edits kept allocating instead of reusing cleared slots" );
	require( heap_allocations == heap_baseline, "command cleanup and sorting must not allocate on the heap" );
	std::cout << "Subtick reuse passed: " << edits << " edits, <=32 samples, 0 further native/heap allocations, " << elapsed << " ms\n";
}
