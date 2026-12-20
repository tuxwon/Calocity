#include <algorithm>
#include <core/features/combat/command_angles.hpp>
#include <core/features/combat/double_tap.hpp>
#include <core/features/combat/nw_rage.hpp>
#include <core/features/combat/rage_policy.hpp>
#include <core/features/features.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/addresses/addresses.hpp>
#include <utilities/logging/logging.hpp>
#include <utilities/memory/memory.hpp>
#include <utilities/threadpool/threadpool.hpp>
#include <utilities/air_stop.hpp>
#include <core/features/combat/rage_prediction.hpp>
namespace features::combat
{
void rage::prepare_air_stop(systems::input::usercmd* cmd)
{
	const auto& ctx = g_shared.ctx();
	const auto local = systems::g_local.get();
	const auto& pre = systems::g_prediction.pre();
	this->m_air_stop = this->m_air_stop_requested && cmd && ctx.valid && local.is_alive && local.pawn &&
		settings::g_combat.m_ragebot.enabled.value &&
		settings::g_combat.m_ragebot.get_group(ctx.weapon_type).autostop.value &&
		ctx.item_def_idx == cstypes::item_definition_index::weapon_ssg_08 &&
		!(pre.flags & cstypes::entity_flags::on_ground) && g_shared.can_shoot(cmd, local.controller);
	this->m_air_stop_requested = false;
	if (this->m_air_stop) {
		const auto move_type = memory::read<std::uint8_t>(local.pawn + SCHEMA("C_BaseEntity", "m_nActualMoveType"_hash));
		if (move_type == cstypes::move_type::ladder || move_type == cstypes::move_type::noclip) this->m_air_stop = false;
	}
	if (this->m_air_stop) this->m_should_stop = true;
}
void rage::on_create_move(systems::input::usercmd *cmd)
{
	this->m_should_stop = this->m_air_stop;
	this->m_air_stop_requested = false;
	this->m_firing_this_tick = false;
	auto &ctx = g_shared.ctx();
	if (!ctx.valid || !settings::g_combat.m_ragebot.enabled.value || !settings::g_combat.m_ragebot.resolver.value)
		resolver::g_resolver.clear();
	const auto local = systems::g_local.get();
	this->update_penetration_crosshair(local);
	if (!ctx.valid)
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	if (!settings::g_combat.m_duckpeek.enabled.value)
	{
		this->m_release_duck_for_shot = false;
		this->m_duckpeek_reduck = false;
	}
	if (this->m_zeus_fired)
	{
		this->m_zeus_fired = false;
		if (settings::g_combat.m_zeusbot.drop_after && !systems::g_local.is_in_deathmatch())
		{
			memory::call<void>(PATTERN(patterns::engine_client_cmd), addresses::globals::source2engine_to_client, 0,
							   "drop", 0x7ffef001);
		}
		return;
	}
	const auto is_knife = ctx.weapon_type == cstypes::weapon_type::knife;
	const auto is_taser = ctx.weapon_type == cstypes::weapon_type::taser;
	if (!is_knife && !is_taser &&
		(ctx.weapon_type < cstypes::weapon_type::pistol || ctx.weapon_type > cstypes::weapon_type::lmg))
	{
		return;
	}
	if (!is_knife && !is_taser && !settings::g_combat.m_ragebot.enabled)
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	if (!is_knife && !is_taser && !rage_policy::selected_mask(settings::g_combat.m_ragebot.get_group(ctx.weapon_type)))
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	auto aim_ctx = this->build_context(local);
	if (is_knife)
	{
		if (!g_shared.can_shoot(cmd, local.controller))
		{
			return;
		}
		this->run_knife(cmd, aim_ctx, local);
	}
	else if (is_taser)
	{
		if (!g_shared.can_shoot(cmd, local.controller))
		{
			return;
		}
		this->run_taser(cmd, aim_ctx, local);
	}
	else if (ctx.item_def_idx == cstypes::item_definition_index::weapon_r8_revolver)
	{
		this->auto_revolver(cmd, aim_ctx, local);
	}
	else
	{
		this->m_revolver_cock_ticks = 0;
		this->run_gun(cmd, aim_ctx, local, g_shared.can_shoot(cmd, local.controller));
	}
}
void rage::on_render(xdraw::draw_list &draw_list)
{
	this->draw_penetration_crosshair(draw_list);
}
static std::pair<int, float> tick_add(int t, float f, int tick_delta, float frac_delta)
{
	f += frac_delta;
	auto carry = static_cast<int>(std::floor(f));
	f -= static_cast<float>(carry);
	return {t + tick_delta + carry, f};
}
rage::aim_context rage::build_context(const systems::local::snapshot &local) const
{
	auto &ctx = g_shared.ctx();
	aim_context out{};
	out.velocity = memory::read<math::vector3>(local.pawn + SCHEMA("C_BaseEntity", "m_vecAbsVelocity"_hash));
	if (!g_shared.query_accuracy(out.inaccuracy, out.spread))
		out.inaccuracy = std::numeric_limits<float>::quiet_NaN();
	g_shared.sh().snapshot(local.pawn, ctx.weapon_services);
	ctx.spread = out.spread;
	ctx.inaccuracy = out.inaccuracy;
	out.view_angles = systems::g_input.get_view_angles();
	out.on_ground = (memory::read<std::uint32_t>(local.pawn + SCHEMA("C_BaseEntity", "m_fFlags"_hash)) &
					 cstypes::entity_flags::on_ground) != 0;
	out.is_scoped = ctx.is_scoped;
	out.weapon_max_speed = ctx.weapon_max_speed;
	out.accurate_threshold = ctx.weapon_max_speed * 0.34f;
	return out;
}
shared::shoot_history::eye_candidates rage::get_eye_candidates() const
{
	auto eye_candidates = g_shared.sh().get_candidates();
	if (eye_candidates.count == 0)
	{
		eye_candidates.entries[0].position = g_shared.get_shoot_position();
		eye_candidates.entries[0].is_uninterpolated = true;
		eye_candidates.count = 1;
	}
	return eye_candidates;
}
bool rage::write_input_history_entry(systems::input::usercmd *cmd, int index, const math::vector3 &aim_angle,
									 const math::vector3 &aim_punch, const cstypes::tick_fraction &record_time,
									 const shared::shoot_history::eye_candidate &source_eye) const
{
	if (!cmd || index < 0 || index >= cmd->csgo_user_cmd.input_history_size() ||
		!cmd->csgo_user_cmd.m_input_history.m_rep)
		return false;
	const auto entry = cmd->csgo_user_cmd.mutable_input_history(index);
	if (!entry)
	{
		return false;
	}
	if (!command_angles::write(entry->mutable_view_angles(),
							   {aim_angle.x - aim_punch.x, aim_angle.y - aim_punch.y, aim_angle.z},
							   settings::g_combat.m_ragebot.no_spread.value))
		return false;
	// The saved bones describe this exact simulation time. Rounding every shot
	// up one tick displaces fast airborne targets on server rewind.
	entry->set_render_tick_count(record_time.tick);
	entry->set_render_tick_fraction(record_time.frac);
	if (!source_eye.is_uninterpolated)
	{
		const auto [stamp_tick, stamp_frac] = tick_add(source_eye.player_tick, source_eye.player_frac,
													   source_eye.lerp_ticks_int, source_eye.lerp_ticks_frac);
		entry->set_player_tick_count(stamp_tick);
		entry->set_player_tick_fraction(stamp_frac);
	}
	if (entry->has_sv_interp0())
	{
		const auto interp = entry->mutable_sv_interp0();
		interp->set_src_tick(-1);
		interp->set_dst_tick(-1);
		interp->set_frac(0.0f);
	}
	if (entry->has_sv_interp1())
	{
		const auto interp = entry->mutable_sv_interp1();
		interp->set_src_tick(-1);
		interp->set_dst_tick(-1);
		interp->set_frac(0.0f);
	}
	if (entry->has_cl_interp())
	{
		const auto interp = entry->mutable_cl_interp();
		interp->set_frac(0.0f);
	}
	return true;
}
std::optional<rage::stop_prediction> rage::predict_stop(const aim_context &ctx, const math::vector3 &current_eye,
														const systems::local::snapshot &local) const
{
	const auto &shared_ctx = g_shared.ctx();
	if (!ctx.on_ground || !local.pawn || !local.controller || !shared_ctx.weapon || !shared_ctx.weapon_vdata ||
		!std::isfinite(ctx.inaccuracy) || ctx.inaccuracy < 0) return std::nullopt;
	const auto velocity = memory::read<math::vector3>(local.pawn + SCHEMA("C_BaseEntity", "m_vecVelocity"_hash));
	const auto movement_services =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
	const auto scene = memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
	if (!movement_services || !scene || velocity.length_2d() <= ctx.accurate_threshold * .99f) return std::nullopt;
	const auto flags = memory::read<std::uint32_t>(local.pawn + SCHEMA("C_BaseEntity", "m_fFlags"_hash));
	if (flags & (cstypes::entity_flags::frozen | cstypes::entity_flags::water_jump | cstypes::entity_flags::in_water | cstypes::entity_flags::on_train))
		return std::nullopt;
	const auto move_type = memory::read<std::uint8_t>(local.pawn + SCHEMA("C_BaseEntity", "m_nActualMoveType"_hash));
	if (move_type == cstypes::move_type::ladder || move_type == cstypes::move_type::noclip) return std::nullopt;
	const auto friction = CONVAR("sv_friction"), stop_speed = CONVAR("sv_stopspeed"), accel = CONVAR("sv_accelerate"),
		recovery = CONVAR("sv_staminarecoveryrate"), weapon_accel = CONVAR("sv_accelerate_use_weapon_speed"), standable = CONVAR("sv_standable_normal");
	if (!friction || !stop_speed || !accel || !recovery || !weapon_accel || !standable) return std::nullopt;

	rage_prediction::state initial{};
	initial.origin = memory::read<math::vector3>(scene + SCHEMA("CGameSceneNode", "m_vecAbsOrigin"_hash));
	initial.velocity = velocity; initial.view_offset = current_eye - initial.origin; initial.flags = flags;
	initial.tick = systems::g_prediction.command_active() ? systems::g_prediction.predicted_tick() :
		memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	initial.stamina = memory::read<float>(movement_services + SCHEMA("CCSPlayer_MovementServices", "m_flStamina"_hash));
	initial.duck_amount = memory::read<float>(movement_services + SCHEMA("CCSPlayer_MovementServices", "m_flDuckAmount"_hash));
	rage_prediction::parameters params{};
	params.friction = friction->get<float>(); params.stop_speed = stop_speed->get<float>(); params.acceleration = accel->get<float>();
	params.max_speed = ctx.weapon_max_speed; params.stamina_recovery = recovery->get<float>();
	params.surface_friction = memory::read<float>(movement_services + SCHEMA("CPlayer_MovementServices_Humanoid", "m_flSurfaceFriction"_hash));
	params.walkable_normal = standable->get<float>(); params.scoped = ctx.is_scoped;
	params.walking = memory::read<bool>(local.pawn + SCHEMA("C_CSPlayerPawn", "m_bIsWalking"_hash));
	const auto movement_max = memory::read<float>(movement_services + SCHEMA("CPlayer_MovementServices", "m_flMaxspeed"_hash));
	const bool ducked = (flags & cstypes::entity_flags::ducking) != 0 ||
		memory::read<bool>(movement_services + SCHEMA("CCSPlayer_MovementServices", "m_bDucking"_hash));
	const auto weapon_ratio = (std::min)(1.f, ctx.weapon_max_speed / 250.f);
	auto acceleration_scale = weapon_accel->get<bool>() && !ducked && !ctx.is_scoped ? weapon_ratio : 1.f;
	if (ducked) acceleration_scale = (std::min)(.34f, acceleration_scale);
	params.acceleration_base = (std::max)(250.f, movement_max) * acceleration_scale;
	if (ctx.is_scoped && !ducked) params.acceleration_base *= .52f;
	params.scoped_max_speed = (std::max)(250.f, movement_max) * weapon_ratio * .52f;
	const auto raw_mode = memory::read<int>(shared_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_weaponMode"_hash));
	const auto mode = raw_mode >= 0 && raw_mode <= 1 ? raw_mode : 0;
	params.inaccuracy_stand = memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyStand"_hash) + mode * sizeof(float));
	params.inaccuracy_crouch = memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyCrouch"_hash) + mode * sizeof(float));
	params.inaccuracy_move = memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyMove"_hash) + mode * sizeof(float));
	const bool accuracy_crouched = (flags & cstypes::entity_flags::ducking) != 0;
	const auto base_recovery = memory::read<float>(shared_ctx.weapon_vdata +
		(accuracy_crouched ? SCHEMA("CCSWeaponBaseVData", "m_flRecoveryTimeCrouch"_hash) : SCHEMA("CCSWeaponBaseVData", "m_flRecoveryTimeStand"_hash)));
	const auto final_recovery = memory::read<float>(shared_ctx.weapon_vdata +
		(accuracy_crouched ? SCHEMA("CCSWeaponBaseVData", "m_flRecoveryTimeCrouchFinal"_hash) : SCHEMA("CCSWeaponBaseVData", "m_flRecoveryTimeStandFinal"_hash)));
	const auto transition_start = memory::read<int>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_nRecoveryTransitionStartBullet"_hash));
	const auto transition_end = memory::read<int>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_nRecoveryTransitionEndBullet"_hash));
	const auto recoil = memory::read<float>(shared_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_flRecoilIndex"_hash));
	if (!std::isfinite(recoil) || std::abs(recoil) > 100000) return std::nullopt;
	const auto blend = transition_end == transition_start ? (int(recoil) >= transition_end ? 1.f : 0.f) :
		std::clamp((float(int(recoil)) - float(transition_start)) / (float(transition_end) - float(transition_start)), 0.f, 1.f);
	params.recovery_time = final_recovery == -1.f ? memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flRecoveryTimeCrouch"_hash)) :
		base_recovery + (final_recovery - base_recovery) * blend;
	// Anchor the copied accuracy state to the refreshed current-command query.
	initial.accuracy_penalty = (std::max)(0.f, ctx.inaccuracy - rage_prediction::basic_accuracy(initial, params));
	const auto collision = local.pawn + SCHEMA("C_BaseModelEntity", "m_Collision"_hash);
	const auto mins = memory::read<math::vector3>(collision + SCHEMA("CCollisionProperty", "m_vecMins"_hash));
	const auto maxs = memory::read<math::vector3>(collision + SCHEMA("CCollisionProperty", "m_vecMaxs"_hash));
	if (!nw_rage::finite(mins) || !nw_rage::finite(maxs) || maxs.x <= mins.x || maxs.y <= mins.y || maxs.z <= mins.z)
		return std::nullopt;
	const auto filter = systems::g_tracing.make_player_movement_filter(local.pawn, systems::g_tracing.player_trace_mask(local.pawn));
	const auto predicted = rage_prediction::forecast(initial, params, [&](const math::vector3& start, const math::vector3& end) {
		const auto hit = systems::g_tracing.trace_player_bbox(start, end, {mins, maxs}, filter, movement_services);
		return rage_prediction::trace_result{hit.fraction, hit.end_pos, hit.normal, hit.all_solid};
	});
	if (!predicted) return std::nullopt;
	return stop_prediction{predicted->eye, predicted->inaccuracy, predicted->endpoint.velocity,
		{predicted->endpoint.tick, predicted->endpoint.fraction}, predicted->ticks};
}
std::vector<rage::candidate> rage::gather_candidates(const systems::local::snapshot &local, float max_distance_sq) const
{
	const auto &shared_ctx = g_shared.ctx();
	const auto players = systems::g_entities.get_by_type(systems::entities::type::player);
	std::vector<candidate> out;
	out.reserve(players.size());
	for (const auto &p : players)
	{
		if (!p.ptr || p.ptr == local.controller)
		{
			continue;
		}
		const auto pawn_handle = memory::read<std::uint32_t>(p.ptr + SCHEMA("CBasePlayerController", "m_hPawn"_hash));
		const auto pawn = systems::g_entities.lookup(pawn_handle);
		if (!pawn || pawn == local.pawn)
		{
			continue;
		}
		const auto team = memory::read<int>(pawn + SCHEMA("C_BaseEntity", "m_iTeamNum"_hash));
		if (!local.is_this_other_team(team))
		{
			continue;
		}
		const auto health = memory::read<int>(pawn + SCHEMA("C_BaseEntity", "m_iHealth"_hash));
		if (health <= 0)
		{
			continue;
		}
		if (memory::read<bool>(pawn + SCHEMA("C_CSPlayerPawn", "m_bGunGameImmunity"_hash)))
		{
			continue;
		}
		auto records = g_shared.lc().get_valid_records(pawn);
		if (records.empty())
		{
			continue;
		}
		if (max_distance_sq > 0.0f)
		{
			const auto local_scene_node =
				memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
			const auto origin =
				local_scene_node
					? memory::read<math::vector3>(local_scene_node + SCHEMA("CGameSceneNode", "m_vecAbsOrigin"_hash))
					: math::vector3{};
			const auto delta_front = records.front()->origin - origin;
			auto closest_sq =
				delta_front.x * delta_front.x + delta_front.y * delta_front.y + delta_front.z * delta_front.z;
			if (records.size() > 1)
			{
				const auto delta_back = records.back()->origin - origin;
				const auto back_sq =
					delta_back.x * delta_back.x + delta_back.y * delta_back.y + delta_back.z * delta_back.z;
				closest_sq = std::min(closest_sq, back_sq);
			}
			if (closest_sq > max_distance_sq)
			{
				continue;
			}
		}
		candidate c{};
		c.pawn = pawn;
		c.health = health;
		c.armor = memory::read<int>(pawn + SCHEMA("C_CSPlayerPawn", "m_ArmorValue"_hash));
		const auto pick_record_indices = [&records](std::array<int, k_max_scan_records> &out_indices) -> int
		{
			const auto count = records.size();
			auto picked{0};
			const auto add_index = [&](int idx)
			{
				if (picked >= k_max_scan_records)
				{
					return;
				}
				for (auto i = 0; i < picked; ++i)
				{
					if (out_indices[i] == idx)
					{
						return;
					}
				}
				out_indices[picked++] = idx;
			};
			add_index(0);
			if (count > 1)
			{
				add_index(static_cast<int>(count - 1));
			}
			return picked;
		};
		std::array<int, k_max_scan_records> record_indices{};
		const auto picked_count = pick_record_indices(record_indices);
		for (auto i = 0; i < picked_count; ++i)
		{
			c.records[i] = records[static_cast<std::size_t>(record_indices[i])];
		}
		c.record_count = picked_count;
		if (shared_ctx.weapon_type >= cstypes::weapon_type::pistol &&
			shared_ctx.weapon_type <= cstypes::weapon_type::lmg)
		{
			if (settings::g_combat.m_ragebot.resolver.value)
			{
				const auto spawn =
					memory::read<float>(pawn + SCHEMA("C_CSPlayerPawnBase", "m_flLastSpawnTimeIndex"_hash));
				const auto mode = settings::g_combat.m_ragebot.resolver_order.value == 0 ? 1u : 3u;
				const auto selection = resolver::g_resolver.bind(pawn, pawn_handle, spawn, std::uint8_t(mode));
				for (int i = 0; i < picked_count; ++i)
				{
					c.resolved_records[i] = c.records[i]->resolve_for_rage(selection);
					if (c.resolved_records[i])
						c.records[i] = c.resolved_records[i].get();
				}
			}
			const auto &config = settings::g_combat.m_ragebot.get_group(shared_ctx.weapon_type);
			c.min_damage = this->get_min_damage(config, health, config.min_damage_override.value);
		}
		out.push_back(c);
	}
	return out;
}
void rage::run_gun(systems::input::usercmd *cmd, const aim_context &ctx, const systems::local::snapshot &local,
				   bool allow_fire)
{
	if (!settings::g_combat.m_ragebot.enabled)
	{
		return;
	}
	auto &shared_ctx = g_shared.ctx();
	const auto &config = settings::g_combat.m_ragebot.get_group(shared_ctx.weapon_type);
	if (!rage_policy::selected_mask(config) || !std::isfinite(ctx.inaccuracy) || !std::isfinite(ctx.spread) ||
		ctx.inaccuracy < 0 || ctx.spread < 0)
		return;
	const auto autostop_enabled = config.autostop.value;
	auto candidates = this->gather_candidates(local);
	if (candidates.empty())
	{
		return;
	}
	auto eye_candidates = this->get_eye_candidates();
	const auto scan_from_eye_candidates = [&](const math::vector3 &eye_offset, float inaccuracy)
	{
		std::vector<scan_hit> hits_out;
		for (auto i = 0; i < eye_candidates.count; ++i)
		{
			const auto eye = eye_candidates.entries[i].position + eye_offset;
			auto hits = this->scan_players(eye, inaccuracy, ctx, candidates, local);
			auto found_direct{false};
			for (auto &hit : hits)
			{
				auto source_eye = eye_candidates.entries[i];
				source_eye.position = eye;
				hit.source_eye = source_eye;
				found_direct = found_direct || !hit.penetrated;
				hits_out.push_back(std::move(hit));
			}
			if (found_direct)
			{
				break;
			}
		}
		return hits_out;
	};
	if (settings::g_combat.m_ragebot.no_spread.value)
	{
		shared_ctx.inaccuracy = g_shared.get_inaccuracy(false);
		auto all_hits = scan_from_eye_candidates({}, shared_ctx.inaccuracy);
		if (all_hits.empty())
		{
			return;
		}
		const auto best = this->select_best(ctx, all_hits, shared_ctx.inaccuracy);
		if (!best.valid)
		{
			return;
		}
		if (!allow_fire)
		{
			return;
		}
		this->fire_gun(cmd, best, best.hit.source_eye.position, local);
		return;
	}
	const auto primary_eye = eye_candidates.entries[0].position;
	auto current_hits = scan_from_eye_candidates({}, ctx.inaccuracy);
	const auto best = this->select_best(ctx, current_hits, ctx.inaccuracy);
	this->m_air_stop_requested = air_stop::should_brake(autostop_enabled,
		shared_ctx.item_def_idx == cstypes::item_definition_index::weapon_ssg_08, ctx.on_ground,
		allow_fire,
		best.valid, best.valid && best.hitchance >= rage_policy::required_hitchance(config), ctx.velocity.length_2d());
	if (settings::g_combat.m_autos.scope.value && settings::g_combat.m_ragebot.enabled &&
		shared_ctx.weapon_type == cstypes::weapon_type::sniper && !shared_ctx.is_scoped && best.valid)
	{
		if (!(cmd->buttons.value & cstypes::command_buttons::in_second_attack)) {
			cmd->buttons.value |= cstypes::command_buttons::in_second_attack;
			cmd->buttons.value_changed |= cstypes::command_buttons::in_second_attack;
			cmd->buttons.value_scroll |= cstypes::command_buttons::in_second_attack;
		}
		return; // Wait for the scoped accuracy state before generating a primary shot.
	}
	const auto needed_hc = rage_policy::required_hitchance(config);
	const auto duckpeek_active = settings::g_combat.m_duckpeek.enabled.value && ctx.on_ground;
	const auto player_flags = memory::read<std::uint32_t>(local.pawn + SCHEMA("C_BaseEntity", "m_fFlags"_hash));
	const auto is_ducked = (player_flags & cstypes::entity_flags::ducking) != 0;
	const auto standing_inaccuracy = duckpeek_active ? this->get_standing_inaccuracy(local, ctx) : ctx.inaccuracy;
	const auto standing_hc =
		best.valid && duckpeek_active ? this->evaluate_hitchance(best.hit, ctx, standing_inaccuracy) : best.hitchance;
	const auto shot_viable = best.valid && standing_hc >= needed_hc;
	if (ctx.on_ground && autostop_enabled && !shot_viable && this->should_stop_movement(ctx, local))
	{
		const auto stop = this->predict_stop(ctx, primary_eye, local);
		if (stop)
		{
			const auto future_offset = stop->eye - primary_eye;
			auto planned_hits = scan_from_eye_candidates(future_offset, stop->inaccuracy);
			const auto planned = this->select_best(ctx, planned_hits, stop->inaccuracy);
			this->m_should_stop = planned.valid;
		}
		else
		{
			this->m_should_stop = best.valid;
		}
	}
	if (!best.valid)
	{
		return;
	}
	if (duckpeek_active && allow_fire)
	{
		this->m_release_duck_for_shot = shot_viable || this->m_duckpeek_reduck;
	}
	auto ready_to_fire = shot_viable && (!duckpeek_active || !is_ducked && this->m_release_duck_for_shot);
	if (ready_to_fire && allow_fire)
	{
		this->fire_gun(cmd, best, best.hit.source_eye.position, local);
		if (duckpeek_active)
		{
			this->m_duckpeek_reduck = true;
			this->m_release_duck_for_shot = false;
		}
	}
}
void rage::run_taser(systems::input::usercmd *cmd, const aim_context &ctx, const systems::local::snapshot &local)
{
	if (!settings::g_combat.m_zeusbot.enabled)
	{
		return;
	}
	auto candidates = this->gather_candidates(local);
	if (candidates.empty())
	{
		return;
	}
	auto eye_candidates = this->get_eye_candidates();
	std::vector<scan_hit> all_hits;
	for (auto i = 0; i < eye_candidates.count; ++i)
	{
		auto hits = this->scan_taser(eye_candidates.entries[i].position, ctx, candidates, local);
		for (auto &h : hits)
		{
			h.source_eye = eye_candidates.entries[i];
			all_hits.push_back(std::move(h));
		}
	}
	if (all_hits.empty())
	{
		return;
	}
	target best{};
	for (const auto &h : all_hits)
	{
		if (!best.valid || h.score > best.score)
		{
			best.hit = h;
			best.hitchance = 1.0f;
			best.score = h.score;
			best.valid = true;
		}
	}
	if (best.valid)
	{
		this->m_zeus_fired = true;
		this->fire_melee(cmd, best, local);
	}
}
void rage::run_knife(systems::input::usercmd *cmd, const aim_context &ctx, const systems::local::snapshot &local)
{
	if (!settings::g_combat.m_knifebot.enabled)
	{
		return;
	}
	const auto info = this->get_knife_info(local);
	if (!info.can_slash && !info.can_stab)
	{
		return;
	}
	constexpr auto max_knife_dist_sq = 150.0f * 150.0f;
	auto candidates = this->gather_candidates(local, max_knife_dist_sq);
	if (candidates.empty())
	{
		return;
	}
	auto eye_candidates = this->get_eye_candidates();
	std::vector<scan_hit> all_hits;
	for (auto i = 0; i < eye_candidates.count; ++i)
	{
		auto hits = this->scan_knife(eye_candidates.entries[i].position, ctx, info, candidates, local);
		for (auto &h : hits)
		{
			h.source_eye = eye_candidates.entries[i];
			all_hits.push_back(std::move(h));
		}
	}
	if (all_hits.empty())
	{
		return;
	}
	target best{};
	target best_backstab{};
	for (const auto &h : all_hits)
	{
		auto &dest = h.is_backstab ? best_backstab : best;
		if (!dest.valid || h.score > dest.score)
		{
			dest.hit = h;
			dest.hitchance = 1.0f;
			dest.score = h.score;
			dest.valid = true;
		}
	}
	auto &chosen = best_backstab.valid ? best_backstab : best;
	if (!chosen.valid)
	{
		return;
	}
	this->m_knife_attack = static_cast<std::uint8_t>(chosen.hit.attack_type);
	this->fire_melee(cmd, chosen, local);
}
void rage::auto_revolver(systems::input::usercmd *cmd, const aim_context &ctx, const systems::local::snapshot &local)
{
	if (!settings::g_combat.m_ragebot.enabled)
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	if (!g_shared.can_shoot(cmd, local.controller))
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	if (!settings::g_combat.m_autos.revolver.value)
	{
		this->m_revolver_cock_ticks = 0;
		return;
	}
	constexpr auto cock_ticks{13};
	if (this->m_revolver_cock_ticks >= cock_ticks)
	{
		cmd->buttons.value &= ~cstypes::command_buttons::in_attack;
		cmd->buttons.value_changed |= cstypes::command_buttons::in_attack;
		cmd->buttons.value_scroll &= ~cstypes::command_buttons::in_attack;
		cmd->csgo_user_cmd.set_attack1_start_history_index(-1);
		this->m_revolver_cock_ticks = 0;
		this->run_gun(cmd, ctx, local);
		return;
	}
	this->run_gun(cmd, ctx, local, false);
	cmd->buttons.value |= cstypes::command_buttons::in_attack;
	cmd->buttons.value_changed |= cstypes::command_buttons::in_attack;
	cmd->buttons.value_scroll |= cstypes::command_buttons::in_attack;
	const auto history_index = cmd->csgo_user_cmd.input_history_size() - 1;
	if (history_index >= 0)
	{
		cmd->csgo_user_cmd.set_attack1_start_history_index(history_index);
	}
	++this->m_revolver_cock_ticks;
}
std::vector<rage::scan_hit> rage::scan_players(const math::vector3 &eye, float inaccuracy, const aim_context &ctx,
											   std::vector<candidate> &candidates,
											   const systems::local::snapshot &local) const
{
	if (candidates.empty())
	{
		return {};
	}
	std::vector<std::vector<scan_hit>> per_candidate(candidates.size());
	threadpool::parallel_for(
		0, static_cast<int>(candidates.size()),
		[&](int begin, int end)
		{
			for (auto ci = begin; ci < end; ++ci)
			{
				auto &cand = candidates[ci];
				auto &candidate_hits = per_candidate[ci];
				candidate_hits.reserve(32);
				if (cand.record_count <= 0)
				{
					continue;
				}
				const auto game_scene_node =
					memory::read<std::uintptr_t>(cand.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
				const auto hitbox_set = systems::g_hitboxes.query(game_scene_node);
				if (!cand.records[0] || !cand.records[0]->valid)
				{
					continue;
				}
				auto hits = this->scan_player(eye, inaccuracy, ctx, cand, cand.records[0], hitbox_set, local);
				for (auto &h : hits)
				{
					candidate_hits.push_back(std::move(h));
				}
				for (auto ri = 1; ri < cand.record_count; ++ri)
				{
					if (!cand.records[ri] || !cand.records[ri]->valid)
					{
						continue;
					}
					auto hits = this->scan_player(eye, inaccuracy, ctx, cand, cand.records[ri], hitbox_set, local);
					for (auto &h : hits)
					{
						candidate_hits.push_back(std::move(h));
					}
				}
			}
		},
		1);
	std::vector<scan_hit> flat;
	auto total_hits{std::size_t{}};
	for (const auto &hits : per_candidate)
	{
		total_hits += hits.size();
	}
	flat.reserve(total_hits);
	for (auto &v : per_candidate)
	{
		flat.insert(flat.end(), std::make_move_iterator(v.begin()), std::make_move_iterator(v.end()));
	}
	return flat;
}
std::vector<rage::scan_hit> rage::scan_player(const math::vector3 &eye, float inaccuracy, const aim_context &ctx,
											  candidate &cand, shared::lagcomp::record *record,
											  const systems::hitboxes::set &hitbox_set,
											  const systems::local::snapshot &local) const
{
	const auto &shared_ctx = g_shared.ctx();
	const auto &config = settings::g_combat.m_ragebot.get_group(shared_ctx.weapon_type);
	const auto *skeleton = record->bones;
	std::array<int, 19> scan_order{};
	auto scan_count{0};
	for (const int index : rage_policy::scan_order)
		if (rage_policy::enabled(config, index)) scan_order[scan_count++] = index;
	if (!scan_count) return {};
	const auto pen_ctx = g_shared.pen().prepare_target(cand.pawn, record);
	const auto allowed_hitboxes = rage_policy::selected_mask(config);
	struct trace_point
	{
		math::vector3 position;
		int hitbox_index;
		int bone_index;
		systems::hitboxes::entry hitbox;
		bool is_center;
	};
	std::vector<trace_point> points;
	points.reserve(static_cast<std::size_t>(scan_count) * 12);
	for (auto idx = 0; idx < scan_count; ++idx)
	{
		const auto hitbox_index = scan_order[idx];
		const systems::hitboxes::entry *hb{nullptr};
		for (const auto &entry : hitbox_set)
		{
			if (entry.index == hitbox_index)
			{
				hb = &entry;
				break;
			}
		}
		if (!hb || hb->bone < 0 || hb->bone >= record->bone_count)
		{
			continue;
		}
		const auto &bone = skeleton[hb->bone];
		if (bone.position.length_sqr() < 1.0f)
		{
			continue;
		}
		const auto hitbox_center = (hb->mins + hb->maxs) * 0.5f;
		const auto center =
			bone.rotation.rotate_vector(hitbox_center * (std::abs(bone.scale) > 1e-6f ? std::abs(bone.scale) : 1.f)) +
			bone.position;
		trace_point cp{};
		cp.position = center;
		cp.hitbox_index = hitbox_index;
		cp.bone_index = hb->bone;
		cp.hitbox = *hb;
		cp.is_center = true;
		points.push_back(cp);
		if (config.pointscale > 0.0f)
		{
			const auto mps = this->generate_multipoints(*hb, center, bone.rotation, config.pointscale, eye, inaccuracy);
			for (const auto &mp : mps)
			{
				trace_point tp{};
				tp.position = mp;
				tp.hitbox_index = hitbox_index;
				tp.bone_index = hb->bone;
				tp.hitbox = *hb;
				tp.is_center = false;
				points.push_back(tp);
			}
		}
	}
	if (points.empty())
	{
		return {};
	}
	std::vector<scan_hit> results;
	results.reserve(static_cast<std::size_t>(scan_count) * 2);
	std::array<bool, 19> center_sufficient{};
	for (const auto &tp : points)
	{
		if (!tp.is_center && center_sufficient[tp.hitbox_index])
		{
			continue;
		}
		const auto aim = math::helpers::calculate_angle(eye, tp.position);
		const auto fov = math::helpers::angle_distance(ctx.view_angles, aim);
		if (fov > config.max_fov)
		{
			continue;
		}
		shared::penetration::result pen{};
		if (!g_shared.pen().run(eye, tp.position, pen_ctx, local.pawn, local.team, pen))
		{
			continue;
		}
		if (!rage_policy::eligible(config, pen.hitbox, pen.damage, cand.health) || pen.hitbox != tp.hitbox_index)
		{
			continue;
		}
		if (pen.hitgroup !=
			(tp.hitbox.hitgroup ? tp.hitbox.hitgroup : systems::g_hitboxes.hitgroup_from_hitbox(tp.hitbox_index)))
		{
			continue;
		}
		float center_chance = -1.f;
		if (tp.is_center && tp.hitbox_index >= 0 && tp.hitbox_index < static_cast<int>(center_sufficient.size()))
		{
			const float required = rage_policy::required_hitchance(config);
			if (!pen.penetrated || pen.damage >= float(cand.health))
			{
				const auto no_spread = settings::g_combat.m_ragebot.no_spread.value;
				center_chance = g_shared.calculate_hitchance(eye, aim, tp.hitbox, record->bones[tp.bone_index],
					no_spread ? 0.f : inaccuracy, no_spread ? 0.f : ctx.spread, 196, record, &hitbox_set, allowed_hitboxes);
				center_sufficient[tp.hitbox_index] = center_chance >= required;
			}
		}
		scan_hit h{};
		h.position = tp.position;
		h.aim_angle = aim;
		h.damage = pen.damage;
		h.fov = fov;
		h.hitbox_index = tp.hitbox_index;
		h.hitgroup = pen.hitgroup;
		h.bone_index = tp.bone_index;
		h.hitbox = tp.hitbox;
		h.is_center = tp.is_center;
		h.penetrated = pen.penetrated;
		h.pawn = cand.pawn;
		h.health = cand.health;
		h.record = record;
		h.cached_hitchance = center_chance;
		h.cached_inaccuracy = settings::g_combat.m_ragebot.no_spread.value ? 0.f : inaccuracy;
		h.cached_spread = settings::g_combat.m_ragebot.no_spread.value ? 0.f : ctx.spread;
		h.cached_hitbox_mask = allowed_hitboxes;
		results.push_back(h);
	}
	return results;
}
rage::target rage::select_best(const aim_context &aim_ctx, const std::vector<scan_hit> &hits,
							   float eval_inaccuracy) const
{
	const auto &config = settings::g_combat.m_ragebot.get_group(g_shared.ctx().weapon_type);
	const auto needed_hc = rage_policy::required_hitchance(config);
	auto hitgroup_priority = [](int hitbox_index) -> int
	{
		if (hitbox_index == 0)
		{
			return 4;
		}
		if (hitbox_index >= 1 && hitbox_index <= 6)
		{
			return 3;
		}
		if (hitbox_index >= 13 && hitbox_index <= 18)
		{
			return 2;
		}
		if (hitbox_index >= 7 && hitbox_index <= 12)
		{
			return 1;
		}
		return 0;
	};
	struct record_group
	{
		shared::lagcomp::record *record;
		std::vector<int> hit_indices;
	};
	std::vector<record_group> groups;
	groups.reserve(16);
	for (auto i = 0; i < static_cast<int>(hits.size()); ++i)
	{
		auto rec = hits[i].record;
		if (!rec || !rec->valid || !rage_policy::eligible(config, hits[i].hitbox_index, hits[i].damage, hits[i].health))
			continue;
		auto found{false};
		for (auto &g : groups)
		{
			if (g.record == rec)
			{
				g.hit_indices.push_back(i);
				found = true;
				break;
			}
		}
		if (!found)
		{
			record_group g{};
			g.record = rec;
			g.hit_indices.reserve(16);
			g.hit_indices.push_back(i);
			groups.push_back(std::move(g));
		}
	}
	constexpr auto top_k_per_record{8};
	auto cheap_score = [&](const scan_hit &h) -> float
	{
		const auto lethal_bonus = h.damage >= static_cast<float>(h.health) ? 150000.0f : 0.0f;
		const auto direct_bonus = !h.penetrated ? 10000.0f : 0.0f;
		const auto center_bonus = h.is_center ? 3000.0f : 0.0f;
		const auto newest_record_bonus = (h.record && h.record == hits[0].record) ? 5000.0f : 0.0f;
		return lethal_bonus + direct_bonus + center_bonus + newest_record_bonus + h.damage * 25.0f +
			   static_cast<float>(hitgroup_priority(h.hitbox_index)) * 15.0f - h.fov * 2.0f;
	};
	for (auto &group : groups)
	{
		if (static_cast<int>(group.hit_indices.size()) <= top_k_per_record)
		{
			continue;
		}
		// Retain a head center, a body center and an exposed edge before filling
		// by score. Many centers must not evict every usable edge point.
		std::array<int, 3> representatives{-1, -1, -1};
		for (int idx : group.hit_indices)
		{
			const auto &hit = hits[idx];
			const int category = !hit.is_center ? 2 : hit.hitbox_index == 0 ? 0 : 1;
			auto &best = representatives[category];
			if (best < 0 || cheap_score(hit) > cheap_score(hits[best]))
				best = idx;
		}
		std::sort(group.hit_indices.begin(), group.hit_indices.end(),
				  [&](int a, int b) { return cheap_score(hits[a]) > cheap_score(hits[b]); });
		std::vector<int> selected;
		selected.reserve(top_k_per_record);
		for (int idx : representatives)
			if (idx >= 0)
				selected.push_back(idx);
		for (int idx : group.hit_indices)
		{
			if (selected.size() == top_k_per_record)
				break;
			if (std::find(selected.begin(), selected.end(), idx) == selected.end())
				selected.push_back(idx);
		}
		group.hit_indices = std::move(selected);
	}
	struct evaluated_hit
	{
		int hit_index;
		float hitchance;
		float score;
	};
	std::vector<evaluated_hit> evaluated;
	evaluated.reserve(hits.size());
	auto chance_context = aim_ctx;
	const bool no_spread = settings::g_combat.m_ragebot.no_spread.value;
	if (no_spread) chance_context.spread = 0.f;
	for (auto &group : groups)
	{
		for (const auto idx : group.hit_indices)
		{
			const auto &h = hits[idx];
			if (h.bone_index < 0 || h.bone_index >= group.record->bone_count)
			{
				continue;
			}
			const auto hc = evaluate_hitchance(h, chance_context, no_spread ? 0.f : eval_inaccuracy);
			const auto hp = static_cast<float>(h.health);
			const auto can_kill = h.damage >= hp;
			auto score = 0.0f;
			if (can_kill)
			{
				score += 1200000.0f + hc * 10000.0f;
			}
			else
			{
				score += h.damage * hc * 100.0f + h.damage * 5.0f;
			}
			score += h.penetrated ? 0.0f : 250.0f;
			score += h.is_center ? 50.0f : 0.0f;
			score += static_cast<float>(hitgroup_priority(h.hitbox_index)) * 2.0f;
			score -= h.fov * 0.1f;
			evaluated.push_back(evaluated_hit{idx, hc, score});
		}
	}
	target best{};
	const auto quality = [](const scan_hit &h, float chance)
	{
		return nw_rage::quality{h.damage,	 chance,	   h.health, h.record ? h.record->tick : 0,
								h.is_center, h.penetrated, h.fov};
	};
	for (const auto &e : evaluated)
	{
		const auto &h = hits[e.hit_index];
		if (!std::isfinite(e.hitchance) || !std::isfinite(h.damage))
			continue;
		if (!best.valid || nw_rage::better(quality(h, e.hitchance), quality(best.hit, best.hitchance), needed_hc))
			best = {h, e.hitchance, e.score, true};
	}
	return best;
}
float rage::evaluate_hitchance(const scan_hit &hit, const aim_context &ctx, float inaccuracy) const
{
	if (!hit.record || !hit.record->valid || hit.bone_index < 0 || hit.bone_index >= hit.record->bone_count)
		return 0;
	const auto allowed = rage_policy::selected_mask(settings::g_combat.m_ragebot.get_group(g_shared.ctx().weapon_type));
	if (!rage_policy::enabled(settings::g_combat.m_ragebot.get_group(g_shared.ctx().weapon_type), hit.hitbox_index)) return 0;
	if (hit.cached_hitchance >= 0.f && hit.cached_inaccuracy == inaccuracy && hit.cached_spread == ctx.spread &&
		hit.cached_hitbox_mask == allowed)
		return hit.cached_hitchance;
	const auto set =
		hit.record->game_scene_node ? systems::g_hitboxes.query(hit.record->game_scene_node) : systems::hitboxes::set{};
	return g_shared.calculate_hitchance(hit.source_eye.position, hit.aim_angle, hit.hitbox,
										hit.record->bones[hit.bone_index], inaccuracy, ctx.spread, 196,
										set.count ? hit.record : nullptr, set.count ? &set : nullptr, allowed);
}
float rage::get_standing_inaccuracy(const systems::local::snapshot &local, const aim_context &ctx) const
{
	auto velocity = memory::read<math::vector3>(local.pawn + SCHEMA("C_BaseEntity", "m_vecVelocity"_hash));
	velocity.z = 0.0f;
	const auto speed = velocity.length_2d();
	if (speed > ctx.accurate_threshold)
	{
		return g_shared.get_inaccuracy_at_velocity(local.pawn, velocity);
	}
	const auto &shared_ctx = g_shared.ctx();
	if (!shared_ctx.weapon_vdata)
	{
		return ctx.inaccuracy;
	}
	const auto inaccuracy_stand =
		memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyStand"_hash));
	return std::max(inaccuracy_stand, g_shared.get_inaccuracy_at_velocity(local.pawn, velocity));
}
std::vector<rage::scan_hit> rage::scan_taser(const math::vector3 &eye, const aim_context &ctx,
											 std::vector<candidate> &candidates,
											 const systems::local::snapshot &local) const
{
	const auto &shared_ctx = g_shared.ctx();
	std::vector<scan_hit> results;
	for (auto &cand : candidates)
	{
		for (auto ri = 0; ri < cand.record_count; ++ri)
		{
			auto *record = cand.records[ri];
			const auto game_scene_node =
				memory::read<std::uintptr_t>(cand.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
			if (!game_scene_node)
			{
				continue;
			}
			const auto hitbox_set = systems::g_hitboxes.query(game_scene_node);
			if (hitbox_set.count <= 0)
			{
				continue;
			}
			record->apply();
			const auto *skeleton = record->bones;
			for (auto i = 0; i < hitbox_set.count; ++i)
			{
				const auto &hb = hitbox_set.entries[i];
				if (hb.bone < 0 || hb.bone >= 28)
				{
					continue;
				}
				const auto &bone = skeleton[hb.bone];
				if (bone.position.length_sqr() < 1.0f)
				{
					continue;
				}
				const auto center = bone.rotation.rotate_vector((hb.mins + hb.maxs) * 0.5f) + bone.position;
				const auto aim = math::helpers::calculate_angle(eye, center);
				const auto fov = math::helpers::angle_distance(ctx.view_angles, aim);
				if (fov > settings::g_combat.m_zeusbot.max_fov)
				{
					continue;
				}
				math::vector3 forward{};
				math::helpers::angle_vectors_left(aim, &forward);
				const auto trace = this->trace_taser_hit(eye, forward, shared_ctx.range * 0.85f, cand.pawn, local.pawn);
				if (trace.hit_entity != cand.pawn)
				{
					continue;
				}
				const auto dist = (center - eye).length();
				const auto range_fraction = dist / shared_ctx.range;
				scan_hit h{};
				h.position = center;
				h.aim_angle = aim;
				h.damage = 500.0f;
				h.score = (10000.0f - dist) * (range_fraction > 0.92f ? 0.8f : 1.0f);
				h.fov = fov;
				h.hitbox_index = hb.index;
				h.hitgroup = systems::g_hitboxes.hitgroup_from_hitbox(hb.index);
				h.bone_index = hb.bone;
				h.hitbox = hb;
				h.is_center = true;
				h.pawn = cand.pawn;
				h.health = cand.health;
				h.record = record;
				results.push_back(h);
			}
			record->restore();
		}
	}
	return results;
}
rage::knife_info rage::get_knife_info(const systems::local::snapshot &local) const
{
	const auto &shared_ctx = g_shared.ctx();
	const auto tick_base = memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	const auto next_primary =
		memory::read<int>(shared_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextPrimaryAttackTick"_hash));
	const auto next_secondary =
		memory::read<int>(shared_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextSecondaryAttackTick"_hash));
	const auto last_shot_time =
		memory::read<float>(shared_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_fLastShotTime"_hash));
	const auto cur_time = static_cast<float>(tick_base) * cstypes::tick_interval;
	return knife_info{.can_slash = tick_base >= next_primary,
					  .can_stab = tick_base >= next_secondary,
					  .charged = (cur_time - last_shot_time) > 0.4f,
					  .armor_ratio = memory::read<float>(shared_ctx.weapon_vdata +
														 SCHEMA("CCSWeaponBaseVData", "m_flArmorRatio"_hash))};
}
std::vector<rage::scan_hit> rage::scan_knife(const math::vector3 &eye, const aim_context &ctx, const knife_info &info,
											 std::vector<candidate> &candidates,
											 const systems::local::snapshot &local) const
{
	constexpr auto stab_range{50.0f};
	constexpr auto slash_range{66.0f};
	std::vector<scan_hit> results;
	for (auto &cand : candidates)
	{
		const auto eye_angles =
			memory::read<math::vector3>(cand.pawn + SCHEMA("C_CSPlayerPawn", "m_angEyeAngles"_hash));
		const auto hp = static_cast<float>(cand.health);
		const auto frontal_slash_dmg =
			this->get_knife_damage(info.charged ? 40.0f : 25.0f, cand.armor, info.armor_ratio);
		const auto frontal_stab_dmg = this->get_knife_damage(65.0f, cand.armor, info.armor_ratio);
		const auto frontal_can_kill =
			(info.can_slash && frontal_slash_dmg >= hp) || (info.can_stab && frontal_stab_dmg >= hp);
		for (auto ri = 0; ri < cand.record_count; ++ri)
		{
			auto *record = cand.records[ri];
			const auto game_scene_node =
				memory::read<std::uintptr_t>(cand.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
			if (!game_scene_node)
			{
				continue;
			}
			const auto hitbox_set = systems::g_hitboxes.query(game_scene_node);
			if (hitbox_set.count <= 0)
			{
				continue;
			}
			record->apply();
			const auto *skeleton = record->bones;
			auto backstab{false};
			{
				const auto local_scene_node =
					memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
				const auto local_origin = local_scene_node
											  ? memory::read<math::vector3>(
													local_scene_node + SCHEMA("CGameSceneNode", "m_vecAbsOrigin"_hash))
											  : math::vector3{};
				const auto delta = record->origin - local_origin;
				const auto dist_2d = std::sqrtf(delta.x * delta.x + delta.y * delta.y);
				if (dist_2d > 0.001f)
				{
					const auto dir_x = delta.x / dist_2d;
					const auto dir_y = delta.y / dist_2d;
					math::vector3 body_forward{};
					math::helpers::angle_vectors_left(record->rotation, &body_forward);
					math::vector3 eye_forward{};
					math::helpers::angle_vectors_left(eye_angles, &eye_forward);
					backstab = (dir_x * body_forward.x + dir_y * body_forward.y) > 0.475f ||
							   (dir_x * eye_forward.x + dir_y * eye_forward.y) > 0.475f;
				}
			}
			const auto wait_for_backstab = backstab && !frontal_can_kill;
			for (auto i = 0; i < hitbox_set.count; ++i)
			{
				const auto &hb = hitbox_set.entries[i];
				if (hb.bone < 0 || hb.bone >= 28)
				{
					continue;
				}
				const auto &bone = skeleton[hb.bone];
				if (bone.position.length_sqr() < 1.0f)
				{
					continue;
				}
				const auto center = bone.rotation.rotate_vector((hb.mins + hb.maxs) * 0.5f) + bone.position;
				const auto dist = (center - eye).length();
				const auto max_reach = info.can_slash ? slash_range : stab_range;
				if (dist > max_reach)
				{
					continue;
				}
				const auto aim = math::helpers::calculate_angle(eye, center);
				const auto fov = math::helpers::angle_distance(ctx.view_angles, aim);
				if (fov > settings::g_combat.m_knifebot.max_fov)
				{
					continue;
				}
				math::vector3 forward{};
				math::helpers::angle_vectors_left(aim, &forward);
				for (const auto try_stab : {true, false})
				{
					if (try_stab && !info.can_stab)
					{
						continue;
					}
					if (!try_stab && !info.can_slash)
					{
						continue;
					}
					const auto reach = try_stab ? stab_range : slash_range;
					if (dist > reach)
					{
						continue;
					}
					const auto raw_dmg =
						try_stab ? (backstab ? 180.0f : 65.0f) : (backstab ? 90.0f : (info.charged ? 40.0f : 25.0f));
					const auto damage = this->get_knife_damage(raw_dmg, cand.armor, info.armor_ratio);
					const auto can_kill = damage >= hp;
					if (wait_for_backstab && !can_kill)
					{
						continue;
					}
					const auto trace = this->trace_knife_hit(eye, forward, reach, cand.pawn, local.pawn);
					if (trace.hit_entity != cand.pawn)
					{
						continue;
					}
					const auto reach_margin = 1.0f - (dist / reach);
					scan_hit h{};
					h.position = center;
					h.aim_angle = aim;
					h.damage = damage;
					h.score = can_kill ? (10000.0f + damage * reach_margin) : (damage * 100.0f * reach_margin);
					h.fov = fov;
					h.hitbox_index = hb.index;
					h.hitgroup = systems::g_hitboxes.hitgroup_from_hitbox(hb.index);
					h.bone_index = hb.bone;
					h.hitbox = hb;
					h.is_center = true;
					h.is_backstab = backstab;
					h.attack_type = try_stab ? 1 : 0;
					h.pawn = cand.pawn;
					h.health = cand.health;
					h.record = record;
					results.push_back(h);
					break;
				}
			}
			record->restore();
		}
	}
	return results;
}
void rage::fire_gun(systems::input::usercmd *cmd, const target &tgt, const math::vector3 &shoot_eye,
					const systems::local::snapshot &local)
{
	if (!cmd || !settings::g_combat.m_ragebot.enabled.value || cmd->csgo_user_cmd.input_history_size() <= 0 ||
		!tgt.hit.record || !tgt.hit.record->valid)
		return;
	const auto &shared_ctx = g_shared.ctx();
	const auto &config = settings::g_combat.m_ragebot.get_group(shared_ctx.weapon_type);
	if (!tgt.valid || !rage_policy::eligible(config, tgt.hit.hitbox_index, tgt.hit.damage, tgt.hit.health) ||
		!std::isfinite(tgt.hitchance) || tgt.hitchance < rage_policy::required_hitchance(config))
		return;
	this->m_firing_this_tick = true;
	const auto base = cmd->csgo_user_cmd.mutable_base();
	const auto tick_base = memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	const auto aim_punch = g_shared.get_aim_punch(local.pawn);
	auto aim_angle = settings::g_combat.m_ragebot.no_spread.value
						 ? math::helpers::calculate_angle(shoot_eye, tgt.hit.position)
						 : tgt.hit.aim_angle;
	if (settings::g_combat.m_ragebot.no_spread.value)
	{
		auto stamp_tick = tick_base;
		auto stamp_frac{0.0f};
		if (!tgt.hit.source_eye.is_uninterpolated)
		{
			std::tie(stamp_tick, stamp_frac) =
				tick_add(tgt.hit.source_eye.player_tick, tgt.hit.source_eye.player_frac,
						 tgt.hit.source_eye.lerp_ticks_int, tgt.hit.source_eye.lerp_ticks_frac);
		}
		const auto corrected = g_shared.find_spread_correction(aim_angle, stamp_tick);
		if (corrected.x == 0.0f && corrected.y == 0.0f && corrected.z == 0.0f)
		{
			this->m_firing_this_tick = false;
			return;
		}
		aim_angle = corrected;
	}
	const auto record_time =
		cstypes::tick_fraction::from_value(tgt.hit.record->simulation_time / cstypes::tick_interval);
	const auto shot_history_index = cmd->csgo_user_cmd.input_history_size() - 1;
	if (!write_input_history_entry(cmd, shot_history_index, aim_angle, aim_punch, record_time, tgt.hit.source_eye))
	{
		m_firing_this_tick = false;
		return;
	}
	g_shared.last_shoot_tick() = tick_base;
	g_double_tap.note_shot(cmd->command_number);
	resolver::shot_context resolver_shot{};
	if (tgt.hit.record->resolver_selection && tgt.hit.bone_index >= 0 &&
		tgt.hit.bone_index < tgt.hit.record->bone_count)
		resolver_shot = {tgt.hit.record->resolver_selection, tgt.hit.hitbox, tgt.hit.record->bones[tgt.hit.bone_index]};
	shot_tracking::geometry shot_geometry{};
	if (tgt.hit.bone_index >= 0 && tgt.hit.bone_index < tgt.hit.record->bone_count)
		shot_geometry = {tgt.hit.hitbox, tgt.hit.record->bones[tgt.hit.bone_index], true};
	features::misc::g_impacts.on_boom(tgt.hit.pawn, tgt.hit.hitgroup, tgt.hit.damage, tgt.hitchance,
		shared_ctx.inaccuracy, shared_ctx.spread, tgt.hit.aim_angle, shoot_eye,
		tgt.hit.record->tick, g_shared.lc().get_skeleton(*tgt.hit.record), resolver_shot, shot_geometry, cmd->command_number);
	bool has_attack_press{};
	if (base)
	{
		const auto subtick_moves = base->mutable_subtick_moves();
		if (subtick_moves)
		{
			for (auto i = 0; i < base->subtick_moves_size(); ++i)
			{
				const auto step = base->mutable_subtick_moves(i);
				if (step && step->m_has_bits.test(0x1u) && step->m_has_bits.test(0x2u) &&
					(step->button() & cstypes::command_buttons::in_attack) && step->pressed())
				{
					has_attack_press = true;
					break;
				}
			}
		}
	}
	if (!has_attack_press)
	{
		cmd->buttons.value |= cstypes::command_buttons::in_attack;
		cmd->buttons.value_changed |= cstypes::command_buttons::in_attack;
		cmd->buttons.value_scroll |= cstypes::command_buttons::in_attack;
	}
	cmd->csgo_user_cmd.set_attack1_start_history_index(shot_history_index);
	const auto punched_aim = math::vector3{aim_angle.x - aim_punch.x, aim_angle.y - aim_punch.y, 0.0f};
	const auto silent = settings::g_combat.m_ragebot.silent.value;
	// Air movement was already predicted in this base frame. History carries
	// the shot direction; visible aim still updates the camera below.
	command_angles::write_shot_base(
		base, punched_aim, silent || this->m_air_stop || (settings::g_combat.m_antiaim.hide_shots.value && g_misc.antiaim().is_active()),
		shot_history_index >= 0);
	if (!silent)
	{
		systems::g_input.set_view_angles(punched_aim);
	}
}
void rage::fire_melee(systems::input::usercmd *cmd, const target &tgt, const systems::local::snapshot &local)
{
	this->m_firing_this_tick = true;
	const auto base = cmd->csgo_user_cmd.mutable_base();
	const auto tick_base = memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	g_shared.last_shoot_tick() = tick_base;
	g_double_tap.note_shot(cmd->command_number);
	const auto record_time =
		cstypes::tick_fraction::from_value(tgt.hit.record->simulation_time / cstypes::tick_interval);
	const auto history_index = cmd->csgo_user_cmd.input_history_size() - 1;
	const auto has_shot_history =
		history_index >= 0 &&
		this->write_input_history_entry(cmd, history_index, tgt.hit.aim_angle, {}, record_time, tgt.hit.source_eye);
	const auto is_secondary = tgt.hit.attack_type == 1;
	const auto attack_button =
		is_secondary ? cstypes::command_buttons::in_second_attack : cstypes::command_buttons::in_attack;
	cmd->buttons.value |= attack_button;
	cmd->buttons.value_changed |= attack_button;
	cmd->buttons.value_scroll |= attack_button;
	if (has_shot_history)
	{
		if (is_secondary)
		{
			cmd->csgo_user_cmd.set_attack2_start_history_index(history_index);
		}
		else
		{
			cmd->csgo_user_cmd.set_attack1_start_history_index(history_index);
		}
	}
	command_angles::write_shot_base(base, tgt.hit.aim_angle, settings::g_combat.m_ragebot.silent.value,
									has_shot_history);
	if (!settings::g_combat.m_ragebot.silent.value)
		systems::g_input.set_view_angles(tgt.hit.aim_angle);
}
std::vector<math::vector3> rage::generate_multipoints(const systems::hitboxes::entry &hitbox,
													  const math::vector3 &center, const math::quaternion &bone_rot,
													  float pointscale, const math::vector3 &shoot_pos,
													  float inaccuracy) const
{
	std::vector<math::vector3> out;
	auto scale = std::clamp(pointscale / 100.0f, 0.0f, 1.0f);
	if (scale <= 0.01f)
	{
		return out;
	}
	const auto hb_mid = (hitbox.mins + hitbox.maxs) * 0.5f;
	const auto capsule_a = center + bone_rot.rotate_vector(hitbox.mins - hb_mid);
	const auto capsule_b = center + bone_rot.rotate_vector(hitbox.maxs - hb_mid);
	const auto &config = settings::g_combat.m_ragebot.get_group(g_shared.ctx().weapon_type);
	if (config.dynamic_pointscale.value && hitbox.radius > 0.001f)
	{
		const auto cone = std::max(inaccuracy + g_shared.ctx().spread, 0.0f);
		const auto cone_radius = std::tanf(cone) * (center - shoot_pos).length();
		const auto automatic_scale = std::clamp(0.9f - cone_radius / hitbox.radius, 0.0f, 1.0f);
		scale = std::min(scale, automatic_scale);
		if (scale <= 0.01f)
		{
			return out;
		}
	}
	const auto shoot_dir = (center - shoot_pos).normalized();
	const auto ang = math::helpers::vector_to_angle(shoot_dir);
	math::vector3 left{}, up{};
	math::helpers::angle_vectors_left(ang, nullptr, &left, &up);
	const auto right = math::vector3{-left.x, -left.y, -left.z};
	const auto surface_point = [&](const math::vector3 &direction) -> math::vector3
	{
		const auto dir = direction.normalized();
		if (hitbox.radius > 0.001f)
		{
			const auto reach = (capsule_b - capsule_a).length() + hitbox.radius * 2.0f + 1.0f;
			const auto origin = center + dir * reach;
			const auto delta = dir * (reach * -2.0f);
			auto fraction{1.0f};
			if (g_shared.ray_vs_capsule(origin, delta, capsule_a, capsule_b, hitbox.radius, fraction))
			{
				return origin + delta * fraction;
			}
		}
		else
		{
			auto inverse = bone_rot;
			inverse.x = -inverse.x;
			inverse.y = -inverse.y;
			inverse.z = -inverse.z;
			const auto local_dir = inverse.rotate_vector(dir);
			const auto extents = (hitbox.maxs - hitbox.mins) * 0.5f;
			auto distance = 8192.0f;
			if (std::fabs(local_dir.x) > 1.0e-6f)
				distance = std::min(distance, std::fabs(extents.x / local_dir.x));
			if (std::fabs(local_dir.y) > 1.0e-6f)
				distance = std::min(distance, std::fabs(extents.y / local_dir.y));
			if (std::fabs(local_dir.z) > 1.0e-6f)
				distance = std::min(distance, std::fabs(extents.z / local_dir.z));
			if (distance < 8192.0f)
			{
				return center + dir * distance;
			}
		}
		return center;
	};
	const auto scaled_surface = [&](const math::vector3 &direction)
	{
		const auto surface = surface_point(direction);
		return center + (surface - center) * scale;
	};
	switch (hitbox.index)
	{
	case 0:
	{
		out.reserve(4);
		out.push_back(scaled_surface(right));
		out.push_back(scaled_surface(-right));
		out.push_back(scaled_surface(up));
		out.push_back(scaled_surface(-up));
		break;
	}
	case 2:
	case 3:
	{
		out.reserve(2);
		out.push_back(scaled_surface(right));
		out.push_back(scaled_surface(-right));
		break;
	}
	case 4:
	case 5:
	case 6:
	{
		out.reserve(3);
		out.push_back(scaled_surface(right));
		out.push_back(scaled_surface(-right));
		if (hitbox.index == 6)
		{
			out.push_back(scaled_surface(up));
		}
		break;
	}
	case 7:
	case 8:
	case 9:
	case 10:
	case 11:
	case 12:
	{
		out.reserve(2);
		out.push_back(capsule_a);
		out.push_back(capsule_b);
		break;
	}
	case 13:
	case 14:
	case 15:
	case 16:
	case 17:
	case 18:
	{
		out.reserve(1);
		out.push_back(capsule_b);
		break;
	}
	default:
	{
		out.reserve(2);
		out.push_back(scaled_surface(right));
		out.push_back(scaled_surface(-right));
		break;
	}
	}
	return out;
}
bool rage::should_stop_movement(const aim_context &ctx, const systems::local::snapshot &local) const
{
	const auto &shared_ctx = g_shared.ctx();
	const auto velocity = memory::read<math::vector3>(local.pawn + SCHEMA("C_BaseEntity", "m_vecVelocity"_hash));
	if (shared_ctx.weapon_type == cstypes::weapon_type::sniper && !ctx.is_scoped)
	{
		return false;
	}
	if (ctx.on_ground)
	{
		const auto speed_2d = velocity.length_2d();
		if (speed_2d <= 0.1f)
		{
			return false;
		}
		const auto inaccuracy_move =
			memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyMove"_hash));
		const auto inaccuracy_stand =
			memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyStand"_hash));
		return speed_2d * inaccuracy_move > inaccuracy_stand;
	}
	if (shared_ctx.weapon_type != cstypes::weapon_type::sniper)
	{
		return false;
	}
	if (velocity.z > 140.0f)
	{
		return false;
	}
	const auto sv_gravity = CONVAR("sv_gravity")->get<float>();
	const auto sv_friction = CONVAR("sv_friction")->get<float>();
	const auto sv_stopspeed = CONVAR("sv_stopspeed")->get<float>();
	const auto inac_jump_initial =
		memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyJumpInitial"_hash));
	const auto inac_jump_apex =
		memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyJumpApex"_hash));
	const auto shootable_threshold = inac_jump_apex + 0.001f;
	const auto early_threshold = inac_jump_initial * 0.55f + inac_jump_apex * 0.45f;
	const auto air_inaccuracy = g_shared.get_air_inaccuracy(velocity.z, inac_jump_initial, inac_jump_apex);
	if (air_inaccuracy <= shootable_threshold || air_inaccuracy <= early_threshold)
	{
		return true;
	}
	auto sim_vz = velocity.z;
	auto ticks_to_shootable{0};
	for (auto i = 1; i <= 32; ++i)
	{
		sim_vz -= sv_gravity * cstypes::tick_interval;
		if (g_shared.get_air_inaccuracy(sim_vz, inac_jump_initial, inac_jump_apex) <= shootable_threshold)
		{
			ticks_to_shootable = i;
			break;
		}
	}
	if (ticks_to_shootable == 0)
	{
		return false;
	}
	const auto speed_2d = velocity.length_2d();
	const auto max_speed =
		memory::read<float>(shared_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flMaxSpeed"_hash));
	const auto accurate_threshold = max_speed * 0.34f;
	if (speed_2d <= accurate_threshold)
	{
		return true;
	}
	auto sim_speed = speed_2d;
	auto ticks_to_stop{32};
	for (auto i = 1; i <= 32; ++i)
	{
		const auto drop = std::fmaxf(sim_speed, sv_stopspeed) * sv_friction * cstypes::tick_interval;
		sim_speed -= drop;
		if (sim_speed <= accurate_threshold)
		{
			ticks_to_stop = i;
			break;
		}
	}
	return ticks_to_shootable <= ticks_to_stop + 2;
}
float rage::get_min_damage(const settings::combat::ragebot::weapon_group &config, int target_health,
						   bool override_active) const
{
	return rage_policy::minimum_damage(config, target_health, override_active);
}
float rage::get_knife_damage(float raw, int armor, float armor_ratio) const
{
	if (armor <= 0)
	{
		return raw;
	}
	const auto ratio = armor_ratio * 0.5f;
	auto damage_to_health = raw * ratio;
	const auto damage_to_armor = (raw - damage_to_health) * 0.5f;
	if (damage_to_armor > static_cast<float>(armor))
	{
		damage_to_health = raw - static_cast<float>(armor) * 2.0f;
	}
	return std::max(0.0f, std::floorf(damage_to_health));
}
systems::tracing::result rage::trace_taser_hit(const math::vector3 &origin, const math::vector3 &forward, float range,
											   std::uintptr_t target_pawn, std::uintptr_t local_pawn) const
{
	const auto end = origin + forward * range;
	const int filter_extras[]{0, 15};
	for (const auto extra : filter_extras)
	{
		const auto filter = extra == 0 ? systems::g_tracing.make_filter(local_pawn, 0x001c1003, 4)
									   : systems::g_tracing.make_filter(local_pawn, 0x001c1003, 4, 15);
		auto result = systems::g_tracing.trace(origin, end, filter);
		if ((result.fraction < 1.0f || result.all_solid) && result.hit_entity == target_pawn)
		{
			return result;
		}
		for (auto radius = 2.0f; radius <= 4.0f; radius += 2.0f)
		{
			const auto sweep_end = end - forward * radius;
			result = systems::g_tracing.trace_sphere(origin, sweep_end, radius, filter);
			if ((result.fraction < 1.0f || result.all_solid) && result.hit_entity == target_pawn)
			{
				return result;
			}
		}
	}
	systems::tracing::result miss{};
	miss.fraction = 1.0f;
	miss.hit_entity = 0;
	return miss;
}
systems::tracing::result rage::trace_knife_hit(const math::vector3 &origin, const math::vector3 &forward, float reach,
											   std::uintptr_t target_pawn, std::uintptr_t local_pawn) const
{
	const auto end = origin + forward * reach;
	const auto knife_filter = systems::g_tracing.make_filter(local_pawn, 0x0c3001, 4);
	auto result = systems::g_tracing.trace(origin, end, knife_filter);
	if ((result.fraction < 1.0f || result.all_solid) && result.hit_entity == target_pawn)
	{
		return result;
	}
	const auto weapon_filter = systems::g_tracing.make_filter(local_pawn, 0x0c3001, 4, 15);
	result = systems::g_tracing.trace(origin, end, weapon_filter);
	if ((result.fraction < 1.0f || result.all_solid) && result.hit_entity == target_pawn)
	{
		return result;
	}
	for (auto radius = 14.0f; radius > 0.0f; radius -= 3.0f)
	{
		const auto sweep_end = end - forward * radius;
		result = systems::g_tracing.trace_sphere(origin, sweep_end, radius, weapon_filter);
		if ((result.fraction < 1.0f || result.all_solid) && result.hit_entity == target_pawn)
		{
			return result;
		}
	}
	result.fraction = 1.0f;
	result.hit_entity = 0;
	return result;
}
void rage::update_penetration_crosshair(const systems::local::snapshot &local)
{
	const auto &cfg = settings::g_combat.m_penetration_crosshair;
	const auto &ctx = g_shared.ctx();
	if (!cfg.enabled.value || !ctx.valid || !local.is_alive || local.team < 2 || !local.pawn || !ctx.weapon ||
		ctx.weapon_type < cstypes::weapon_type::pistol || ctx.weapon_type > cstypes::weapon_type::lmg)
	{
		this->m_penetration_crosshair_state.store(penetration_crosshair_state::unavailable, std::memory_order_relaxed);
		return;
	}
	const auto eye_pos = g_shared.get_eye_position(local.pawn);
	auto view_angles = systems::g_input.get_view_angles();
	const auto aim_punch = g_shared.get_aim_punch(local.pawn);
	view_angles.x += aim_punch.x;
	view_angles.y += aim_punch.y;
	math::vector3 forward{};
	math::helpers::angle_vectors_left(view_angles, &forward);
	auto pen_damage{0.0f};
	const auto can_pen = g_shared.pen().can(eye_pos, forward, pen_damage, local);
	this->m_penetration_crosshair_state.store(can_pen ? penetration_crosshair_state::penetrable
													  : penetration_crosshair_state::blocked,
											  std::memory_order_relaxed);
}
void rage::draw_penetration_crosshair(xdraw::draw_list &draw_list) const
{
	const auto &cfg = settings::g_combat.m_penetration_crosshair;
	if (!cfg.enabled.value)
	{
		return;
	}
	const auto state = this->m_penetration_crosshair_state.load(std::memory_order_relaxed);
	const auto local = systems::g_local.get();
	if (state == penetration_crosshair_state::unavailable || !local.is_alive || systems::g_local.is_in_cinematic())
	{
		return;
	}
	const auto can_pen = state == penetration_crosshair_state::penetrable;
	const auto &fill = can_pen ? cfg.can_penetrate_fill : cfg.blocked_fill;
	const auto &outline = can_pen ? cfg.can_penetrate_outline : cfg.blocked_outline;
	const auto [screen_w, screen_h] = xdraw::viewport_size();
	const auto cx = std::floorf(static_cast<float>(screen_w) * 0.5f);
	const auto cy = std::floorf(static_cast<float>(screen_h) * 0.5f);
	constexpr auto half_size{3.0f};
	constexpr auto outline_size{1.0f};
	if (cfg.glow)
	{
		auto &glow = xdraw::get_glow();
		const auto glow_a = static_cast<std::uint8_t>(static_cast<float>(outline.value.a) * cfg.glow_strength);
		const auto glow_col = xdraw::color{outline.value.r, outline.value.g, outline.value.b, glow_a};
		glow.rect_filled(cx - half_size - outline_size, cy - half_size - outline_size,
						 (half_size + outline_size) * 2.0f, (half_size + outline_size) * 2.0f, glow_col);
	}
	draw_list.rect_filled(cx - half_size - outline_size, cy - half_size - outline_size,
						  (half_size + outline_size) * 2.0f, (half_size + outline_size) * 2.0f, outline);
	draw_list.rect_filled(cx - half_size, cy - half_size, half_size * 2.0f, half_size * 2.0f, fill);
}
} // namespace features::combat
