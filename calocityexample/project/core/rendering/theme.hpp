#pragma once
#include "rendering.hpp"
#include <external/xdraw/xui/xui.hpp>
#include <cmath>
#include <format>

namespace rendering::theme {
	inline constexpr std::string_view brand{ "blanket.wtf" };
	inline constexpr std::string_view author{ "surgethedude" };
	inline constexpr float header_h = 24.0f, row_h = 22.0f, padding = 9.0f;
	inline xdraw::font* font( ) { return g_fonts.menu ? g_fonts.menu : g_fonts.inter_bold; }
	struct font_scope {
		font_scope( ) { xdraw::push_font( font( ) ); }
		~font_scope( ) { xdraw::pop_font( ); }
		font_scope( const font_scope& ) = delete;
		font_scope& operator=( const font_scope& ) = delete;
	};
	struct alpha_scope {
		xdraw::draw_list& list;
		alpha_scope( xdraw::draw_list& dl, float alpha ) : list( dl ) { list.push_alpha( list.alpha( ) * std::clamp( alpha, 0.0f, 1.0f ) ); }
		~alpha_scope( ) { list.pop_alpha( ); }
	};
	inline void surface( xdraw::draw_list& dl, float x, float y, float w, float h ) {
		dl.rect_filled( x, y, w, h, tokens::col_card );
		dl.rect( x, y, w, h, tokens::col_border );
	}
	inline void header( xdraw::draw_list& dl, float x, float y, float w, std::string_view title ) {
		dl.rect_filled( x + 1.0f, y + 1.0f, w - 2.0f, header_h - 1.0f, tokens::col_elevated );
		dl.line( x + 1.0f, y + header_h, x + w - 1.0f, y + header_h, tokens::col_accent.alpha( 140 ) );
		const auto th = xdraw::measure_text( title ).second;
		dl.text( x + padding, std::floor( y + ( header_h - th ) * .5f ), title, tokens::col_text );
	}
	struct row {
		std::string label{}, value{};
		xdraw::color value_color{};
		ID3D11ShaderResourceView* image{};
	};
	inline float list_height( std::size_t count ) { return header_h + row_h * float( count ) + 1.0f; }
	inline float list_width( std::string_view title, std::span<const row> rows, float minimum = 170.0f, float maximum = 300.0f ) {
		font_scope scope;
		auto width = (std::max)( minimum, xdraw::measure_text( title ).first + padding * 2.0f );
		for ( const auto& r : rows ) width = (std::max)( width, xdraw::measure_text( r.label ).first + xdraw::measure_text( r.value ).first + padding * 2.0f + 18.0f + ( r.image ? 22.0f : 0.0f ) );
		return (std::min)( width, maximum );
	}
	inline void list_panel( xdraw::draw_list& dl, float x, float y, float w, std::string_view title, std::span<const row> rows, float alpha = 1.0f ) {
		font_scope scope;
		alpha_scope fade( dl, alpha );
		surface( dl, x, y, w, list_height( rows.size( ) ) );
		header( dl, x, y, w, title );
		for ( std::size_t i = 0; i < rows.size( ); ++i ) {
			const auto& r = rows[i];
			const auto ry = y + header_h + float( i ) * row_h;
			auto right = x + w - padding;
			if ( i ) dl.line( x + padding, ry, right, ry, tokens::col_border.alpha( 135 ) );
			if ( r.image ) {
				dl.image( right - 16.0f, ry + 3.0f, 16.0f, 16.0f, r.image );
				right -= 22.0f;
			}
			const auto [vw, vh] = xdraw::measure_text( r.value );
			// Keep long player/bind names inside their column, ahead of the value.
			const auto label = xui::truncate( r.label, (std::max)( 0.0f, right - x - padding - vw - ( r.value.empty( ) ? 0.0f : 14.0f ) ) );
			const auto lh = xdraw::measure_text( label ).second;
			dl.push_clip( x + 1.0f, ry, w - 2.0f, row_h );
			dl.text( x + padding, std::floor( ry + ( row_h - lh ) * .5f ), label, tokens::col_text );
			dl.text( right - vw, std::floor( ry + ( row_h - vh ) * .5f ), r.value, r.value_color.a ? r.value_color : tokens::col_accent );
			dl.pop_clip( );
		}
	}
	inline float watermark_width( std::span<const std::string> segments ) {
		font_scope scope;
		auto width = padding * 2.0f;
		for ( std::size_t i = 0; i < segments.size( ); ++i ) width += xdraw::measure_text( segments[i] ).first + ( i ? 18.0f : 0.0f );
		return width;
	}
	inline void watermark( xdraw::draw_list& dl, float x, float y, float w, std::span<const std::string> segments ) {
		font_scope scope;
		constexpr auto h = 26.0f;
		surface( dl, x, y, w, h );
		dl.rect_filled( x + 1.0f, y + 1.0f, w - 2.0f, h - 2.0f, tokens::col_elevated );
		dl.line( x, y + h - 1.0f, x + w, y + h - 1.0f, tokens::col_accent.alpha( 160 ) );
		dl.push_clip( x + 1.0f, y + 1.0f, w - 2.0f, h - 2.0f );
		auto tx = x + padding;
		for ( std::size_t i = 0; i < segments.size( ); ++i ) {
			if ( i ) { dl.line( tx + 8.0f, y + 7.0f, tx + 8.0f, y + h - 7.0f, tokens::col_border ); tx += 18.0f; }
			const auto [tw, th] = xdraw::measure_text( segments[i] );
			dl.text( tx, std::floor( y + ( h - th ) * .5f ), segments[i], i ? tokens::col_text_dim : tokens::col_accent );
			tx += tw;
		}
		dl.pop_clip( );
	}
	inline void log_background( xdraw::draw_list& dl, float x, float y, float w, float h ) {
		surface( dl, x, y, w, h );
		dl.rect_filled( x, y, 2.0f, h, tokens::col_accent );
	}
	inline void velocity( xdraw::draw_list& dl, float x, float y, float w, bool counter, bool chart, float speed, std::span<const float> history, float scale, float chart_h ) {
		font_scope scope;
		const auto h = header_h + ( chart ? chart_h + padding * 2.0f : 1.0f );
		surface( dl, x, y, w, h ); header( dl, x, y, w, "Velocity" );
		if ( counter ) {
			const auto value = std::format( "{:.0f} u/s", speed );
			const auto [tw, th] = xdraw::measure_text( value );
			dl.text( x + w - padding - tw, std::floor( y + ( header_h - th ) * .5f ), value, tokens::col_accent );
		}
		if ( !chart || history.size( ) < 2 ) return;
		const auto plot_x = x + padding, plot_y = y + header_h + padding;
		const auto plot_w = w - padding * 2.0f;
		dl.line( plot_x, plot_y + chart_h, plot_x + plot_w, plot_y + chart_h, tokens::col_border );
		const auto step = plot_w / float( history.size( ) - 1 );
		dl.push_clip( plot_x, plot_y, plot_w, chart_h + 1.0f );
		for ( std::size_t i = 1; i < history.size( ); ++i ) {
			const auto x0 = plot_x + float( i - 1 ) * step, x1 = plot_x + float( i ) * step;
			const auto y0 = plot_y + chart_h * ( 1.0f - std::clamp( history[i - 1] / (std::max)( scale, 1.0f ), 0.0f, 1.0f ) );
			const auto y1 = plot_y + chart_h * ( 1.0f - std::clamp( history[i] / (std::max)( scale, 1.0f ), 0.0f, 1.0f ) );
			const auto top = (std::min)( y0, y1 );
			dl.rect_filled_gradient( x0, top, (std::max)( step, 1.0f ), plot_y + chart_h - top, tokens::col_accent.alpha( 30 ), tokens::col_accent.alpha( 30 ), tokens::col_accent.alpha( 0 ), tokens::col_accent.alpha( 0 ) );
			dl.line( x0, y0, x1, y1, tokens::col_accent, 1.5f );
		}
		dl.pop_clip( );
	}
	inline void apply_style( ) {
		auto& s = xui::ctx( ).style;
		s.rounding = tokens::card_rounding;
		s.checkbox_rounding = s.button_rounding = s.keybind_rounding = s.combo_rounding = 2.0f;
		s.popup_rounding = s.combo_popup_rounding = s.picker_popup_rounding = s.text_input_rounding = 2.0f;
		s.color_swatch_rounding = 1.0f;
		s.window_pad_x = 9.0f; s.window_pad_y = 9.0f;
		s.item_spacing_x = 7.0f; s.item_spacing_y = 7.0f;
		s.frame_pad_x = 6.0f; s.frame_pad_y = 3.0f;
		s.border_thickness = 1.0f;
		s.checkbox_size = 13.0f; s.slider_h = 5.0f;
		s.keybind_h = s.combo_h = 20.0f; s.combo_item_h = 21.0f;
		s.text_input_h = 23.0f; s.swatch_w = 22.0f; s.swatch_h = 13.0f;
		s.window_bg = tokens::col_dark; s.window_border = tokens::col_border;
		s.child_bg = tokens::col_card; s.child_border = tokens::col_border;
		s.checkbox_bg = tokens::col_dark; s.checkbox_border = xdraw::color{ 73, 64, 83 };
		s.checkbox_mark = tokens::col_accent; s.checkbox_mark_icon = tokens::col_dark;
		s.slider_track = xdraw::color{ 46, 40, 54 }; s.slider_fill = tokens::col_accent;
		s.button_bg = tokens::col_elevated; s.button_border = tokens::col_border;
		s.button_hovered = xdraw::color{ 49, 41, 59 }; s.button_active = tokens::col_accent;
		s.keybind_bg = tokens::col_dark; s.keybind_border = tokens::col_border; s.keybind_waiting = tokens::col_accent;
		s.combo_bg = tokens::col_dark; s.combo_border = tokens::col_border; s.combo_arrow = tokens::col_text_dim;
		s.combo_hovered = tokens::col_elevated; s.combo_popup_bg = tokens::col_elevated; s.combo_popup_border = tokens::col_border;
		s.combo_popup_item_hovered = xdraw::color{ 57, 44, 70 }; s.combo_popup_item_selected = tokens::col_accent.alpha( 38 );
		s.popup_bg = tokens::col_elevated; s.popup_border = tokens::col_border;
		s.picker_bg = tokens::col_dark; s.picker_border = tokens::col_border; s.picker_popup_bg = tokens::col_elevated; s.picker_popup_border = tokens::col_border;
		s.text_input_bg = tokens::col_dark; s.text_input_border = tokens::col_border;
		s.separator = tokens::col_accent.alpha( 110 ); s.text = tokens::col_text; s.text_dim = tokens::col_text_dim; s.accent = tokens::col_accent;
	}
}
