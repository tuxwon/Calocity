#include <utilities/memory/memory.hpp>
#include <cstring>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {
	void require( bool condition, const char* message ) {
		if ( !condition )
			throw std::runtime_error( message );
	}
}

int main( ) {
	SYSTEM_INFO info{};
	GetSystemInfo( &info );
	const auto page_size = info.dwPageSize;
	auto pages = static_cast<char*>( VirtualAlloc( nullptr, page_size * 2,
		MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE ) );
	if ( !pages )
		return 1;
	int result = 0;
	try {
		DWORD previous{};
		require( VirtualProtect( pages + page_size, page_size, PAGE_NOACCESS, &previous ) != 0,
			"failed to create inaccessible test page" );
		const auto address = reinterpret_cast<std::uintptr_t>( pages );
		std::memcpy( pages, "hello", 6 );
		require( memory::read_string( address ) == "hello", "normal string" );
		require( memory::read_string( address, 3 ) == "hel", "length limit" );
		require( memory::try_read_string( address, 0 ) == std::string{}, "zero length" );
		require( !memory::try_read_string( 0 ), "null pointer must fail" );
		require( memory::read_string( 0 ).empty( ), "null pointer fallback" );
		pages[0] = '\0';
		require( memory::try_read_string( address ) == std::string{}, "valid empty string" );
		const auto inaccessible = address + page_size;
		require( !memory::try_read_string( inaccessible ), "inaccessible first byte" );
		require( memory::read_string( inaccessible ).empty( ), "inaccessible pointer fallback" );
		std::memcpy( pages + page_size - 4, "abc", 4 );
		require( memory::read_string( inaccessible - 4 ) == "abc", "terminator at page boundary" );
		pages[page_size - 1] = 'd';
		require( memory::read_string( inaccessible - 4, 4 ) == "abcd", "bounded unterminated string" );
		require( !memory::try_read_string( inaccessible - 4, 5 ), "crossing into inaccessible page" );
		require( memory::read_string( inaccessible - 4, 5 ).empty( ), "discard partial invalid string" );
		require( !memory::try_read_string( (std::numeric_limits<std::uintptr_t>::max)( ) - 2, 8 ),
			"address overflow" );
		require( diag::g_probe_scope_depth == 0, "probe scope must unwind after a fault" );
		std::cout << "PASS: normal, empty, bounded, null, inaccessible, page-boundary, overflow and probe-scope checks\n";
	} catch ( const std::exception& error ) {
		std::cerr << error.what( ) << '\n';
		result = 1;
	}
	VirtualFree( pages, 0, MEM_RELEASE );
	return result;
}
