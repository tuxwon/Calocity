#include <utilities/memory/memory.hpp>
#include <core/features/features.hpp>
#include <unordered_set>
#include <core/features/changer/weapon_cosmetics.hpp>
#include <utilities/logging/logging.hpp>
#include <signatures/game_addresses.hpp>
namespace features::changer {
	void guns::on_frame_stage_notify( )
	{
		const auto local = systems::g_local.get( );
		if ( !local.is_alive || !local.pawn || !local.controller ) { m_applied_weapons.clear( ); m_tracked_pawn = 0; return; }
		if ( systems::g_local.is_in_cinematic( ) ) return;
		if ( m_tracked_pawn != local.pawn ) { m_applied_weapons.clear( ); m_tracked_pawn = local.pawn; }
		const auto services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pWeaponServices"_hash ) );
		if ( !services ) return;
		const auto list = services + SCHEMA( "CPlayer_WeaponServices", "m_hMyWeapons"_hash );
		const auto count = memory::read<int>( list );
		const auto data = memory::read<std::uintptr_t>( list + 8 );
		if ( !data || count <= 0 || count > 64 ) return;
		const auto account = static_cast<std::uint32_t>( memory::read<std::uint64_t>( local.controller + SCHEMA( "CBasePlayerController", "m_steamID"_hash ) ) );
		std::unordered_set<std::uint32_t> owned;
		for ( int i = 0; i < count; ++i ) {
			const auto handle = memory::read<std::uint32_t>( data + i * 4 );
			const auto weapon = cosmetics::owned_weapon( local.pawn, handle );
			if ( !weapon ) continue;
			owned.insert( handle );
			const auto iv = weapon + SCHEMA( "C_EconEntity", "m_AttributeManager"_hash ) + SCHEMA( "C_AttributeContainer", "m_Item"_hash );
			const auto index = memory::read<std::uint16_t>( iv + SCHEMA( "C_EconItemView", "m_iItemDefinitionIndex"_hash ) );
			const auto def = g_econ_item_system.find_def( index );
			if ( !def || def->category != econ_item_system::item_category::gun ) continue;
			auto cached = m_applied_weapons.find( handle );
			if ( cached != m_applied_weapons.end( ) && ( cached->second.weapon != weapon || ( cached->second.captured && cached->second.saved.item.definition != index ) ) ) {
				m_applied_weapons.erase( cached ); cached = m_applied_weapons.end( );
			}
			const auto selection = settings::g_changer.skins.data.find( index );
			if ( selection == settings::g_changer.skins.data.end( ) ) {
				if ( cached != m_applied_weapons.end( ) && cached->second.applied && cosmetics::ready( ) ) {
					const auto& original = cached->second.saved;
					const auto kit = g_econ_item_system.find_paint_kit( original.item.paint );
					if ( cosmetics::write( weapon, iv, original.item ) && cosmetics::refresh( weapon, iv, local.pawn, index, kit && kit->legacy_model ) ) {
						logging::console::print( "[skins] gun {} original finish restored", index );
						m_applied_weapons.erase( cached );
					}
				}
				continue;
			}
			if ( !cosmetics::ready( ) || !memory::read<std::uintptr_t>( weapon + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) ) ) continue;
			if ( cached == m_applied_weapons.end( ) ) {
				cosmetics::tracked fresh{}; fresh.weapon = weapon;
				cached = m_applied_weapons.emplace( handle, std::move( fresh ) ).first;
			}
			if ( !cosmetics::prepare( weapon, iv, cached->second ) ) continue;
			const auto& skin = selection->second;
			const auto expected = cosmetics::desired( index, handle, account, skin );
			const auto current = cosmetics::read( weapon, iv );
			const auto kit = g_econ_item_system.find_paint_kit( skin.paint_kit_id );
			const auto legacy = kit && kit->legacy_model;
			if ( !cached->second.applied || *cached->second.applied != skin || !current || *current != expected ) {
				if ( !cosmetics::write( weapon, iv, expected ) || !cosmetics::refresh( weapon, iv, local.pawn, index, legacy ) ) continue;
				cached->second.applied = skin;
				logging::console::print( "[skins] gun {} refresh submitted: paint {}, seed {}, wear {}, StatTrak {}", index, skin.paint_kit_id, skin.seed, skin.wear, skin.stattrak );
			}
			cosmetics::sync_view_model( local.pawn, weapon, index, legacy );
		}
		std::erase_if( m_applied_weapons, [&]( const auto& entry ) { return !owned.contains( entry.first ); } );
	}
}
