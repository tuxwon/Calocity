#include <core/features/changer/weapon_cosmetics.hpp>
#include <utilities/memory/memory.hpp>
#include <utilities/logging/logging.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <cmath>
#include <cstring>

namespace features::changer::cosmetics {
	namespace {
		constexpr std::array<const char*, 3> attribute_names{ "set item texture prefab", "set item texture seed", "set item texture wear" };
		struct bindings {
			std::uintptr_t composite{}, update{}, mesh{}, set_attribute{}, remove_attribute{}, invalidate{}, set_model{}, update_subclass{};
			std::uint32_t owner_offset{};
		};
		const bindings& api( ) {
			static const bindings cached = [] {
				bindings b{ PATTERN( patterns::weapon_update_composite_material ), PATTERN( patterns::weapon_update_skin ),
					PATTERN( patterns::weapon_set_mesh_group_mask ), PATTERN( patterns::econ_item_view_set_attribute ),
					PATTERN( patterns::econ_item_view_remove_attribute ), PATTERN( patterns::econ_item_view_invalidate_description ),
					PATTERN( patterns::set_player_model ), PATTERN( patterns::weapon_update_subclass ) };
				const auto instruction = PATTERN( patterns::weapon_composite_owner );
				if ( instruction ) {
					const auto offset = memory::safe_read<std::uint32_t>( instruction + 3 ).value_or( 0 );
					const auto displacement = memory::safe_read<std::int32_t>( instruction + 10 );
					if ( offset >= 0x100 && offset <= 0x2000 && !( offset & 7 ) && displacement &&
						instruction + 14 + *displacement == b.composite ) b.owner_offset = offset;
				}
				logging::console::print( "[skins] refresh bindings: material {}, skin {}, attributes {}/{}, model {}/{}, composite offset 0x{:X}",
					bool( b.composite ), bool( b.update ), bool( b.set_attribute ), bool( b.remove_attribute ), bool( b.set_model ), bool( b.update_subclass ), b.owner_offset );
				return b;
			}( );
			return cached;
		}
		std::uintptr_t loaded_model( std::uintptr_t entity, std::uintptr_t* scene_node = nullptr ) {
			const auto node = memory::safe_read<std::uintptr_t>( entity + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) ).value_or( 0 );
			if ( scene_node ) *scene_node = node;
			if ( !node ) return 0;
			const auto handle = memory::safe_read<std::uintptr_t>( node + SCHEMA( "CSkeletonInstance", "m_modelState"_hash ) + SCHEMA( "CModelState", "m_hModel"_hash ) ).value_or( 0 );
			return handle ? memory::safe_read<std::uintptr_t>( handle ).value_or( 0 ) : 0;
		}
		std::optional<std::uint32_t> reference_handle( std::uintptr_t entity ) {
			const auto identity = memory::safe_read<std::uintptr_t>( entity + SCHEMA( "CEntityInstance", "m_pEntity"_hash ) ).value_or( 0 );
			if ( !identity ) return std::nullopt;
			const auto flags = memory::safe_read<std::uint32_t>( identity + SCHEMA( "CEntityIdentity", "m_flags"_hash ) ).value_or( 0xffffffffu );
			if ( flags & ( 0x2u | 0x4u | 0x8u | 0x10u | 0x200u | 0x400u ) ) return std::nullopt;
			const auto raw = memory::safe_read<std::uint32_t>( identity + 0x10 ).value_or( 0xffffffffu );
			if ( raw == 0xffffffffu ) return std::nullopt;
			return ( raw & 0x7fffu ) | ( ( ( raw >> 15 ) - ( flags & 1u ) ) << 15 );
		}
		bool initialized( std::uintptr_t weapon, std::uintptr_t iv ) {
			return weapon && iv && memory::safe_read<bool>( iv + SCHEMA( "C_EconItemView", "m_bInitialized"_hash ) ).value_or( false ) && loaded_model( weapon );
		}
		std::string model_name( std::uintptr_t entity ) {
			const auto node = memory::read<std::uintptr_t>( entity + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
			if ( !node ) return {};
			return memory::read_string( memory::read<std::uintptr_t>( node + SCHEMA( "CSkeletonInstance", "m_modelState"_hash ) + SCHEMA( "CModelState", "m_ModelName"_hash ) ) );
		}
		void set_mesh( std::uintptr_t entity, std::uint64_t mask ) {
			const auto node = memory::read<std::uintptr_t>( entity + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
			if ( !node ) return;
			const auto current = memory::read<std::uint64_t>( node + SCHEMA( "CSkeletonInstance", "m_modelState"_hash ) + SCHEMA( "CModelState", "m_MeshGroupMask"_hash ) );
			if ( current != mask ) memory::call<void>( api( ).mesh, node, mask );
		}
		std::uintptr_t hud_weapon( std::uintptr_t pawn, std::uintptr_t weapon ) {
			const auto weapon_handle = reference_handle( weapon );
			if ( !weapon_handle ) return 0;
			const auto arms = systems::g_entities.lookup( memory::read<std::uint32_t>( pawn + SCHEMA( "C_CSPlayerPawn", "m_hHudModelArms"_hash ) ) );
			if ( !arms ) return 0;
			const auto node = memory::read<std::uintptr_t>( arms + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
			if ( !node ) return 0;
			auto child = memory::read<std::uintptr_t>( node + SCHEMA( "CGameSceneNode", "m_pChild"_hash ) );
			for ( int visited = 0; child && visited < 128; ++visited ) {
				const auto entity = memory::read<std::uintptr_t>( child + SCHEMA( "CGameSceneNode", "m_pOwner"_hash ) );
				if ( entity ) {
					const auto owner = memory::read<std::uint32_t>( entity + SCHEMA( "C_BaseEntity", "m_hOwnerEntity"_hash ) );
					if ( owner == *weapon_handle && systems::g_entities.lookup( owner ) == weapon ) return entity;
				}
				const auto next = memory::read<std::uintptr_t>( child + SCHEMA( "CGameSceneNode", "m_pNextSibling"_hash ) );
				if ( next == child ) break;
				child = next;
			}
			return 0;
		}
	}
	std::uintptr_t owned_weapon( std::uintptr_t pawn, std::uint32_t handle ) {
		if ( !pawn || !handle || handle == 0xffffffffu ) return 0;
		const auto weapon = systems::g_entities.lookup( handle );
		if ( !weapon ) return 0;
		if ( reference_handle( weapon ) != handle ) return 0; // lookup() alone ignores the serial number.
		const auto owner = memory::safe_read<std::uint32_t>( weapon + SCHEMA( "C_BaseEntity", "m_hOwnerEntity"_hash ) ).value_or( 0xffffffffu );
		return systems::g_entities.lookup( owner ) == pawn ? weapon : 0;
	}
	bool prepare( std::uintptr_t weapon, std::uintptr_t iv, tracked& state ) {
		if ( state.weapon != weapon || !initialized( weapon, iv ) ) {
			state.observed_node = state.observed_model = 0;
			return false;
		}
		std::uintptr_t node{};
		const auto model = loaded_model( weapon, &node );
		if ( state.observed_node != node || state.observed_model != model ) {
			state.observed_node = node; state.observed_model = model;
			return false; // Let one full engine frame finish the newly created model.
		}
		if ( !state.captured ) {
			if ( !capture( weapon, iv, state.saved ) ) return false;
			state.captured = true;
		}
		return true;
	}
	bool ready( bool replace_model ) {
		const auto& b = api( );
		return b.composite && b.update && b.owner_offset && b.mesh && b.set_attribute && b.remove_attribute && b.invalidate &&
			( !replace_model || ( b.set_model && b.update_subclass ) );
	}
	std::optional<values> read( std::uintptr_t weapon, std::uintptr_t iv ) {
		if ( !weapon || !iv ) return std::nullopt;
		values v{};
		v.definition = memory::read<std::uint16_t>( iv + SCHEMA( "C_EconItemView", "m_iItemDefinitionIndex"_hash ) );
		v.item_id = memory::read<std::uint64_t>( iv + SCHEMA( "C_EconItemView", "m_iItemID"_hash ) );
		v.id_high = memory::read<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iItemIDHigh"_hash ) );
		v.id_low = memory::read<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iItemIDLow"_hash ) );
		v.account = memory::read<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iAccountID"_hash ) );
		v.initialized = memory::read<bool>( iv + SCHEMA( "C_EconItemView", "m_bInitialized"_hash ) );
		v.restore_material = memory::read<bool>( iv + SCHEMA( "C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"_hash ) );
		v.disallow_soc = memory::read<bool>( iv + SCHEMA( "C_EconItemView", "m_bDisallowSOC"_hash ) );
		v.paint = memory::read<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackPaintKit"_hash ) );
		v.seed = memory::read<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackSeed"_hash ) );
		v.wear = memory::read<float>( weapon + SCHEMA( "C_EconEntity", "m_flFallbackWear"_hash ) );
		v.stattrak = memory::read<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackStatTrak"_hash ) );
		// CAttributeList::m_Attributes: same verified layout used by the glove changer.
		const auto count = memory::read<int>( iv + 0x210 );
		const auto data = memory::read<std::uintptr_t>( iv + 0x218 );
		if ( count < 0 || count > 16384 || ( count && !data ) ) return std::nullopt;
		for ( int i = 0; i < count; ++i ) {
			const auto entry = data + std::uintptr_t( i ) * 0x48;
			const auto index = memory::safe_read<std::uint16_t>( entry + 0x30 );
			const auto value = memory::safe_read<float>( entry + 0x34 );
			if ( !index || !value ) return std::nullopt;
			if ( *index >= 6 && *index <= 8 ) v.attributes[*index - 6] = { *value, true };
		}
		return v;
	}
	bool capture( std::uintptr_t weapon, std::uintptr_t iv, original& out ) {
		if ( !initialized( weapon, iv ) ) return false;
		const auto item = read( weapon, iv );
		if ( !item ) return false;
		out.item = *item;
		out.subclass = memory::read<std::uint32_t>( weapon + SCHEMA( "C_BaseEntity", "m_nSubclassID"_hash ) );
		out.model = model_name( weapon );
		return true;
	}
	bool write( std::uintptr_t weapon, std::uintptr_t iv, const values& v ) {
		if ( !ready( ) || !initialized( weapon, iv ) || !std::isfinite( v.wear ) || v.wear < 0.0f || v.wear > 1.0f || !read( weapon, iv ) ) return false;
		memory::write<std::uint16_t>( iv + SCHEMA( "C_EconItemView", "m_iItemDefinitionIndex"_hash ), v.definition );
		memory::write<std::uint64_t>( iv + SCHEMA( "C_EconItemView", "m_iItemID"_hash ), v.item_id );
		memory::write<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iItemIDHigh"_hash ), v.id_high );
		memory::write<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iItemIDLow"_hash ), v.id_low );
		memory::write<std::uint32_t>( iv + SCHEMA( "C_EconItemView", "m_iAccountID"_hash ), v.account );
		memory::write<bool>( iv + SCHEMA( "C_EconItemView", "m_bInitialized"_hash ), v.initialized );
		memory::write<bool>( iv + SCHEMA( "C_EconItemView", "m_bRestoreCustomMaterialAfterPrecache"_hash ), v.restore_material );
		memory::write<bool>( iv + SCHEMA( "C_EconItemView", "m_bDisallowSOC"_hash ), v.disallow_soc );
		memory::write<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackPaintKit"_hash ), v.paint );
		memory::write<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackSeed"_hash ), v.seed );
		memory::write<float>( weapon + SCHEMA( "C_EconEntity", "m_flFallbackWear"_hash ), v.wear );
		memory::write<int>( weapon + SCHEMA( "C_EconEntity", "m_nFallbackStatTrak"_hash ), v.stattrak );
		for ( std::size_t i = 0; i < v.attributes.size( ); ++i ) {
			if ( v.attributes[i].present ) memory::call<void>( api( ).set_attribute, iv, attribute_names[i], v.attributes[i].value );
			else memory::call<void>( api( ).remove_attribute, iv, int( i + 6 ) );
		}
		return true;
	}
	void sync_view_model( std::uintptr_t pawn, std::uintptr_t weapon, std::uint16_t definition, bool legacy, const std::string& model ) {
		if ( !loaded_model( weapon ) ) return;
		set_mesh( weapon, mesh_mask( definition, legacy ) );
		const auto hud = hud_weapon( pawn, weapon );
		if ( !hud || !loaded_model( hud ) ) return; // Retry until its model is loaded.
		if ( !model.empty( ) && model_name( hud ) != model ) memory::call<void>( api( ).set_model, hud, model.c_str( ) );
		if ( !loaded_model( hud ) ) return;
		set_mesh( hud, mesh_mask( definition, legacy ) );
	}
	bool refresh( std::uintptr_t weapon, std::uintptr_t iv, std::uintptr_t pawn, std::uint16_t definition, bool legacy, const std::string& model, std::optional<std::uint32_t> subclass ) {
		if ( !ready( subclass.has_value( ) || !model.empty( ) ) || !initialized( weapon, iv ) ) return false;
		if ( subclass ) {
			memory::write<std::uint32_t>( weapon + SCHEMA( "C_BaseEntity", "m_nSubclassID"_hash ), *subclass );
			memory::call<void>( api( ).update_subclass, weapon );
		}
		if ( !model.empty( ) && model_name( weapon ) != model ) memory::call<void>( api( ).set_model, weapon, model.c_str( ) );
		// SetModel/UpdateSubclass can start another asynchronous resource load.
		// Keep the selection pending until its replacement model is ready.
		if ( !loaded_model( weapon ) ) return false;
		set_mesh( weapon, mesh_mask( definition, legacy ) );
		sync_view_model( pawn, weapon, definition, legacy, model );
		memory::call<void>( api( ).composite, weapon + api( ).owner_offset, true );
		// PostDataUpdate belongs to the engine's network lifecycle. Re-entering
		// the weapon callback here can invalidate a freshly purchased entity.
		memory::call<void>( api( ).update, weapon, true );
		memory::call<void>( api( ).invalidate, iv );
		return true;
	}
	std::uint32_t subclass_token( std::uint16_t definition ) {
		const auto text = std::to_string( definition );
		const auto* p = reinterpret_cast<const unsigned char*>( text.data( ) );
		auto n = text.size( );
		std::uint32_t h = 0x31415926u ^ static_cast<std::uint32_t>( n );
		while ( n >= 4 ) {
			std::uint32_t k{}; std::memcpy( &k, p, 4 );
			k *= 0x5bd1e995u; k ^= k >> 24; k *= 0x5bd1e995u;
			h = h * 0x5bd1e995u ^ k; p += 4; n -= 4;
		}
		if ( n == 3 ) h ^= std::uint32_t( p[2] ) << 16;
		if ( n >= 2 ) h ^= std::uint32_t( p[1] ) << 8;
		if ( n >= 1 ) { h ^= p[0]; h *= 0x5bd1e995u; }
		h ^= h >> 13; h *= 0x5bd1e995u; h ^= h >> 15;
		return h;
	}
}
