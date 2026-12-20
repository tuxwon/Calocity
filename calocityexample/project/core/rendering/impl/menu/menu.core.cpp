#include <utilities/memory/memory.hpp>
#include <utilities/addresses/addresses.hpp>
#include <core/settings.hpp>
#include <cmath>
#include "../../rendering.hpp"
#include <core/rendering/theme.hpp>
namespace rendering {
	void menu::draw( )
	{
		{
			// Framerate-independent fade. raw speed*dt converges at a different rate
			// per framerate, which makes the transition visibly stutter on high fps.
			const auto dt = xdraw::delta_time( );
			const auto target = this->m_open ? 1.0f : 0.0f;
			const auto speed = this->m_open ? 20.0f : 26.0f;
			const auto blend = 1.0f - std::exp( -speed * dt );
			this->m_open_anim += ( target - this->m_open_anim ) * (std::min)( blend, 1.0f );
			if ( std::fabs( target - this->m_open_anim ) < 0.004f )
			{
				this->m_open_anim = target;
			}
		}
		if ( this->m_last_open != this->m_open )
		{
			if ( this->m_open )
			{
				this->m_saved_relative_mouse = memory::read<std::uint8_t>( addresses::globals::input_system + 84 );
				memory::call_vfunc<void>( addresses::globals::input_system, 76, false );
				this->apply_saved_cursor( );
			}
			else
			{
				POINT pt{};
				if ( GetCursorPos( &pt ) )
				{
					this->m_saved_cursor_x = pt.x;
					this->m_saved_cursor_y = pt.y;
					this->m_has_saved_cursor = true;
				}
				memory::call_vfunc<void>( addresses::globals::input_system, 76, this->m_saved_relative_mouse != 0 );
			}
			this->m_last_open = this->m_open;
		}
		if ( !g_context.ui_assets_ready( ) )
		{
			return;
		}
		// xui::begin() also drives binds::process(), which is what advances bind
		// state for the whole cheat. It must run every frame, including while the
		// menu is closed, or keybinds stop working.
		xui::begin( );
		const auto fade = xui::ease::out_cubic( (std::clamp)( this->m_open_anim, 0.0f, 1.0f ) );
		// Keep drawing while the fade-out plays out, then stop entirely.
		if ( !this->m_open && fade <= 0.0f )
		{
			xui::end( );
			return;
		}
		this->draw_interface( fade );
		xdraw::push_font( g_fonts.menu ? g_fonts.menu : g_fonts.inter_bold );
		xui::end( );
		xdraw::pop_font( );
	}
	void menu::shutdown( ) const
	{
		if ( this->m_open )
		{
			memory::call_vfunc<void>( addresses::globals::input_system, 76, this->m_saved_relative_mouse != 0 );
		}
	}
	void menu::apply_saved_cursor( )
	{
		if ( !this->m_has_saved_cursor )
		{
			return;
		}
		const auto vx = GetSystemMetrics( SM_XVIRTUALSCREEN );
		const auto vy = GetSystemMetrics( SM_YVIRTUALSCREEN );
		const auto vw = GetSystemMetrics( SM_CXVIRTUALSCREEN );
		const auto vh = GetSystemMetrics( SM_CYVIRTUALSCREEN );
		const auto x = std::clamp( this->m_saved_cursor_x, vx, vx + std::max( 1, vw ) - 1 );
		const auto y = std::clamp( this->m_saved_cursor_y, vy, vy + std::max( 1, vh ) - 1 );
		SetCursorPos( x, y );
		SetCursor( LoadCursor( nullptr, IDC_ARROW ) );
	}

