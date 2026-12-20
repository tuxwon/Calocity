#include "../subtick_strafe_math.hpp"
#include <core/features/features.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/memory/memory.hpp>
#include <utilities/subtick_steps.hpp>

namespace features::movement
{
void subtick_strafer::on_create_move(systems::input::usercmd *cmd)
{
	this->on_create_move(cmd, cmd ? cmd->buttons.value : 0);
}
void subtick_strafer::on_create_move(systems::input::usercmd *cmd, std::uintptr_t input_buttons)
{
	this->m_handled_this_tick = false;
	if (!cmd || (!settings::g_movement.subtick_strafer.value && !settings::g_movement.airstrafe.value) ||
		g_jumpbug.active_this_tick() || combat::g_rage.is_firing_this_tick() || combat::g_rage.should_stop() ||
		misc::g_projectile_trajectory.should_stop())
		return;
	const auto local = systems::g_local.get();
	const auto &context = combat::g_shared.ctx();
	const auto &pre = systems::g_prediction.pre();
	if (!local.is_alive || !local.pawn ||
		((pre.flags & cstypes::entity_flags::on_ground) && !g_bhop.jumped_this_command()) ||
		(cmd->buttons.value & cstypes::command_buttons::in_sprint))
		return;
	const auto move_type = memory::read<std::uint8_t>(local.pawn + SCHEMA("C_BaseEntity", "m_nActualMoveType"_hash));
	if (move_type == cstypes::move_type::ladder || move_type == cstypes::move_type::noclip)
		return;
	const auto base = cmd->csgo_user_cmd.mutable_base();
	if (!base || !base->viewangles())
		return;
	const float takeoff = (pre.flags & cstypes::entity_flags::on_ground) ? g_bhop.jump_fraction() : 0.f;
	if (!subtick_strafe_math::sample_count(
		base->subtick_moves_size(), settings::g_combat.m_ragebot.enabled.value, takeoff))
		return;
	const auto movement =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
	const auto air_accelerate = CONVAR("sv_airaccelerate");
	const auto air_max_wishspeed = CONVAR("sv_air_max_wishspeed");
	const auto quantize = CONVAR("sv_quantize_movement_input");
	const auto maxspeed = CONVAR("sv_maxspeed");
	const auto gravity = CONVAR("sv_gravity");
	const auto stamina_recovery = CONVAR("sv_staminarecoveryrate");
	if (!movement || !air_accelerate || !air_max_wishspeed || !quantize || !maxspeed || !gravity || !stamina_recovery)
		return;

	const auto buttons = cmd->buttons.value;
	auto check_button = [&](std::uintptr_t button, std::uintptr_t opposite)
	{
		if (!(input_buttons & button))
			this->m_last_pressed &= ~button;
		else if (!(this->m_last_buttons & button) || !(this->m_last_pressed & opposite))
			this->m_last_pressed = (this->m_last_pressed & ~opposite) | button;
	};
	check_button(cstypes::command_buttons::in_moveleft, cstypes::command_buttons::in_moveright);
	check_button(cstypes::command_buttons::in_moveright, cstypes::command_buttons::in_moveleft);
	check_button(cstypes::command_buttons::in_forward, cstypes::command_buttons::in_back);
	check_button(cstypes::command_buttons::in_back, cstypes::command_buttons::in_forward);
	this->m_last_buttons = input_buttons;
	float offset{};
	if (this->m_last_pressed & cstypes::command_buttons::in_moveleft)
		offset = 90.0f;
	else if (this->m_last_pressed & cstypes::command_buttons::in_moveright)
		offset = -90.0f;
	if (this->m_last_pressed & cstypes::command_buttons::in_forward)
		offset *= 0.5f;
	else if (this->m_last_pressed & cstypes::command_buttons::in_back)
		offset = -offset * 0.5f + 180.0f;
	const auto target_yaw = std::remainder(systems::g_input.get_camera_angles().y + offset, 360.0f);
	const auto command_yaw = base->viewangles()->y();
	if (!std::isfinite(target_yaw) || !std::isfinite(command_yaw))
		return;
	auto move_speed = std::min(maxspeed->get<float>(), 260.0f);
	const auto movement_max = memory::read<float>(movement + SCHEMA("CPlayer_MovementServices", "m_flMaxspeed"_hash));
	if (movement_max > 0.0f)
		move_speed = std::min(move_speed, movement_max);
	if (context.valid && context.weapon_max_speed > 0.0f)
		move_speed = std::min(move_speed, context.weapon_max_speed);
	if ((pre.flags & cstypes::entity_flags::ducking) || (buttons & cstypes::command_buttons::in_duck))
		move_speed *= 0.34f;
	const auto gravity_scale = memory::read<float>(local.pawn + SCHEMA("C_BaseEntity", "m_flActualGravityScale"_hash));
	const subtick_strafe_math::parameters config{move_speed,
												 air_accelerate->get<float>(),
												 air_max_wishspeed->get<float>(),
												 gravity->get<float>() * gravity_scale,
												 stamina_recovery->get<float>(),
												 quantize->get<bool>()};
	subtick_strafe_math::state state{pre.networked_velocity.x,
									 pre.networked_velocity.y,
									 pre.networked_velocity.z,
									 pre.surface_friction,
									 pre.stamina,
									 pre.last_movement_impulses.x,
									 pre.last_movement_impulses.y,
									 0.0f,
									 this->m_side_switch};
	if (!(pre.movement_buttons & (cstypes::command_buttons::in_forward | cstypes::command_buttons::in_back)))
		state.forward = 0.0f;
	if (!(pre.movement_buttons & (cstypes::command_buttons::in_moveleft | cstypes::command_buttons::in_moveright)))
		state.left = 0.0f;
	const auto bunnyhopping = CONVAR("sv_enablebunnyhopping");
	if ((pre.flags & cstypes::entity_flags::on_ground) && bunnyhopping && !bunnyhopping->get<bool>())
	{
		const auto limit = movement_max * 1.1f;
		const auto speed = std::sqrt(state.velocity_x * state.velocity_x + state.velocity_y * state.velocity_y +
									 state.velocity_z * state.velocity_z);
		if (limit > 0.0f && speed > limit)
		{
			state.velocity_x *= limit / speed;
			state.velocity_y *= limit / speed;
			state.velocity_z *= limit / speed;
		}
	}
	const auto ticks = subtick_strafe_math::adaptive_sample_count(
		base->subtick_moves_size(), settings::g_combat.m_ragebot.enabled.value, takeoff, state, config);
	const auto direction = subtick_strafe_math::make_directions(target_yaw, command_yaw);
	int injected{};
	for (int i = 0; i < ticks; ++i)
	{
		auto next = state;
		const auto sample = subtick_strafe_math::advance(next, config, direction,
														 subtick_strafe_math::sample_fraction(takeoff, i, ticks),
														 subtick_strafe_math::sample_fraction(takeoff, i + 1, ticks));
		const auto step = systems::g_input.acquire_subtick_step(base->mutable_subtick_moves());
		if (!step)
			break;
		step->set_when(sample.when);
		step->set_analog_forward_delta(sample.forward_delta);
		step->set_analog_left_delta(sample.left_delta);
		if (sample.yaw_delta != 0.0f)
			step->set_yaw_delta(sample.yaw_delta);
		state = next;
		++injected;
	}
	if (!injected)
		return;
	base->set_forwardmove(state.forward);
	base->set_leftmove(state.left);
	cmd->buttons.set_button(cstypes::command_buttons::in_forward, state.forward > 0.0f);
	cmd->buttons.set_button(cstypes::command_buttons::in_back, state.forward < 0.0f);
	cmd->buttons.set_button(cstypes::command_buttons::in_moveleft, state.left > 0.0f);
	cmd->buttons.set_button(cstypes::command_buttons::in_moveright, state.left < 0.0f);
	subtick_steps::sort(base);
	this->m_side_switch = state.side_switch;
	this->m_handled_this_tick = true;
}
} // namespace features::movement
