#include <core/settings.hpp>
#include <cstdio>
#include "../../rendering.hpp"
namespace rendering {
	namespace detail {
		constexpr const char* hitbox_names[ ]{ "head", "chest", "stomach", "arms", "legs", "feet" };
		constexpr const char* pitch_items[ ]{ "none", "down", "up", "zero", "custom", "jitter" };
		constexpr const char* yaw_base_items[ ]{ "backward", "forward", "left", "right" };
		constexpr const char* yaw_modifier_items[ ]{ "none", "centered jitter", "offset jitter", "random jitter", "spin" };
	}
	void menu::draw_ragebot( float col_w ) const
	{
		auto& s = settings::g_combat;
		auto& rb = s.m_ragebot;
		auto& wg = rb.groups[this->m_subtab];
		auto& autos = s.m_autos;
		auto& qp = s.m_quickpeek;
		auto& dp = s.m_duckpeek;
		auto& zb = s.m_zeusbot;
		auto& kb = s.m_knifebot;
		this->begin_column( 0 );
		constexpr auto general_h = 180.0f;
		if ( xui::begin_child( "General##ragebot_aimbot", col_w, general_h ) )
		{
			xui::checkbox( "enabled", rb.enabled );
			xui::checkbox( "silent", rb.silent );
			xui::checkbox( "double tap", rb.double_tap );
			xui::checkbox( "nospread", rb.no_spread );
			xui::checkbox( "resolver", rb.resolver );
			if ( xui::begin_popup( "##resolver_settings", 220.0f ) ) {
				constexpr const char* orders[]{ "center first", "yaw delta" };
				xui::combo( "order##resolver", rb.resolver_order.value, orders, 2 );
				xui::end_popup( );
			}
			xui::checkbox( "autostop", wg.autostop );
			if ( this->m_subtab == 4 )
			{
				xui::checkbox( "autoscope", autos.scope );
			}
			xui::end_child( );
		}
		if ( xui::begin_child( "Other##ragebot_otherbots", col_w, this->m_body_h - general_h - xui::ctx( ).style.item_spacing_y ) ) {
			xui::checkbox( "auto revolver", autos.revolver );
			xui::checkbox( "zeusbot", zb.enabled );
			if ( xui::begin_popup( "##zb_settings", 220.0f ) )
			{
				xui::slider_float( "max fov##zb", zb.max_fov, 1, 180, "%.0f°" );
				xui::checkbox( "drop after##zb", zb.drop_after );
				xui::end_popup( );
			}
			xui::checkbox( "knifebot", kb.enabled );
			if ( xui::begin_popup( "##kb_settings", 220.0f ) )
			{
				xui::slider_float( "max fov##kb", kb.max_fov, 1, 180, "%.0f°" );
				xui::end_popup( );
			}
			
			xui::checkbox( "quick peek assist", qp.enabled );
			if ( xui::begin_popup( "##qp_colors", 220.0f ) )
			{
				xui::color_picker( "base color##qp", qp.color );
				xui::color_picker( "retracting color##qp", qp.retrack_color );
				xui::end_popup( );
			}
			xui::checkbox( "duck peek assist", dp.enabled );
			xui::end_child( );
		}
		this->next_column( );
		if ( xui::begin_child( "Settings##ragebot_settings", col_w, this->m_body_h ) ) {
			xui::slider_float( "fov", wg.max_fov, 1.0f, 180.0f, "%.0f°" );
			xui::slider_int( "hitchance", wg.hitchance, 0, 100, "%d%%" );
			char damage_format[32]{"%d"};
			if (wg.min_damage > 100) std::snprintf(damage_format, sizeof(damage_format), "HP + %d", wg.min_damage.value - 100);
			xui::slider_int( "mindamage", wg.min_damage, 1, 125, damage_format );
			xui::checkbox( "hitchance override", wg.hitchance_override );
			if ( xui::begin_popup( "##hitchance_popup", 220.0f ) )
			{
				xui::slider_int( "value##hc", wg.hitchance_override_value, 1, 100, "%d%%" );
				xui::end_popup( );
			}
			xui::checkbox( "mindamage override", wg.min_damage_override );
			if ( xui::begin_popup( "##mindamage_popup", 220.0f ) )
			{
				char override_format[32]{"%d"};
				if (wg.min_damage_override_value > 100) std::snprintf(override_format, sizeof(override_format), "HP + %d", wg.min_damage_override_value.value - 100);
				xui::slider_int( "value##md", wg.min_damage_override_value, 0, 130, override_format );
				xui::end_popup( );
			}
			
			xui::checkbox( "dynamic point scale", wg.dynamic_pointscale );
			xui::slider_float( "pointscale", wg.pointscale, 0.0f, 100.0f, "%.0f%%" );
			xui::multicombo( "hitboxes", wg.hitboxes, detail::hitbox_names, 6 );
			xui::end_child( );
		}
		this->end_column( );
	}
	void menu::draw_antiaim( float col_w ) const
	{
		auto& aa = settings::g_combat.m_antiaim;
		this->begin_column( 0 );
		if ( xui::begin_child( "Angles##ragebot_antiaim", col_w, this->m_body_h, true ) )
		{
			xui::checkbox( "anti aim", aa.enabled );
			xui::combo( "pitch", aa.pitch.value, detail::pitch_items, 6 );
			if ( aa.pitch == settings::combat::antiaim::pitch_mode::custom )
				xui::slider_float( "custom pitch", aa.custom_pitch, -89.0f, 89.0f, "%.1f°" );
			else if ( aa.pitch == settings::combat::antiaim::pitch_mode::jitter ) {
				xui::slider_float( "pitch minimum", aa.pitch_jitter_min, -89.0f, 89.0f, "%.1f°" );
				xui::slider_float( "pitch maximum", aa.pitch_jitter_max, -89.0f, 89.0f, "%.1f°" );
				xui::slider_int( "pitch switch interval", aa.pitch_jitter_interval, 1, 64, "%d ticks" );
			}
			xui::combo( "yaw base", aa.yaw_base.value, detail::yaw_base_items, 4 );
			xui::slider_float( "yaw offset", aa.yaw_offset, -180.0f, 180.0f, "%.1f°" );
			xui::checkbox( "compensate roll", aa.auto_yaw_adjust );
			if ( xui::begin_popup( "##aa_roll_compensation", 220.0f ) ) {
				xui::slider_float( "compensation angle", aa.roll_compensation, -90.0f, 90.0f, "%.1f°" );
				xui::end_popup( );
			}
			xui::checkbox( "hide onshot", aa.hide_shots );
			xui::checkbox( "avoid backstab", aa.avoid_backstab );
			xui::end_child( );
		}
		this->next_column( );
		if ( xui::begin_child( "Direction##antiaim_direction", col_w, this->m_body_h, true ) ) {
			xui::combo( "yaw modifier", aa.yaw_modifier.value, detail::yaw_modifier_items, 5 );
			if ( aa.yaw_modifier == settings::combat::antiaim::yaw_modifier_mode::spin )
				xui::slider_float( "spin speed", aa.spin_speed, -720.0f, 720.0f, "%.0f°/s" );
			else if ( aa.yaw_modifier != settings::combat::antiaim::yaw_modifier_mode::none ) {
				xui::slider_float( "jitter range", aa.yaw_jitter_range, 0.0f, 180.0f, "%.1f°" );
				xui::slider_int( "yaw switch interval", aa.yaw_jitter_interval, 1, 64, "%d ticks" );
			}
			xui::checkbox( "force left", aa.manual_left );
			xui::checkbox( "force right", aa.manual_right );
			xui::checkbox( "static manual directions", aa.static_manual );
			xui::checkbox( "direction indicator", aa.direction_indicator );
			if ( xui::begin_popup( "##aa_indicator", 220.0f ) )
			{
				xui::color_picker( "color##aa_ind", aa.direction_indicator_color );
				xui::checkbox( "glow##aa_ind", aa.direction_indicator_glow );
				xui::slider_float( "glow strength##aa_ind", aa.direction_indicator_glow_strength, 0.1f, 1.0f, "%.2f" );
				xui::end_popup( );
			}
			xui::end_child( );
		}
		this->end_column( );
	}

}