	void menu::draw_interface( float fade )
	{
		this->sync_theme_style( );
		auto& dl = xui::draw::current( );
		dl.push_alpha( fade );
		xdraw::push_font( g_fonts.menu ? g_fonts.menu : g_fonts.inter_bold );
		if ( xui::begin_window( "##menu", this->m_x, this->m_y, this->m_w, this->m_h, false, 620.0f, 460.0f ) ) {
			const auto wx = this->m_x, wy = this->m_y;
			dl.rect_filled( wx, wy, this->m_w, tokens::navigation_h, tokens::col_elevated );
			dl.line( wx, wy + tokens::navigation_h, wx + this->m_w, wy + tokens::navigation_h, tokens::col_accent.alpha( 160 ) );
			this->draw_navigation( );
			this->m_body_x = wx + 12.0f;
			this->m_body_w = this->m_w - 24.0f;
			const auto has_subtabs = k_subtab_defs[ this->m_tab ].count > 1;
			if ( has_subtabs ) this->draw_top_bar( this->m_body_w );
			this->m_body_y = wy + tokens::navigation_h + tokens::gap + ( has_subtabs ? tokens::subtab_bar_h + tokens::gap : 0.0f );
			const auto footer_y = wy + this->m_h - tokens::footer_h;
			this->m_body_h = footer_y - tokens::gap - this->m_body_y;
			const auto col_w = ( this->m_body_w - tokens::gap ) * 0.5f;
			xui::push_id( static_cast<std::uintptr_t>( this->m_tab ) );
			xui::push_id( static_cast<std::uintptr_t>( this->m_subtab ) );
			switch ( this->m_tab ) {
			case 0: this->draw_ragebot( col_w ); break;
			case 1: this->draw_legitbot( col_w ); break;
			case 2: this->draw_player( col_w ); break;
			case 3: this->draw_world( col_w ); break;
			case 4: this->draw_skins( col_w ); break;
			case 5: this->draw_misc( col_w ); break;
			case 6: this->draw_config( col_w ); break;
			case 7: this->draw_antiaim( col_w ); break;
			}
			xui::pop_id( );
			xui::pop_id( );
			dl.rect_filled( wx, footer_y, this->m_w, tokens::footer_h, tokens::col_elevated );
			dl.line( wx, footer_y, wx + this->m_w, footer_y, tokens::col_accent.alpha( 160 ) );
			const auto th = xdraw::measure_text( theme::brand ).second;
			dl.text( wx + 10.0f, footer_y + ( tokens::footer_h - th ) * .5f, theme::brand, tokens::col_accent );
			constexpr auto hint = theme::author;
			const auto [hw, hh] = xdraw::measure_text( hint );
			dl.text( wx + this->m_w - hw - 10.0f, footer_y + ( tokens::footer_h - hh ) * .5f, hint, tokens::col_text_dim );
			xui::end_window( );
		}
		xdraw::pop_font( );
		dl.pop_alpha( );
	}
	void menu::draw_navigation( )
	{
		struct item { const char* name; int page; };
		constexpr item items[]{ { "Legit", 1 }, { "Rage", 0 }, { "Anti Aim", 7 }, { "Visuals", 2 }, { "Misc", 5 }, { "Skins", 4 }, { "Config", 6 } };
		auto& dl = xui::draw::current( );
		const auto& input = xui::ctx( ).input;
		auto x = this->m_x + 6.0f;
		for ( const auto& item : items ) {
			const auto [tw, th] = xdraw::measure_text( item.name );
			const auto button = xui::rect{ x, this->m_y, tw + 20.0f, tokens::navigation_h };
			const auto hovered = input.in_rect( button ) && !xui::ctx( ).overlay_blocking( );
			if ( hovered && input.mouse_clicked ) {
				this->m_tab = item.page;
				this->m_subtab = 0;
				xui::ctx( ).active_window = xui::null_id;
			}
			const auto active = this->m_tab == item.page || ( item.page == 2 && this->m_tab == 3 );
			const auto highlight = xui::anim::lerp( xui::fnv1a( "navigation" ) + item.page, active ? 1.0f : 0.0f, 16.0f );
			const auto hover = xui::anim::lerp( xui::fnv1a( "navigation-hover" ) + item.page, hovered ? 1.0f : 0.0f, 16.0f );
			const auto color = xui::lerp( xui::lerp( tokens::col_text_dim, tokens::col_text, hover ), tokens::col_accent, highlight );
			dl.text( std::floor( x + 10.0f ), std::floor( button.y + ( button.h - th ) * .5f ), item.name, color );
			if ( highlight > .01f ) dl.rect_filled( x + 10.0f, button.bottom( ) - 2.0f, tw, 2.0f, tokens::col_accent.alpha( static_cast<std::uint8_t>( 255 * highlight ) ) );
			x += button.w + 1.0f;
		}
	}
	void menu::draw_top_bar( float w )
	{
		const auto visuals = this->m_tab == 2 || this->m_tab == 3;
		constexpr const char* visual_names[]{ "Enemies", "Allies", "Local", "Items", "Scene", "Weather" };
		const auto& def = k_subtab_defs[ this->m_tab ];
		const auto count = visuals ? 6 : def.count;
		const auto selected = this->m_subtab + ( this->m_tab == 3 ? 3 : 0 );
		const auto x = this->m_x + 12.0f, y = this->m_y + tokens::navigation_h + tokens::gap;
		const auto bw = w / count;
		auto& dl = xui::draw::current( );
		const auto& input = xui::ctx( ).input;
		dl.rect_filled( x, y, w, tokens::subtab_bar_h, tokens::col_card );
		dl.rect( x, y, w, tokens::subtab_bar_h, tokens::col_border );
		for ( int i = 0; i < count; ++i ) {
			const auto button = xui::rect{ x + bw * i, y, bw, tokens::subtab_bar_h };
			const auto hovered = input.in_rect( button ) && !xui::ctx( ).overlay_blocking( );
			if ( hovered && input.mouse_clicked ) {
				this->m_subtab = visuals ? i % 3 : i;
				if ( visuals ) this->m_tab = i < 3 ? 2 : 3;
				xui::ctx( ).active_window = xui::null_id;
			}
			const auto active = selected == i;
			if ( active || hovered ) dl.rect_filled( button.x + 1.0f, button.y + 1.0f, button.w - 2.0f, button.h - 2.0f, tokens::col_accent.alpha( active ? 24 : 12 ) );
			const auto label = visuals ? visual_names[i] : def.names[i];
			const auto [tw, th] = xdraw::measure_text( label );
			dl.text( std::floor( button.center_x( ) - tw * .5f ), std::floor( button.center_y( ) - th * .5f ), label, active ? tokens::col_accent : hovered ? tokens::col_text : tokens::col_text_dim );
		}
	}
	void menu::begin_column( int index ) const
	{
		const auto w = ( this->m_body_w - tokens::gap ) * .5f;
		xui::layout::set_cursor( this->m_body_x - this->m_x + index * ( w + tokens::gap ), this->m_body_y - this->m_y );
		xui::push_style_var( xui::style_var::window_pad_x, 0.0f );
		xui::push_style_var( xui::style_var::window_pad_y, 0.0f );
		xui::push_style_var( xui::style_var::border_thickness, 0.0f );
		xui::push_style_color( xui::style_col::child_bg, xdraw::color{} );
		xui::begin_child( index ? "##right-column" : "##left-column", w, this->m_body_h, true );
		xui::pop_style_color( );
		xui::pop_style_var( 3 );
	}
	void menu::end_column( ) const
	{
		xui::push_style_var( xui::style_var::window_pad_y, 0.0f );
		xui::end_child( );
		xui::pop_style_var( );
	}
	void menu::next_column( ) const
	{
		this->end_column( );
		this->begin_column( 1 );
	}
	void menu::sync_theme_style( ) const
	{
		theme::apply_style( );
	}
}
