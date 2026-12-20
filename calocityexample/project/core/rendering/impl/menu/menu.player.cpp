#include <core/settings.hpp>
#include "../../rendering.hpp"
namespace rendering {
	namespace detail {
		constexpr const char* k_cham_material_names[ ]{
			"liquid", "metallic", "matte", "flat", "bloom", "outlines", "glow", "electric", "distortion", "hologram", "pearl",
			"liquid (iz)", "matte (iz)", "flat (iz)", "bloom (iz)", "outlines (iz)", "glow (iz)", "distortion (iz)", "hologram (iz)"
		};
		constexpr auto k_cham_material_count = static_cast< int >( settings::esp::cham_ids::count );
		inline static void draw_chams_layer( const char* label, const char* popup_id, settings::esp::chams_layer& layer )
		{
			xui::checkbox( label, layer.enabled );
			if ( xui::begin_popup( popup_id, 220.0f ) )
			{
				xui::combo( "material", layer.material.value, k_cham_material_names, k_cham_material_count );
				xui::color_picker( "color", layer.color );
				xui::end_popup( );
			}
		}
		inline static void draw_chams_config( const char* label, const char* id_suffix, settings::esp::chams_config& cfg, bool show_overlay = true )
		{
			xui::checkbox( label, cfg.enabled );
			char label_buf[ 64 ]{};
			char popup_id[ 64 ]{};
			std::snprintf( label_buf, sizeof( label_buf ), "primary layer##%s", id_suffix );
			std::snprintf( popup_id, sizeof( popup_id ), "##primary_%s", id_suffix );
			draw_chams_layer( label_buf, popup_id, cfg.primary );
			std::snprintf( label_buf, sizeof( label_buf ), "secondary layer##%s", id_suffix );
			std::snprintf( popup_id, sizeof( popup_id ), "##secondary_%s", id_suffix );
			draw_chams_layer( label_buf, popup_id, cfg.secondary );
			if ( show_overlay )
			{
				std::snprintf( label_buf, sizeof( label_buf ), "overlay layer##%s", id_suffix );
				std::snprintf( popup_id, sizeof( popup_id ), "##overlay_%s", id_suffix );
				draw_chams_layer( label_buf, popup_id, cfg.overlay );
			}
		}
	}
	void menu::draw_player( float group_w ) const
	{
		auto& esp = settings::g_esp;
		auto& p = esp.m_player;
		const auto col_w = ( this->m_body_w - tokens::gap ) * 0.5f;
		const auto subtab = this->m_subtab;
		const auto has_overlay = ( subtab <= 1 );
		auto& glow = (subtab == 0) ? p.m_glow.enemy : p.m_glow.team;
		auto& glow_ragdoll = (subtab == 0) ? p.m_glow.enemy_ragdoll : p.m_glow.team_ragdoll;
		this->begin_column( 0 );
		if ( has_overlay )
		{
			auto& ov = p.m_overlay[ subtab ];
			if ( xui::begin_child( "Player ESP##player_esp", col_w ) )
			{
				xui::checkbox( "enable", ov.enabled );
				xui::checkbox( "box", ov.m_box.enabled );
				if ( xui::begin_popup( "##box_popup", 220.0f ) )
				{
					constexpr const char* box_styles[ ]{ "full", "cornered" };
					xui::combo( "style##box", ov.m_box.style.value, box_styles, 2 );
					xui::slider_float( "corner length", ov.m_box.corner_length, 2.0f, 20.0f, "%.0f" );
					xui::color_picker( "color##box", ov.m_box.color );
					xui::end_popup( );
				}
				xui::checkbox( "skeleton", ov.m_skeleton.enabled );
				if ( xui::begin_popup( "##skeleton_popup", 220.0f ) )
				{
					constexpr const char* skel_modes[ ]{ "normal" };
					xui::combo( "mode##skel", ov.m_skeleton.type.value, skel_modes, 1 );
					xui::slider_float( "thickness##skel", ov.m_skeleton.thickness, 0.5f, 4.0f, "%.1f" );
					xui::color_picker( "visible color##skel", ov.m_skeleton.visible_color );
					xui::color_picker( "occluded color##skel", ov.m_skeleton.occluded_color );
					xui::end_popup( );
				}
				xui::checkbox( "health bar", ov.m_health_bar.enabled );
				if ( xui::begin_popup( "##health_popup", 220.0f ) )
				{
					constexpr const char* bar_positions[ ]{ "left", "top", "bottom" };
					xui::combo( "position##hp", ov.m_health_bar.position.value, bar_positions, 3 );
					xui::checkbox( "gradient##hp", ov.m_health_bar.gradient );
					xui::checkbox( "show value##hp", ov.m_health_bar.show_value );
					xui::checkbox( "glow##hp", ov.m_health_bar.glow );
					xui::color_picker( "full color##hp", ov.m_health_bar.full_color );
					xui::color_picker( "low color##hp", ov.m_health_bar.low_color );
					xui::color_picker( "text color##hp", ov.m_health_bar.text_color );
					xui::color_picker( "glow color##hp", ov.m_health_bar.glow_color );
					xui::slider_float( "glow strength##hp", ov.m_health_bar.glow_strength, 0.1f, 1.0f, "%.2f" );
					xui::end_popup( );
				}
				xui::checkbox( "ammo bar", ov.m_ammo_bar.enabled );
				if ( xui::begin_popup( "##ammo_popup", 220.0f ) )
				{
					constexpr const char* bar_positions[ ]{ "left", "top", "bottom" };
					xui::combo( "position##ammo", ov.m_ammo_bar.position.value, bar_positions, 3 );
					xui::checkbox( "gradient##ammo", ov.m_ammo_bar.gradient );
					xui::checkbox( "show value##ammo", ov.m_ammo_bar.show_value );
					xui::checkbox( "glow##ammo", ov.m_ammo_bar.glow );
					xui::color_picker( "full color##ammo", ov.m_ammo_bar.full_color );
					xui::color_picker( "low color##ammo", ov.m_ammo_bar.low_color );
					xui::color_picker( "text color##ammo", ov.m_ammo_bar.text_color );
					xui::color_picker( "glow color##ammo", ov.m_ammo_bar.glow_color );
					xui::slider_float( "glow strength##ammo", ov.m_ammo_bar.glow_strength, 0.1f, 1.0f, "%.2f" );
					xui::end_popup( );
				}
				xui::checkbox( "name", ov.m_name.enabled );
				if ( xui::begin_popup( "##name_popup", 220.0f ) )
				{
					xui::color_picker( "color##name", ov.m_name.color );
					xui::end_popup( );
				}
				xui::checkbox( "weapon", ov.m_weapon.enabled );
				if ( xui::begin_popup( "##weapon_popup", 220.0f ) )
				{
					constexpr const char* display_types[ ]{ "text", "icon", "text + icon" };
					xui::combo( "display##wep", ov.m_weapon.display.value, display_types, 3 );
					xui::color_picker( "text color##wep", ov.m_weapon.text_color );
					xui::color_picker( "icon color##wep", ov.m_weapon.icon_color );
					xui::end_popup( );
				}
				xui::checkbox( "flags", ov.m_info_flags.enabled );
				if ( xui::begin_popup( "##flags_popup", 220.0f ) )
				{
					constexpr const char* flag_names[ ]{ "money", "armor", "kit", "scoped", "defusing", "flashed", "ping", "distance" };
					xui::multicombo( "flags##mc", ov.m_info_flags.flags, flag_names, settings::esp::player::overlay::info_flags::count );
					xui::color_picker( "money##flags", ov.m_info_flags.money_color );
					xui::color_picker( "armor##flags", ov.m_info_flags.armor_color );
					xui::color_picker( "kit##flags", ov.m_info_flags.kit_color );
					xui::color_picker( "scoped##flags", ov.m_info_flags.scoped_color );
					xui::color_picker( "defusing##flags", ov.m_info_flags.defusing_color );
					xui::color_picker( "flashed##flags", ov.m_info_flags.flashed_color );
					xui::color_picker( "distance##flags", ov.m_info_flags.distance_color );
					xui::end_popup( );
				}
				xui::checkbox( "oof arrows", ov.m_oof_arrow.enabled );
				if ( xui::begin_popup( "##oof_popup", 220.0f ) )
				{
					xui::checkbox( "glow##oof", ov.m_oof_arrow.glow );
					xui::slider_float( "width##oof", ov.m_oof_arrow.width, 4.0f, 40.0f, "%.0f" );
					xui::slider_float( "height##oof", ov.m_oof_arrow.height, 4.0f, 40.0f, "%.0f" );
					xui::slider_float( "radius x##oof", ov.m_oof_arrow.radius_x, 50.0f, 600.0f, "%.0f" );
					xui::slider_float( "radius y##oof", ov.m_oof_arrow.radius_y, 50.0f, 600.0f, "%.0f" );
					xui::slider_float( "glow strength##oof", ov.m_oof_arrow.glow_strength, 0.1f, 1.0f, "%.2f" );
					xui::color_picker( "visible color##oof", ov.m_oof_arrow.visible_color );
					xui::color_picker( "occluded color##oof", ov.m_oof_arrow.occluded_color );
					xui::end_popup( );
				}
				xui::end_child ();
				if (xui::begin_child ("Glow##player_glow", col_w)) {
					xui::checkbox ("glow", glow.enabled);
					if (xui::begin_popup ("##glow_popup", 220.0f)) {
						xui::color_picker ("color##glow", glow.color);
						xui::end_popup ();
					}
					xui::checkbox ("ragdoll glow", glow_ragdoll.enabled);
					if (xui::begin_popup ("##glow_rag_popup", 220.0f)) {
						xui::color_picker ("color##glow_rag", glow_ragdoll.color);
						xui::end_popup ();
					}
					xui::end_child ();
				}
			}
		}
		else
		{
			if ( xui::begin_child( "Local player##local_chams_glow", col_w ) )
			{
				detail::draw_chams_config( "chams", "local_main", p.m_chams.local );
				xui::layout::separator( );
				xui::checkbox( "lower opacity", esp.m_local_alpha.enabled );
				if ( xui::begin_popup( "##local_alpha_popup", 220.0f ) )
				{
					xui::slider_float( "opacity", esp.m_local_alpha.opacity, 0.0f, 1.0f, "%.2f" );
					xui::checkbox( "only when scoped", esp.m_local_alpha.only_scoped );
					xui::end_popup( );
				}
				xui::layout::separator( );
				detail::draw_chams_config( "ragdoll chams", "local_ragdoll", p.m_chams.local_ragdoll, false );
				xui::layout::separator( );
				xui::checkbox( "glow", p.m_glow.local.enabled );
				if ( xui::begin_popup( "##local_glow_popup", 220.0f ) )
				{
					xui::color_picker( "color##local_glow", p.m_glow.local.color );
					xui::end_popup( );
				}
				xui::checkbox( "ragdoll glow", p.m_glow.local_ragdoll.enabled );
				if ( xui::begin_popup( "##local_glow_rag_popup", 220.0f ) )
				{
					xui::color_picker( "color##local_glow_rag", p.m_glow.local_ragdoll.color );
					xui::end_popup( );
				}
				xui::end_child( );
			}
		}
		this->next_column( );
		if ( has_overlay )
		{
			auto& chams = ( subtab == 0 ) ? p.m_chams.enemy : p.m_chams.team;
			auto& chams_ragdoll = ( subtab == 0 ) ? p.m_chams.enemy_ragdoll : p.m_chams.team_ragdoll;
			auto& glow = ( subtab == 0 ) ? p.m_glow.enemy : p.m_glow.team;
			auto& glow_ragdoll = ( subtab == 0 ) ? p.m_glow.enemy_ragdoll : p.m_glow.team_ragdoll;
			if ( xui::begin_child( "Chams##player_chams", col_w ) )
			{
				detail::draw_chams_config( "chams", "main", chams );
				xui::layout::separator( );
				detail::draw_chams_config( "ragdoll chams", "ragdoll", chams_ragdoll, false );
				if ( subtab == 0 )
				{
				}
				xui::end_child( );
			}
	}
	else
		{
			if ( xui::begin_child( "Viewmodel##viewmodel", col_w ) )
			{
				detail::draw_chams_config( "weapon chams", "vm_weapon", esp.m_viewmodel.weapon );
				xui::layout::separator( );
				detail::draw_chams_config( "arms chams", "vm_arms", esp.m_viewmodel.arms );
				xui::end_child( );
			}
		}
		this->end_column( );
	}
}
