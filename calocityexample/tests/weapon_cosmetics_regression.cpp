// Runs the production paint/model refresh path against engine-call substitutes.
#include <core/features/changer/weapon_cosmetics.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <iostream>
#include <map>
#include <limits>
#include <stdexcept>

namespace {
	using namespace features::changer;
	void require( bool condition, const char* message ) { if ( !condition ) throw std::runtime_error( message ); }
	struct entity { std::array<std::byte, 0x3000> bytes{}; std::uintptr_t address( ) { return reinterpret_cast<std::uintptr_t>( bytes.data( ) ); } };
	entity weapon, item, pawn, arms, hud, decoy, weapon_node, arms_node, hud_node, decoy_node, identity;
	std::uintptr_t model_resource{ 0x12340000 };
	std::array<std::byte, 0x48 * 8> attributes{};
	std::array<std::uintptr_t, 11> vtable{};
	std::array<std::byte, 32> owner_instruction{};
	std::map<std::uint32_t, std::uintptr_t> entities;
	std::map<std::uintptr_t, std::string> names;
	std::vector<std::string> calls;
	bool missing{}, bad_target{}, defer_model_load{};
	constexpr auto handle = 0x12345u;
	template<typename T> void put( std::uintptr_t address, T value ) { memory::write<T>( address, value ); }
	void set_name( std::uintptr_t entity, const char* name ) {
		names[entity] = name;
		const auto node = memory::read<std::uintptr_t>( entity + 0x330 );
		put( node + 0x140 + 0xA8, names[entity].c_str( ) );
	}
	void set_attribute( std::uintptr_t iv, const char* name, float value ) {
		const auto index = std::string_view( name ) == "set item texture prefab" ? 6 : std::string_view( name ) == "set item texture seed" ? 7 : 8;
		auto count = memory::read<int>( iv + 0x210 );
		for ( int i = 0; i <= count; ++i ) {
			const auto entry = reinterpret_cast<std::uintptr_t>( attributes.data( ) ) + i * 0x48;
			if ( i < count && memory::read<std::uint16_t>( entry + 0x30 ) != index ) continue;
			put<std::uint16_t>( entry + 0x30, static_cast<std::uint16_t>( index ) ); put( entry + 0x34, value );
			if ( i == count ) put( iv + 0x210, count + 1 );
			return;
		}
	}
	void remove_attribute( std::uintptr_t iv, int index ) {
		auto count = memory::read<int>( iv + 0x210 );
		for ( int i = 0; i < count; ++i ) {
			const auto entry = reinterpret_cast<std::uintptr_t>( attributes.data( ) ) + i * 0x48;
			if ( memory::read<std::uint16_t>( entry + 0x30 ) == index ) {
				std::memmove( reinterpret_cast<void*>( entry ), reinterpret_cast<void*>( entry + 0x48 ), ( count - i - 1 ) * 0x48 );
				put( iv + 0x210, count - 1 ); return;
			}
		}
	}
	void composite( std::uintptr_t owner, bool force ) { require( owner == weapon.address( ) + 0x610 && force, "material refresh must use decoded owner offset, not +0x608" ); calls.emplace_back( "material" ); }
	void post( std::uintptr_t, int ) { throw std::runtime_error( "weapon network lifecycle callback must not be invoked by cosmetic refresh" ); }
	void skin( std::uintptr_t entity, bool force ) { require( entity == weapon.address( ) && force, "wrong skin refresh arguments" ); calls.emplace_back( "skin" ); }
	void mesh( std::uintptr_t node, std::uint64_t mask ) { put( node + 0x140 + 0x208, mask ); calls.emplace_back( "mesh" ); }
	void invalidate( std::uintptr_t iv ) { require( iv == item.address( ), "wrong item description receiver" ); calls.emplace_back( "description" ); }
	void model( std::uintptr_t entity, const char* name ) { set_name( entity, name ); calls.emplace_back( "model" ); if ( defer_model_load ) model_resource = 0; }
	void subclass( std::uintptr_t entity ) { require( entity == weapon.address( ), "wrong subclass receiver" ); calls.emplace_back( "subclass" ); }
	void setup( ) {
		put( weapon.address( ), reinterpret_cast<std::uintptr_t>( vtable.data( ) ) ); vtable[10] = reinterpret_cast<std::uintptr_t>( &post );
		for ( auto [entity, node] : { std::pair{ weapon.address( ), weapon_node.address( ) }, { arms.address( ), arms_node.address( ) }, { hud.address( ), hud_node.address( ) }, { decoy.address( ), decoy_node.address( ) } } ) {
			put( entity + 0x330, node ); put( node + 0x1e0, reinterpret_cast<std::uintptr_t>( &model_resource ) );
		}
		put( weapon.address( ) + 0x10, identity.address( ) ); put( identity.address( ) + 0x10, handle );
		put<std::uint32_t>( weapon.address( ) + 0x520, 2 ); entities[2] = pawn.address( );
		put<bool>( item.address( ) + 0x1e8, true );
		set_name( weapon.address( ), "default_knife.vmdl" ); set_name( hud.address( ), "default_knife.vmdl" ); set_name( decoy.address( ), "another_weapon.vmdl" );
		put<std::uint32_t>( pawn.address( ) + 0x1DD8, 1 ); entities[1] = arms.address( ); entities[handle] = weapon.address( );
		put<std::uint32_t>( hud.address( ) + 0x520, handle ); put<std::uint32_t>( decoy.address( ) + 0x520, handle + 1 ); entities[handle + 1] = decoy.address( );
		put( arms_node.address( ) + 0x40, decoy_node.address( ) ); put( decoy_node.address( ) + 0x30, decoy.address( ) ); put( decoy_node.address( ) + 0x48, hud_node.address( ) ); put( hud_node.address( ) + 0x30, hud.address( ) );
		put( item.address( ) + 0x218, reinterpret_cast<std::uintptr_t>( attributes.data( ) ) );
		put<std::uint16_t>( item.address( ) + 0x1BA, 42 ); put<int>( weapon.address( ) + 0x18B4, -1 ); put<float>( weapon.address( ) + 0x18B0, .25f );
		put<std::uint32_t>( weapon.address( ) + 0x380, 0x10203040 );
		put<std::uint32_t>( reinterpret_cast<std::uintptr_t>( owner_instruction.data( ) ) + 3, 0x610 );
		const auto delta = reinterpret_cast<std::intptr_t>( &composite ) - reinterpret_cast<std::intptr_t>( owner_instruction.data( ) ) - 14;
		require( delta >= INT32_MIN && delta <= INT32_MAX, "test instruction must reach callback" );
		put<std::int32_t>( reinterpret_cast<std::uintptr_t>( owner_instruction.data( ) ) + 10, static_cast<std::int32_t>( delta + ( bad_target ? 1 : 0 ) ) );
	}
}
namespace logging::console { void print_raw( const char* ) {} }
namespace xui::binds { void register_setting( setting* ) {} }
namespace memory {
	std::string read_string( std::uintptr_t pointer, std::size_t maximum ) { if ( !pointer ) return {}; const auto* text = reinterpret_cast<const char*>( pointer ); return std::string( text, strnlen_s( text, maximum ) ); }
	std::uintptr_t resolve_signature( const signatures::signature_t& signature ) {
		if ( &signature == &patterns::weapon_update_skin ) return missing ? 0 : reinterpret_cast<std::uintptr_t>( &skin );
		if ( &signature == &patterns::weapon_update_composite_material ) return reinterpret_cast<std::uintptr_t>( &composite );
		if ( &signature == &patterns::weapon_set_mesh_group_mask ) return reinterpret_cast<std::uintptr_t>( &mesh );
		if ( &signature == &patterns::econ_item_view_set_attribute ) return reinterpret_cast<std::uintptr_t>( &set_attribute );
		if ( &signature == &patterns::econ_item_view_remove_attribute ) return reinterpret_cast<std::uintptr_t>( &remove_attribute );
		if ( &signature == &patterns::econ_item_view_invalidate_description ) return reinterpret_cast<std::uintptr_t>( &invalidate );
		if ( &signature == &patterns::set_player_model ) return reinterpret_cast<std::uintptr_t>( &model );
		if ( &signature == &patterns::weapon_update_subclass ) return reinterpret_cast<std::uintptr_t>( &subclass );
		if ( &signature == &patterns::weapon_composite_owner ) return reinterpret_cast<std::uintptr_t>( owner_instruction.data( ) );
		throw std::runtime_error( "unexpected signature" );
	}
}
namespace systems {
	std::uintptr_t entities::lookup( std::uint32_t handle ) const {
		// Match the repository's lookup: it resolves the entry-index portion.
		if ( !handle || handle == 0xffffffffu ) return 0;
		for ( const auto& [key, entity] : ::entities ) if ( ( key & 0x7fff ) == ( handle & 0x7fff ) ) return entity;
		return 0;
	}
	std::uint32_t schemas::lookup( const char* owner, std::uint32_t field ) {
		struct entry { const char* owner; std::uint32_t hash; std::uint32_t offset; };
		static constexpr entry fields[]{
			{ "C_EconItemView", "m_iItemDefinitionIndex"_hash, 0x1BA }, { "C_EconItemView", "m_iItemID"_hash, 0x1C8 },
			{ "C_EconItemView", "m_iItemIDHigh"_hash, 0x1D0 }, { "C_EconItemView", "m_iItemIDLow"_hash, 0x1D4 },
			{ "C_EconItemView", "m_iAccountID"_hash, 0x1D8 }, { "C_EconItemView", "m_bInitialized"_hash, 0x1E8 },
			{ "C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"_hash, 0x1B8 }, { "C_EconItemView", "m_bDisallowSOC"_hash, 0x1E9 },
			{ "C_EconEntity", "m_nFallbackPaintKit"_hash, 0x18A8 }, { "C_EconEntity", "m_nFallbackSeed"_hash, 0x18AC },
			{ "C_EconEntity", "m_flFallbackWear"_hash, 0x18B0 }, { "C_EconEntity", "m_nFallbackStatTrak"_hash, 0x18B4 },
			{ "C_BaseEntity", "m_nSubclassID"_hash, 0x380 }, { "C_BaseEntity", "m_pGameSceneNode"_hash, 0x330 },
			{ "C_BaseEntity", "m_hOwnerEntity"_hash, 0x520 }, { "CSkeletonInstance", "m_modelState"_hash, 0x140 },
			{ "CEntityInstance", "m_pEntity"_hash, 0x10 }, { "CEntityIdentity", "m_flags"_hash, 0x30 },
			{ "CModelState", "m_hModel"_hash, 0xa0 },
			{ "CModelState", "m_ModelName"_hash, 0xA8 }, { "CModelState", "m_MeshGroupMask"_hash, 0x208 },
			{ "C_CSPlayerPawn", "m_hHudModelArms"_hash, 0x1DD8 }, { "CGameSceneNode", "m_pChild"_hash, 0x40 },
			{ "CGameSceneNode", "m_pNextSibling"_hash, 0x48 }, { "CGameSceneNode", "m_pOwner"_hash, 0x30 }
		};
		for ( const auto& value : fields ) if ( value.hash == field && std::string_view( value.owner ) == owner ) return value.offset;
		throw std::runtime_error( "unexpected schema field" );
	}
}
int main( int argc, char** argv ) {
	try {
		missing = argc > 1 && std::string_view( argv[1] ) == "--missing";
		bad_target = argc > 1 && std::string_view( argv[1] ) == "--bad-target";
		setup( );
		settings::changer::applied_skin selection{ 38, .01f, 123, true };
		const auto target = cosmetics::desired( 507, handle, 1234, selection );
		if ( missing || bad_target ) {
			const auto before = item.bytes;
			require( !cosmetics::ready( true ) && !cosmetics::write( weapon.address( ), item.address( ), target ), "unresolved native refresh must prevent item mutation" );
			require( !cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), 507, false ), "unresolved refresh must not report success" );
			require( calls.empty( ) && before == item.bytes, "blocked apply changed native state" );
		} else {
			require( cosmetics::ready( true ), "complete bindings should be ready" );
			require( cosmetics::owned_weapon( pawn.address( ), handle ) == weapon.address( ), "live owned weapon must resolve" );
			require( !cosmetics::owned_weapon( pawn.address( ), handle + ( 1u << 15 ) ), "stale serial at a reused weapon index must be rejected" );
			put<std::uint32_t>( identity.address( ) + 0x30, 0x200 );
			require( !cosmetics::owned_weapon( pawn.address( ), handle ), "entity pending deletion must be rejected" );
			put<std::uint32_t>( identity.address( ) + 0x30, 1 ); put<std::uint32_t>( identity.address( ) + 0x10, handle + ( 1u << 15 ) );
			require( cosmetics::owned_weapon( pawn.address( ), handle ) == weapon.address( ), "reference handle must account for identity serial adjustment" );
			put<std::uint32_t>( identity.address( ) + 0x30, 0 ); put( identity.address( ) + 0x10, handle );
			cosmetics::tracked pending{}; pending.weapon = weapon.address( );
			put<bool>( item.address( ) + 0x1e8, false );
			const auto before_initialization = item.bytes;
			require( !cosmetics::prepare( weapon.address( ), item.address( ), pending ) && !cosmetics::write( weapon.address( ), item.address( ), target ) &&
				!cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), 507, false ), "new purchase must finish econ initialization before any writes or callbacks" );
			require( !pending.captured && calls.empty( ) && before_initialization == item.bytes, "pending purchase was mutated" );
			put<bool>( item.address( ) + 0x1e8, true ); model_resource = 0;
			require( !cosmetics::prepare( weapon.address( ), item.address( ), pending ) && !cosmetics::write( weapon.address( ), item.address( ), target ), "allocated model handle with unloaded model must defer skin apply" );
			model_resource = 0x12340000;
			require( !cosmetics::prepare( weapon.address( ), item.address( ), pending ) && !pending.captured, "first ready frame must not refresh a new entity" );
			require( cosmetics::prepare( weapon.address( ), item.address( ), pending ) && pending.captured, "saved selection must become applicable after model initialization settles" );
			cosmetics::original original;
			require( cosmetics::capture( weapon.address( ), item.address( ), original ), "original capture failed" );
			require( cosmetics::write( weapon.address( ), item.address( ), target ), "paint write failed" );
			require( cosmetics::read( weapon.address( ), item.address( ) ) == target, "fallbacks, full/split item identity, flags and paint attributes must agree" );
			for ( int change = 0; change < 3; ++change ) {
				auto edited = selection; if ( change == 0 ) edited.wear = .5f; else if ( change == 1 ) edited.seed = 999; else edited.stattrak = false;
				require( cosmetics::read( weapon.address( ), item.address( ) ) != cosmetics::desired( 507, handle, 1234, edited ), "same paint with changed wear/seed/StatTrak must need another apply" );
			}
			calls.clear( );
			require( cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), 507, false, "knife_custom.vmdl", cosmetics::subclass_token( 507 ) ), "knife refresh failed" );
			require( names[weapon.address( )] == "knife_custom.vmdl" && names[hud.address( )] == "knife_custom.vmdl", "knife model must update world and matching first-person entity" );
			require( names[decoy.address( )] == "another_weapon.vmdl", "first HUD child belongs to a different weapon and must remain unchanged" );
			require( calls.size( ) >= 3 && calls[calls.size( ) - 3] == "material" && calls[calls.size( ) - 2] == "skin" && calls.back( ) == "description", "native paint refresh must run without re-entering the weapon network callback" );
			put<std::uint32_t>( hud.address( ) + 0x520, handle + ( 1u << 15 ) ); names[hud.address( )] = "old_serial.vmdl";
			cosmetics::sync_view_model( pawn.address( ), weapon.address( ), 507, false, "knife_custom.vmdl" );
			require( names[hud.address( )] == "old_serial.vmdl", "HUD entity for a deleted serial must not be changed when its index is reused" );
			put( hud.address( ) + 0x520, handle );
			put<std::uint64_t>( hud_node.address( ) + 0x348, 0 );
			cosmetics::sync_view_model( pawn.address( ), weapon.address( ), 60, true );
			require( memory::read<std::uint64_t>( hud_node.address( ) + 0x348 ) == 18, "silenced legacy weapon requires legacy mesh plus silencer bit" );
			put<std::uintptr_t>( arms_node.address( ) + 0x40, 0 );
			cosmetics::sync_view_model( pawn.address( ), weapon.address( ), 61, false );
			put( arms_node.address( ) + 0x40, decoy_node.address( ) ); set_name( hud.address( ), "recreated.vmdl" );
			cosmetics::sync_view_model( pawn.address( ), weapon.address( ), 507, false, "knife_custom.vmdl" );
			require( names[hud.address( )] == "knife_custom.vmdl", "late or recreated HUD model must be repaired even without selection change" );
			require( cosmetics::write( weapon.address( ), item.address( ), original.item ) && cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), original.item.definition, false, original.model, original.subclass ), "original restoration failed" );
			require( cosmetics::read( weapon.address( ), item.address( ) ) == original.item && names[hud.address( )] == original.model && memory::read<int>( item.address( ) + 0x210 ) == 0, "deselection must restore item identity, missing attributes and original knife model" );
			calls.clear( ); defer_model_load = true;
			require( !cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), 507, false, "async_knife.vmdl", cosmetics::subclass_token( 507 ) ), "replacement model load must defer material refresh" );
			require( std::find( calls.begin( ), calls.end( ), "material" ) == calls.end( ), "unloaded replacement model reached the material generator" );
			defer_model_load = false; model_resource = 0x12340000;
			require( cosmetics::refresh( weapon.address( ), item.address( ), pawn.address( ), 507, false, "async_knife.vmdl", cosmetics::subclass_token( 507 ) ), "pending model replacement must succeed after loading" );
			put<int>( item.address( ) + 0x210, 16385 );
			require( !cosmetics::read( weapon.address( ), item.address( ) ) && !cosmetics::write( weapon.address( ), item.address( ), target ), "malformed attribute count must prevent mutation" );
			put<int>( item.address( ) + 0x210, 0 ); auto invalid = target; invalid.wear = std::numeric_limits<float>::quiet_NaN( );
			require( !cosmetics::write( weapon.address( ), item.address( ), invalid ), "invalid wear must not enter native refresh" );
		}
		std::cout << "weapon cosmetics tests passed\n";
	} catch ( const std::exception& e ) { std::cerr << e.what( ) << '\n'; return 1; }
}
