#pragma once
#include <utilities/command_repeats.hpp>
#include <utilities/weapon_timing.hpp>
#include <core/systems/systems.hpp>

namespace features::combat {
	class double_tap {
		command_repeats::window m_commands{};
		std::uintptr_t m_controller{}, m_pawn{}, m_weapon{};
		command_repeats::input_history<proto::base_usercmd_pb, math::vector3> m_input{};
		bool m_available{};
		int m_reported_budget{ -1 };
		bool m_reported_repeat{};
		bool m_reported_defer{};
		std::uint64_t m_last_block_report{};
		weapon_timing::reconciliation m_cooldown{};
		std::uintptr_t m_network_client{};
		std::uint32_t m_ack_offset{};
		int m_observed_ack{}, m_observed_next{}, m_last_shot_command{};
		std::uint64_t m_last_timing_report{}, m_last_correction_report{};
		bool m_reported_prediction{};
	public:
		struct weapon_state {
			std::uintptr_t pawn{}, controller{}, weapon{}, services{};
			int command{}, tick{}, next_primary{}, next_secondary{}, shots{}, cycle{}, secondary_cycle{};
			float last_shot{};
			bool revolver{};
			explicit operator bool( ) const { return pawn && controller && weapon && cycle > 0; }
		};
		void set_available( bool available ) { m_available = available; reset( ); }
		void reset( );
		[[nodiscard]] int repeat_budget( ) const;
		void finish_command( systems::input::usercmd* cmd, bool predicted );
		int network_sequence( std::uintptr_t controller, int actual );
		[[nodiscard]] int first_to_send( int first, int last ) const;
		void set_network_client( std::uintptr_t client, std::uint32_t ack_offset ) { m_network_client = client; m_ack_offset = ack_offset; }
		[[nodiscard]] weapon_state capture_weapon( int command ) const;
		void after_run_command( const weapon_state& before, const weapon_state& after );
		void on_network_update( );
		[[nodiscard]] std::optional<bool> weapon_ready( systems::input::usercmd* cmd ) const;
		void note_shot( int command ) { m_last_shot_command = command; }
	};
	inline double_tap g_double_tap{};
}
