#include <core/features/features.hpp>
#include <core/features/combat/double_tap.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/logging/logging.hpp>

namespace features::combat {
	void double_tap::reset( ) {
		m_commands.reset( );
		m_controller = m_pawn = m_weapon = 0;
		m_input = {};
		m_cooldown.reset( );
		m_observed_ack = m_observed_next = m_last_shot_command = 0;
		m_last_timing_report = m_last_correction_report = 0;
		m_reported_prediction = false;
	}
	int double_tap::repeat_budget( ) const {
		if ( !m_available || !settings::g_combat.m_ragebot.enabled || !settings::g_combat.m_ragebot.double_tap ) return 0;
		const auto late = CONVAR( "sv_late_commands_allowed" );
		const auto message = CONVAR( "cl_usercmd_max_per_movemsg" );
		const auto substitutes = CONVAR( "cq_max_starved_substitute_commands" );
		return command_repeats::budget( late ? std::optional{ late->get<int>( ) } : std::nullopt,
			message ? std::optional{ message->get<int>( ) } : std::nullopt,
			substitutes ? std::optional{ substitutes->get<int>( ) } : std::nullopt );
	}
	void double_tap::finish_command( systems::input::usercmd* cmd, bool predicted ) {
		const auto limit = repeat_budget( );
		if ( settings::g_combat.m_ragebot.enabled && settings::g_combat.m_ragebot.double_tap ) {
			if ( m_reported_budget != limit ) {
				logging::console::print( "[double tap] repeat budget {}; network hook {}", limit, m_available ? "ready" : "unavailable" );
				m_reported_budget = limit;
				m_reported_repeat = false;
				m_reported_defer = false;
			}
		} else { m_reported_budget = -1; m_reported_repeat = false; }
		const auto local = systems::g_local.get( );
		const auto& ctx = g_shared.ctx( );
		const auto base = cmd ? cmd->csgo_user_cmd.base( ) : nullptr;
		const auto view = base ? base->viewangles( ) : nullptr;
		if ( !limit || !local.is_alive || !local.controller || !local.pawn || !ctx.valid || !base || !view ||
			ctx.weapon_type < cstypes::weapon_type::pistol || ctx.weapon_type > cstypes::weapon_type::lmg ) {
			reset( ); return;
		}
		if ( m_controller != local.controller || m_pawn != local.pawn || m_weapon != ctx.weapon ) {
			reset( ); m_controller = local.controller; m_pawn = local.pawn; m_weapon = ctx.weapon;
		}
		const math::vector3 angles{ view->m_x, view->m_y, view->m_z };
		const auto flags = memory::read<std::uint32_t>( local.pawn + SCHEMA( "C_BaseEntity", "m_fFlags"_hash ) );
		const auto move_type = memory::read<int>( local.pawn + SCHEMA( "C_BaseEntity", "m_nActualMoveType"_hash ) );
		m_input.begin( cmd->command_number );
		const auto& previous = m_input.previous;
		const auto input_block = command_repeats::inspect_input( *cmd, previous.base, previous.number, previous.buttons, previous.angles );
		// Keep only inputs already equivalent to the server's repeated command.
		// Changed movement, shot history, aim, button edges and weapon actions go out immediately.
		const char* blocked = !predicted ? "prediction inactive" :
			!( flags & cstypes::entity_flags::on_ground ) ? "airborne" :
			( flags & 0x40u ) ? "frozen" : move_type != cstypes::move_type::walk ? "move type" :
			g_rage.is_firing_this_tick( ) ? "firing" : g_rage.is_cocking_revolver( ) ? "revolver cocking" :
			cmd->csgo_user_cmd.m_left_hand_desired != previous.left_hand ? "hand change" :
			( cmd->buttons.value & ( cstypes::command_buttons::in_jump | cstypes::command_buttons::in_use ) ) ? "jump/use" :
			input_block != command_repeats::input_block::none ? command_repeats::name( input_block ) : nullptr;
		const auto eligible = !blocked;
		const auto repeat = m_commands.record( cmd->command_number, eligible, limit );
		if ( repeat && !m_reported_repeat ) {
			logging::console::print( "[double tap] command repeats active: command {}, budget {}", cmd->command_number, limit );
			m_reported_repeat = true;
		}
		if ( blocked && !m_reported_repeat && GetTickCount64( ) - m_last_block_report >= 3000 ) {
			logging::console::print( "[double tap] charging blocked: {}; command {}, previous {}, FX options {}/{}/{}",
				blocked, cmd->command_number, previous.number, cmd->csgo_user_cmd.m_is_predicting_body_shot_fx,
				cmd->csgo_user_cmd.m_is_predicting_head_shot_fx, cmd->csgo_user_cmd.m_is_predicting_kill_ragdolls );
			m_last_block_report = GetTickCount64( );
		}
		m_input.current = { cmd->command_number, *base, angles, cmd->buttons.value, cmd->csgo_user_cmd.m_left_hand_desired };
	}
	int double_tap::network_sequence( std::uintptr_t controller, int actual ) {
		const auto local = systems::g_local.get( );
		if ( controller != local.controller ) return actual;
		const auto limit = repeat_budget( );
		if ( !limit || !local.is_alive || controller != m_controller || local.controller != m_controller || local.pawn != m_pawn ) {
			reset( ); return actual;
		}
		const auto sequence = m_commands.advertise( actual, limit );
		if ( sequence < actual && !m_reported_defer ) {
			logging::console::print( "[double tap] packet deferral active: newest {}, sending through {}", actual, sequence );
			m_reported_defer = true;
		}
		return sequence;
	}
	int double_tap::first_to_send( int first, int last ) const {
		const auto local = systems::g_local.get( );
		if ( !local.is_alive || local.controller != m_controller || local.pawn != m_pawn ) return first;
		return m_commands.first_to_send( first, last, repeat_budget( ) );
	}
	double_tap::weapon_state double_tap::capture_weapon( int command ) const {
		if ( !repeat_budget( ) ) return {};
		const auto local = systems::g_local.get( );
		if ( !local.is_alive || !local.pawn || !local.controller ) return {};
		const auto services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pWeaponServices"_hash ) );
		if ( !services ) return {};
		const auto handle = memory::read<std::uint32_t>( services + SCHEMA( "CPlayer_WeaponServices", "m_hActiveWeapon"_hash ) );
		const auto weapon = systems::g_entities.lookup( handle );
		if ( !weapon ) return {};
		const auto data = memory::read<std::uintptr_t>( weapon + SCHEMA( "C_BaseEntity", "m_nSubclassID"_hash ) + 8 );
		if ( !data ) return {};
		const auto type = memory::read<int>( data + SCHEMA( "CCSWeaponBaseVData", "m_WeaponType"_hash ) );
		if ( type < cstypes::weapon_type::pistol || type > cstypes::weapon_type::lmg ) return {};
		const auto cycles = data + SCHEMA( "CCSWeaponBaseVData", "m_flCycleTime"_hash );
		weapon_state state{};
		state.pawn = local.pawn; state.controller = local.controller; state.weapon = weapon; state.services = services;
		state.command = command;
		state.tick = memory::read<int>( local.controller + SCHEMA( "CBasePlayerController", "m_nTickBase"_hash ) );
		state.next_primary = memory::read<int>( weapon + SCHEMA( "C_BasePlayerWeapon", "m_nNextPrimaryAttackTick"_hash ) );
		state.next_secondary = memory::read<int>( weapon + SCHEMA( "C_BasePlayerWeapon", "m_nNextSecondaryAttackTick"_hash ) );
		state.shots = memory::read<int>( local.pawn + SCHEMA( "C_CSPlayerPawn", "m_iShotsFired"_hash ) );
		state.last_shot = memory::read<float>( weapon + SCHEMA( "C_CSWeaponBase", "m_fLastShotTime"_hash ) );
		state.cycle = weapon_timing::cycle_ticks( memory::read<float>( cycles ) );
		state.secondary_cycle = weapon_timing::cycle_ticks( memory::read<float>( cycles + 4 ) );
		state.revolver = memory::read<bool>( data + SCHEMA( "CCSWeaponBaseVData", "m_bIsRevolver"_hash ) );
		return state;
	}
	void double_tap::after_run_command( const weapon_state& before, const weapon_state& after ) {
		if ( !before || !after || before.pawn != after.pawn || before.weapon != after.weapon || after.command <= 0 ) return;
		m_cooldown.bind( after.pawn, after.weapon );
		if ( !m_reported_prediction ) {
			logging::console::print( "[double tap] native weapon prediction captured: command {}, tick {}, cycle {}", after.command, after.tick, after.cycle );
			m_reported_prediction = true;
		}
		auto adjusted = after.next_primary;
		const auto shot = before.shots != after.shots && std::isfinite( after.last_shot ) && before.last_shot != after.last_shot;
		if ( shot ) {
			adjusted = m_cooldown.adjusted_next( after.next_primary, after.tick, after.cycle );
			if ( adjusted != after.next_primary ) {
				memory::write<int>( after.weapon + SCHEMA( "C_BasePlayerWeapon", "m_nNextPrimaryAttackTick"_hash ), adjusted );
				if ( GetTickCount64( ) - m_last_correction_report >= 1000 ) {
					logging::console::print( "[double tap] weapon timer reconciled: command {}, {} -> {} ({})", after.command,
						after.next_primary, adjusted, weapon_timing::name( m_cooldown.rule( ) ) );
					m_last_correction_report = GetTickCount64( );
				}
			}
			if ( after.revolver && m_cooldown.rule( ) == weapon_timing::mode::cycle_minus_three ) {
				const auto secondary = m_cooldown.adjusted_next( after.next_secondary, after.tick, after.secondary_cycle );
				if ( secondary != after.next_secondary ) memory::write<int>( after.weapon + SCHEMA( "C_BasePlayerWeapon", "m_nNextSecondaryAttackTick"_hash ), secondary );
			}
		}
		m_cooldown.remember( after.command, after.next_primary, adjusted );
	}
	void double_tap::on_network_update( ) {
		const auto state = capture_weapon( 0 );
		if ( !state ) { m_cooldown.reset( ); m_observed_ack = 0; return; }
		if ( !m_network_client || !m_ack_offset ) return;
		const auto ack = memory::safe_read<int>( m_network_client + m_ack_offset ).value_or( 0 );
		if ( ack <= 0 || ( ack == m_observed_ack && state.next_primary == m_observed_next ) ) return;
		m_cooldown.bind( state.pawn, state.weapon );
		if ( m_cooldown.observe( ack, state.next_primary, state.tick, state.cycle ) ) {
			logging::console::print( "[double tap] server weapon timing: {} (ack {}, next {}, tick {}, cycle {})",
				weapon_timing::name( m_cooldown.rule( ) ), ack, state.next_primary, state.tick, state.cycle );
			m_last_timing_report = GetTickCount64( );
		} else if ( m_cooldown.rule( ) == weapon_timing::mode::unknown && GetTickCount64( ) - m_last_timing_report >= 5000 ) {
			const auto predicted = m_cooldown.prediction( ack );
			logging::console::print( "[double tap] weapon timing unconfirmed: ack {}, captured {}, received {}, predicted {}, tick {}, cycle {}",
				ack, predicted.has_value( ), state.next_primary, predicted ? predicted->adjusted : 0, state.tick, state.cycle );
			m_last_timing_report = GetTickCount64( );
		}
		m_observed_ack = ack; m_observed_next = state.next_primary;
	}
	std::optional<bool> double_tap::weapon_ready( systems::input::usercmd* cmd ) const {
		if ( !cmd || !repeat_budget( ) || m_cooldown.rule( ) == weapon_timing::mode::unknown ) return std::nullopt;
		const auto state = capture_weapon( cmd->command_number );
		if ( !state || !m_cooldown.matches( state.pawn, state.weapon ) ) return std::nullopt;
		if ( cmd->command_number == m_last_shot_command ) return false;
		const auto get_time = PATTERN( patterns::prediction_weapon_time );
		if ( !get_time ) return std::nullopt;
		const auto identity = memory::read<std::uintptr_t>( state.weapon + SCHEMA( "CEntityInstance", "m_pEntity"_hash ) );
		if ( !identity ) return std::nullopt;
		const auto world = memory::read<std::uint32_t>( identity + 0x38 );
		weapon_timing::time time{};
		memory::call<void>( get_time, &time, world );
		const auto ratio = memory::read<float>( state.weapon + SCHEMA( "C_BasePlayerWeapon", "m_flNextPrimaryAttackTickRatio"_hash ) );
		const auto owner_next = memory::read<float>( state.services + SCHEMA( "CCSPlayer_WeaponServices", "m_flNextAttack"_hash ) );
		return time.reaches( state.next_primary, ratio ) && std::isfinite( owner_next ) &&
			double( owner_next ) <= ( double( time.tick ) + time.fraction ) * cstypes::tick_interval;
	}
}
