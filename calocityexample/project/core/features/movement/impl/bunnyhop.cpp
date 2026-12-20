#include "../movement.hpp"
#include <core/features/features.hpp>
#include <core/settings.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/memory/memory.hpp>
#include <utilities/subtick_steps.hpp>
namespace features::movement
{
namespace
{
[[nodiscard]] bool valid_movement(const systems::local::snapshot &local)
{
	if (!local.is_alive || !local.pawn)
		return false;
	const auto type = memory::read<std::uint8_t>(local.pawn + SCHEMA("C_BaseEntity", "m_nActualMoveType"_hash));
	return type != cstypes::move_type::ladder && type != cstypes::move_type::noclip;
}
[[nodiscard]] float jump_cooldown(const systems::local::snapshot &local)
{
	if (systems::g_prediction.command_prepared())
		return systems::g_prediction.pre().next_jump_fraction;
	const auto movement =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
	const auto penalty = CONVAR("sv_jump_spam_penalty_time");
	const auto from_global = PATTERN(patterns::prediction_from_global);
	if (!movement || !local.controller || !penalty || !from_global)
		return 0.f;
	const auto tick = memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	const auto identity = memory::read<std::uintptr_t>(local.pawn + SCHEMA("CEntityInstance", "m_pEntity"_hash));
	const auto world = identity ? memory::read<std::uint32_t>(identity + 0x38) : 0u;
	int world_tick{};
	memory::call<void>(from_global, &world_tick, tick, world);
	const auto jump = movement + SCHEMA("CCSPlayer_MovementServices", "m_ModernJump"_hash);
	return movement_prediction::next_jump_fraction(
		memory::read<int>(jump + SCHEMA("CCSPlayerModernJump", "m_nLastActualJumpPressTick"_hash)),
		memory::read<float>(jump + SCHEMA("CCSPlayerModernJump", "m_flLastActualJumpPressFrac"_hash)), world_tick,
		penalty->get<float>());
}
[[nodiscard]] std::optional<float> predict_landing_fraction(std::uintptr_t local_pawn, std::uintptr_t movement_services,
															const systems::prediction::state &prestate,
															bool holding_duck)
{
	if (prestate.networked_velocity.z > 0.0f)
	{
		return std::nullopt;
	}
	const auto duck_amount =
		memory::read<float>(movement_services + SCHEMA("CCSPlayer_MovementServices", "m_flDuckAmount"_hash));
	const auto mins = memory::read<math::vector3>(local_pawn + SCHEMA("C_BaseModelEntity", "m_Collision"_hash) +
												  SCHEMA("CCollisionProperty", "m_vecMins"_hash));
	auto maxs = memory::read<math::vector3>(local_pawn + SCHEMA("C_BaseModelEntity", "m_Collision"_hash) +
											SCHEMA("CCollisionProperty", "m_vecMaxs"_hash));
	auto trace_origin = prestate.networked_origin;
	if (holding_duck && duck_amount > 0.0f)
	{
		const auto standing_height{72.0f};
		const auto duck_hull_diff = standing_height - maxs.z;
		trace_origin.z -= duck_hull_diff * 0.5f;
		maxs.z = standing_height;
	}
	const auto trace_mask = systems::g_tracing.player_trace_mask(local_pawn);
	const auto filter = systems::g_tracing.make_player_movement_filter(local_pawn, trace_mask, 11);
	const auto sv_gravity = CONVAR("sv_gravity")->get<float>();
	const auto sv_standable_normal = CONVAR("sv_standable_normal")->get<float>();
	const auto gravity_scale = memory::read<float>(local_pawn + SCHEMA("C_BaseEntity", "m_flActualGravityScale"_hash));
	auto velocity = prestate.networked_velocity;
	velocity.z -= (gravity_scale * sv_gravity * cstypes::tick_interval) * 0.5f;
	const math::vector3 trace_start = trace_origin;
	math::vector3 trace_end{};
	trace_end.x = trace_origin.x + velocity.x * cstypes::tick_interval;
	trace_end.y = trace_origin.y + velocity.y * cstypes::tick_interval;
	trace_end.z = trace_origin.z + velocity.z * cstypes::tick_interval;
	trace_end.z -= 2.0f;
	const auto result =
		systems::g_tracing.trace_player_bbox(trace_start, trace_end, {mins, maxs}, filter, movement_services);
	if (result.fraction <= 0.0f || result.fraction >= 1.0f || result.normal.z < sv_standable_normal)
	{
		return std::nullopt;
	}
	return std::clamp(std::round(result.fraction * 64.0f) / 64.0f, 1.0f / 64.0f, 63.0f / 64.0f);
}

} // namespace
bool bhop::press_jump(systems::input::usercmd *cmd, float when)
{
	if (!cmd || !std::isfinite(when) || when < 0.f || when >= 1.f)
		return false;
	const auto base = cmd->csgo_user_cmd.mutable_base();
	if (!base || !subtick_steps::reserve(base, 2 + int(settings::g_combat.m_ragebot.enabled.value), when))
		return false;
	const auto grid = std::nearbyint(when * 64.0f) / 64.0f;
	for (int i = 0; i < base->subtick_moves_size(); ++i)
	{
		const auto input_when = base->mutable_subtick_moves(i)->when();
		if (std::nearbyint(input_when * 64.0f) / 64.0f == grid)
			when = std::max(when, input_when);
	}
	if (when >= 1.f)
		return false;
	const auto moves = base->mutable_subtick_moves();
	const auto original_count = moves->size();
	const auto release = systems::g_input.acquire_subtick_step(moves);
	const auto press = release ? systems::g_input.acquire_subtick_step(moves) : nullptr;
	if (!release || !press)
	{
		moves->m_current_size = original_count;
		return false;
	}
	release->set_when(when);
	release->set_button(cstypes::command_buttons::in_jump);
	release->set_pressed(false);
	press->set_when(when);
	press->set_button(cstypes::command_buttons::in_jump);
	press->set_pressed(true);
	subtick_steps::sort(base);
	this->m_jumped = true;
	this->m_jump_fraction = when;
	return true;
}
void bhop::before_prediction(systems::input::usercmd *cmd)
{
	this->m_wants_jump = cmd && (cmd->buttons.value & cstypes::command_buttons::in_jump);
	this->m_jumped = false;
	this->m_jump_fraction = this->m_next_jump_fraction = 0.f;
	if (!this->m_wants_jump || g_jumpbug.active_this_tick())
		return;
	const auto local = systems::g_local.get();
	if (!valid_movement(local))
	{
		this->m_wants_jump = false;
		return;
	}
	this->m_next_jump_fraction = jump_cooldown(local);
	const auto &state = systems::g_prediction.pre();
	if (!(state.flags & cstypes::entity_flags::on_ground) || !std::isfinite(this->m_next_jump_fraction) ||
		this->m_next_jump_fraction >= 1.f)
		return;
	const auto automatic = CONVAR("sv_autobunnyhopping");
	if ((automatic && automatic->get<bool>()) || !settings::g_movement.bhop.value)
	{
		// A fresh manual press and server autobhop also count as takeoff.
		this->m_jumped =
			(automatic && automatic->get<bool>()) ||
			(this->m_next_jump_fraction == 0.f && !(state.movement_buttons & cstypes::command_buttons::in_jump));
		this->m_jump_fraction = this->m_next_jump_fraction;
		return;
	}
	// Grounded input must get a fresh edge even when command prediction is
	// unavailable. A fractional cooldown is a takeoff within this command.
	this->press_jump(cmd, this->m_next_jump_fraction);
}
void bhop::on_create_move(systems::input::usercmd *cmd)
{
	if (!systems::g_prediction.command_active())
	{
		this->fallback_create_move(cmd);
		return;
	}
	if (!this->m_wants_jump || this->m_jumped || !settings::g_movement.bhop.value || g_jumpbug.active_this_tick())
		return;
	const auto automatic = CONVAR("sv_autobunnyhopping");
	if (automatic && automatic->get<bool>())
		return;
	const auto &state = systems::g_prediction.pre();
	const auto when =
		movement_prediction::jump_when(state.command_tick, state.ground_tick, state.ground_fraction, state.landed_tick,
									   state.landed_fraction, state.next_jump_fraction);
	if (when)
		this->press_jump(cmd, *when);
}
void bhop::fallback_create_move(systems::input::usercmd *cmd)
{
	if (!cmd || !this->m_wants_jump || this->m_jumped || !settings::g_movement.bhop.value)
	{
		return;
	}
	const auto automatic = CONVAR("sv_autobunnyhopping");
	if (automatic && automatic->get<bool>())
	{
		return;
	}
	if (!(cmd->buttons.value & cstypes::command_buttons::in_jump))
	{
		return;
	}
	if (features::movement::g_jumpbug.active_this_tick())
	{
		return;
	}
	const auto local = systems::g_local.get();
	if (!valid_movement(local))
	{
		return;
	}
	const auto &prestate = systems::g_prediction.pre();
	if (prestate.flags & cstypes::entity_flags::on_ground)
	{
		this->press_jump(cmd, this->m_next_jump_fraction);
		return;
	}
	const auto movement_services =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
	if (!movement_services)
	{
		return;
	}
	const auto holding_duck = (cmd->buttons.value & cstypes::command_buttons::in_duck) != 0;
	const auto landing = predict_landing_fraction(local.pawn, movement_services, prestate, holding_duck);
	if (!landing)
	{
		return;
	}
	const auto base = cmd->csgo_user_cmd.mutable_base();
	if (!base)
	{
		return;
	}
	this->press_jump(cmd, std::max(*landing, this->m_next_jump_fraction));
}
} // namespace features::movement
