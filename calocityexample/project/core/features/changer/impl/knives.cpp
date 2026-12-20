#include <utilities/memory/memory.hpp>
#include <core/features/features.hpp>
#include <core/features/changer/weapon_cosmetics.hpp>
#include <utilities/logging/logging.hpp>
#include <signatures/game_addresses.hpp>
namespace features::changer {
	void knives::on_frame_stage_notify( )
	{
		const auto local = systems::g_local.get( );
		if ( !local.is_alive || !local.pawn || !local.controller ) { m_state.reset( ); m_tracked_pawn = 0; return; }
		if ( systems::g_local.is_in_cinematic( ) ) return;
		if ( m_tracked_pawn != local.pawn ) { m_state.reset( ); m_tracked_pawn = local.pawn; }
		const auto services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pWeaponServices"_hash ) );
		if ( !services ) return;
		const auto list = services + SCHEMA( "CPlayer_WeaponServices", "m_hMyWeapons"_hash );
		const auto count = memory::read<int>( list );
		const auto data = memory::read<std::uintptr_t>( list + 8 );
		if ( !data || count <= 0 || count > 64 ) return;
		const econ_item_system::item_def* selected{};
		const settings::changer::applied_skin* skin{};
		for ( const auto& [index, value] : settings::g_changer.skins.data ) {
			const auto def = g_econ_item_system.find_def( index );
			if ( def && def->category == econ_item_system::item_category::knife ) { selected = def; skin = &value; break; }
		}
		const auto account = static_cast<std::uint32_t>( memory::read<std::uint64_t>( local.controller + SCHEMA( "CBasePlayerController", "m_steamID"_hash ) ) );
		for ( int i = 0; i < count; ++i ) {
			const auto handle = memory::read<std::uint32_t>( data + i * 4 );
			const auto weapon = cosmetics::owned_weapon( local.pawn, handle );
			if ( !weapon ) continue;
			const auto iv = weapon + SCHEMA( "C_EconEntity", "m_AttributeManager"_hash ) + SCHEMA( "C_AttributeContainer", "m_Item"_hash );
			const auto index = memory::read<std::uint16_t>( iv + SCHEMA( "C_EconItemView", "m_iItemDefinitionIndex"_hash ) );
			const auto def = g_econ_item_system.find_def( index );
			if ( !def || def->category != econ_item_system::item_category::knife ) continue;
			if ( m_handle != handle || ( m_state && m_state->weapon != weapon ) ) { m_state.reset( ); m_handle = handle; }
			if ( !cosmetics::ready( true ) || !memory::read<std::uintptr_t>( weapon + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) ) ) return;
			if ( !selected ) {
				if ( m_state && m_state->applied ) {
					const auto& original = m_state->saved;
					const auto kit = g_econ_item_system.find_paint_kit( original.item.paint );
					if ( cosmetics::write( weapon, iv, original.item ) && cosmetics::refresh( weapon, iv, local.pawn, original.item.definition, kit && kit->legacy_model, original.model, original.subclass ) ) {
						logging::console::print( "[skins] original knife {} restored", original.item.definition ); m_state.reset( );
					}
				}
				return;
			}
			if ( selected->model_player.empty( ) ) return;
			if ( !m_state ) {
				cosmetics::tracked fresh{}; fresh.weapon = weapon;
				m_state = std::move( fresh );
			}
			if ( !cosmetics::prepare( weapon, iv, *m_state ) ) return;
			if ( m_state->saved.model.empty( ) ) m_state->saved.model = def->model_player;
			if ( m_state->saved.model.empty( ) ) return;
			const auto expected = cosmetics::desired( selected->def_index, handle, account, *skin );
			const auto current = cosmetics::read( weapon, iv );
			const auto token = cosmetics::subclass_token( selected->def_index );
			const auto current_token = memory::read<std::uint32_t>( weapon + SCHEMA( "C_BaseEntity", "m_nSubclassID"_hash ) );
			const auto kit = g_econ_item_system.find_paint_kit( skin->paint_kit_id );
			const auto legacy = kit && kit->legacy_model;
			if ( !m_state->applied || *m_state->applied != *skin || !current || *current != expected || token != current_token ) {
				if ( !cosmetics::write( weapon, iv, expected ) || !cosmetics::refresh( weapon, iv, local.pawn, selected->def_index, legacy, selected->model_player, token ) ) return;
				m_state->applied = *skin;
				logging::console::print( "[skins] knife {} refresh submitted: paint {}, seed {}, wear {}, model {}", selected->def_index, skin->paint_kit_id, skin->seed, skin->wear, selected->model_player );
			}
			cosmetics::sync_view_model( local.pawn, weapon, selected->def_index, legacy, selected->model_player );
			return;
		}
		m_state.reset( );
	}
}
