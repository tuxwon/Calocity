#include <core/settings.hpp>
#include "../../rendering.hpp"
namespace rendering {
	namespace detail {
		constexpr const char* hitbox_names_legit[ ]{ "head", "chest", "stomach", "arms", "legs" };
	}
	void menu::draw_legitbot( float group_w ) const
	{
		auto& s = settings::g_combat;
		auto& lb = s.m_legitbot;
		auto& wg = lb.groups[ this->m_subtab ];
		const auto col_w = group_w;
		this->begin_column( 0 );
		if ( xui::begin_child( "General##legitbot_master", col_w ) )
		{
			xui::checkbox( "enabled", lb.enabled );
			xui::end_child( );
		}
		if ( !lb.enabled.value )
		{
			this->end_column( );
			return;
		}
		if ( xui::begin_child( "Aimbot##legitbot_aimbot", col_w ) )
		{
			xui::checkbox( "aimbot", wg.aimbot );
			xui::checkbox( "autostop", wg.autostop );
			if ( this->m_subtab == 4 )
			{
				xui::checkbox( "autoscope", wg.autoscope );
			}
			xui::slider_float( "fov", wg.fov, 0.5f, 30.0f, "%.1f°" );
			xui::slider_int( "smooth", wg.smooth, 0, 100, "%d" );
			xui::multicombo( "hitboxes", wg.hitboxes, detail::hitbox_names_legit, 5 );
			xui::checkbox( "draw fov", wg.visualize_fov );
			if ( xui::begin_popup( "##fov_color_popup", 220.0f ) )
			{
				xui::color_picker( "color##fov", wg.fov_color );
				xui::end_popup( );
			}
			xui::end_child( );
		}
		if ( xui::begin_child( "Recoil control##legitbot_rcs", col_w ) )
		{
			xui::checkbox( "rcs", wg.rcs );
			if ( xui::begin_popup( "##rcs_popup", 220.0f ) )
			{
				xui::slider_int( "min##rcs", wg.rcs_min, 50, 150, "%d%%" );
				xui::slider_int( "max##rcs", wg.rcs_max, 50, 150, "%d%%" );
				xui::end_popup( );
			}
			xui::checkbox( "standalone rcs", wg.standalone_rcs );
			if ( xui::begin_popup( "##srcs_popup", 220.0f ) )
			{
				xui::slider_int( "strength##srcs", wg.standalone_rcs_strength, 0, 100, "%d%%" );
				xui::slider_int( "min##srcs", wg.standalone_rcs_min, 50, 150, "%d%%" );
				xui::slider_int( "max##srcs", wg.standalone_rcs_max, 50, 150, "%d%%" );
				xui::end_popup( );
			}
			xui::end_child( );
		}
		this->next_column( );
		if ( xui::begin_child( "Triggerbot##legitbot_triggerbot", col_w ) )
		{
			xui::checkbox( "triggerbot", wg.triggerbot );
			xui::slider_int( "delay", wg.trigger_delay, 0, 250, "%d ms" );
			xui::slider_int( "hitchance", wg.trigger_hitchance, 0, 100, "%d%%" );
			xui::checkbox( "seed prediction", wg.give_me_your_seed );
			xui::end_child( );
		}
		if ( xui::begin_child( "Other##legitbot_other", col_w ) )
		{
			xui::checkbox( "autowall", wg.autowall );
			if ( xui::begin_popup( "##aw_popup", 220.0f ) )
			{
				xui::slider_int( "min damage##aw", wg.min_damage, 1, 125, "%d" );
				xui::end_popup( );
			}
			xui::end_child( );
		}
		this->end_column( );
	}
}
