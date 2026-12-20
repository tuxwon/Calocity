#pragma once
#include <string>
#include <vector>
#include <external/xdraw/xdraw.hpp>
namespace rendering {
	class context
	{
	public:
		bool initialize( IDXGISwapChain* swap_chain );
		void shutdown( );
		void on_present( IDXGISwapChain* swap_chain );
		void on_resize_buffers( );
		void on_resize_buffers_post( IDXGISwapChain* swap_chain );
		[[nodiscard]] HWND get_window( ) const { return this->m_window; }
		[[nodiscard]] ID3D11Device* get_device( ) const { return this->m_device; }
		[[nodiscard]] ID3D11DeviceContext* get_context( ) const { return this->m_context; }
		[[nodiscard]] bool is_initialized( ) const { return this->m_initialized; }
		[[nodiscard]] bool ui_assets_ready( ) const { return this->m_ui_assets_ready; }
	private:
		void create_rtv( IDXGISwapChain* swap_chain );
		void setup_zdraw( HWND window );
		bool try_bind_ui_assets( );
		ID3D11Device* m_device{ nullptr };
		ID3D11DeviceContext* m_context{ nullptr };
		ID3D11RenderTargetView* m_rtv{ nullptr };
		HWND m_window{ nullptr };
		bool m_initialized{ false };
		bool m_ui_assets_ready{ false };
	};
    class menu
    {
    public:
        void draw( );
        // Draw the xui surface independently of game input/cursor ownership.
        void draw_interface( float fade = 1.0f );
        void shutdown( ) const;
        void toggle( ) { this->m_open = !this->m_open; }
		[[nodiscard]] bool is_open( ) const { return this->m_open; }
		void apply_saved_cursor( );
        enum class tab : int
        {
            ragebot, legitbot, player, world, skins, misc, config, antiaim, count
        };
	private:
        void draw_navigation( );
        void draw_top_bar( float w );
        void begin_column( int index ) const;
        void next_column( ) const;
        void end_column( ) const;
        void sync_theme_style( ) const;
        void draw_ragebot( float group_w ) const;
        void draw_antiaim( float group_w ) const;
        void draw_legitbot( float group_w ) const;
        void draw_player( float group_w ) const;
        void draw_world( float group_w ) const;
        void draw_skins( float group_w ) const;
        void draw_misc( float group_w ) const;
        void draw_config( float group_w );
        bool m_open{ true };
        bool m_config_modal_open{};
        bool m_config_cloud_refresh_pending{};
        bool m_config_advanced_open{};
        bool m_last_open{ true };
        float m_open_anim{ 1.0f };
        std::uint8_t m_saved_relative_mouse{};
		bool m_has_saved_cursor{};
		int m_saved_cursor_x{};
		int m_saved_cursor_y{};
        float m_x{ 100.0f };
        float m_y{ 100.0f };
        float m_w{ 620.0f };
        float m_h{ 460.0f };
        float m_body_x{};
        float m_body_y{};
        float m_body_w{};
        float m_body_h{};
        int m_tab{};
        int m_subtab{};
        static constexpr auto k_max_subtabs{ 6 };
        struct subtab_info
        {
            const char* names[ k_max_subtabs ]{};
            int count{};
        };
        static constexpr subtab_info k_subtab_defs[ static_cast< int >( tab::count ) ]
        {
            { { "pistol", "smg", "rifle", "shotgun", "sniper", "lmg" }, 6 },
            { { "pistol", "smg", "rifle", "shotgun", "sniper", "lmg" }, 6 },
            { { "enemies", "allies", "local" },                         3 },
            { { "esp", "scene", "weather" },                            3 },
            { { "guns", "knives", "gloves", "agents" },                 4 },
            { { "main", "removals", "camera", "hud" },                  4 },
            { { "general" },                                            1 },
            { { "general" },                                            1 }
        };
    };
	class widgets
	{
	public:
		void draw( );
		static inline std::string s_map_name{};
	private:
		void watermark( xdraw::draw_list& draw_list );
		void keybinds( xdraw::draw_list& draw_list );
	};
	class fonts
	{
	public:
		void initialize( );
		xdraw::font* inter_bold{};
		xdraw::font* menu{};
		xdraw::font* smallest_pixel7{};
	};
	inline context g_context{};
	inline menu g_menu{};
	inline widgets g_widgets{};
	inline fonts g_fonts{};
}
