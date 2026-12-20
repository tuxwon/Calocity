#include <algorithm>
#include <core/features/combat/double_tap.hpp>
#include <core/features/combat/nw_rage.hpp>
#include <core/features/features.hpp>
#include <core/systems/systems.hpp>
#include <signatures/game_addresses.hpp>
#include <utilities/addresses/addresses.hpp>
#include <utilities/logging/logging.hpp>
#include <utilities/memory/memory.hpp>
#include <utilities/weapon_timing.hpp>
namespace features::combat
{
namespace detail
{
// The inline native vectors may grow while collecting wall contacts.
struct trace_scope
{
	systems::tracing::trace_data data{};
	trace_scope()
	{
		data.unknown2 = 0;
		data.array_pointer = &data.elements;
		data.hit_array_pointer = &data.hit_elements;
	}
	~trace_scope()
	{
		const bool segments = data.array_pointer != &data.elements && (unsigned(data.unknown4) & 0xc0000000u) == 0;
		const bool contacts =
			data.hit_array_pointer != &data.hit_elements && (unsigned(data.hit_flags) & 0xc0000000u) == 0;
		if (!segments && !contacts)
			return;
		static const auto exported = memory::get_module_export_with_base(addresses::modules::tier0, "g_pMemAlloc");
		const auto allocator = exported ? memory::read<std::uintptr_t>(exported) : 0;
		if (!allocator)
			return;
		if (segments && data.array_pointer)
			memory::call_vfunc<void>(allocator, 3, data.array_pointer);
		if (contacts && data.hit_array_pointer)
			memory::call_vfunc<void>(allocator, 3, data.hit_array_pointer);
	}
};
} // namespace detail
void shared::penetration::prepare(std::uintptr_t weapon_vdata, std::uintptr_t weapon)
{
	if (!weapon_vdata || !weapon)
	{
		return;
	}
	this->m_weapon_data = weapon_data{
		.damage = static_cast<float>(memory::read<int>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_nDamage"_hash))),
		.penetration = memory::read<float>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flPenetration"_hash)),
		.range_modifier = memory::read<float>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flRangeModifier"_hash)),
		.range = memory::read<float>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flRange"_hash)),
		.armor_ratio = memory::read<float>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flArmorRatio"_hash)),
		.headshot_multiplier =
			memory::read<float>(weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flHeadshotMultiplier"_hash))};
}
shared::penetration::run_context shared::penetration::prepare_target(std::uintptr_t target_pawn,
																	 lagcomp::record *record) const
{
	run_context ctx{};
	ctx.target_pawn = target_pawn;
	ctx.record = record;
	if (record && record->game_scene_node)
	{
		ctx.hitboxes = systems::g_hitboxes.query(record->game_scene_node);
	}
	ctx.target_armor = memory::read<int>(target_pawn + SCHEMA("C_CSPlayerPawn", "m_ArmorValue"_hash));
	ctx.target_team = memory::read<int>(target_pawn + SCHEMA("C_BaseEntity", "m_iTeamNum"_hash));
	if (ctx.target_armor > 0)
	{
		const auto services =
			memory::read<std::uintptr_t>(target_pawn + SCHEMA("C_BasePlayerPawn", "m_pItemServices"_hash));
		if (services)
		{
			ctx.has_helmet = memory::read<bool>(services + SCHEMA("CCSPlayer_ItemServices", "m_bHasHelmet"_hash));
		}
	}
	ctx.scales = {.ct_head = CONVAR("mp_damage_scale_ct_head")->get<float>(),
				  .t_head = CONVAR("mp_damage_scale_t_head")->get<float>(),
				  .ct_body = CONVAR("mp_damage_scale_ct_body")->get<float>(),
				  .t_body = CONVAR("mp_damage_scale_t_body")->get<float>()};
	ctx.armor_ratio = this->m_weapon_data.armor_ratio;
	ctx.headshot_multiplier = this->m_weapon_data.headshot_multiplier;
	return ctx;
}
bool shared::penetration::run(const math::vector3 &start, const math::vector3 &end, const run_context &ctx,
							  std::uintptr_t local_pawn, int local_team, result &out) const
{
	out = {};
	const auto delta = end - start;
	const float range = m_weapon_data.range;
	if (!ctx.target_pawn || !nw_rage::finite(start) || !nw_rage::finite(end) || !std::isfinite(range) || range <= 0 ||
		delta.length_sqr() < 1e-8f || delta.length_sqr() > range * range)
		return false;
	const auto ray = delta.normalized() * range;
	int geometric_hit = -1;
	float nearest = 1;
	if (ctx.record)
		for (const auto &hb : ctx.hitboxes)
		{
			if (hb.bone < 0 || hb.bone >= ctx.record->bone_count)
				continue;
			float fraction = 1;
			if (nw_rage::intersect(hb, ctx.record->bones[hb.bone], start, ray, fraction) && fraction < nearest)
			{
				nearest = fraction;
				geometric_hit = hb.index;
			}
		}
	if (geometric_hit < 0)
		return false;
	auto filter = systems::g_tracing.make_filter(local_pawn, 0x1c300b, 3, 15);
	filter.v6 |= 2;
	detail::trace_scope storage;
	auto *trace = &storage.data;
	g_shared.m_current_autowall_record = ctx.record;
	g_shared.m_autowalling = true;
	systems::g_tracing.setup_trace(trace, start, ray, filter, 4, true);
	g_shared.m_autowalling = false;
	g_shared.m_current_autowall_record = nullptr;
	memory::call<void>(PATTERN(patterns::trace_bullet), trace, m_weapon_data.damage, m_weapon_data.penetration,
					   m_weapon_data.range_modifier, 4, local_team, std::uintptr_t(0));
	if (trace->num_hits <= 0 || trace->num_hits > 4096 || trace->unknown1 <= 0 || trace->unknown1 > 4096 ||
		!trace->hit_array_pointer || !trace->array_pointer || trace->num_hits > trace->hit_capacity ||
		trace->unknown1 > trace->unknown3)
		return false;
	bool penetrated = false;
	const auto *info = static_cast<const nw_rage::trace_info *>(trace->hit_array_pointer);
	const auto surfaces = reinterpret_cast<std::uintptr_t>(trace->array_pointer);
	for (int i = 0; i < trace->num_hits; ++i)
	{
		if (!std::isfinite(info[i].damage) || info[i].damage <= 0)
			break;
		if (info[i].penetration())
		{
			penetrated = true;
			continue;
		}
		const unsigned index = info[i].contact();
		if (index >= unsigned(trace->unknown1))
			return false;
		const auto surface = surfaces + sizeof(systems::tracing::trace_array_element) * index;
		const auto handle = memory::read<std::uint32_t>(surface + 0x2c);
		if (systems::g_entities.lookup(handle) != ctx.target_pawn)
			continue;
		if (memory::read<std::uint8_t>(surface + 0x33) != 1)
			continue;
		const auto descriptor = memory::read<std::uintptr_t>(surface + 0x10);
		const auto group = descriptor ? memory::safe_read<std::uint8_t>(descriptor + 0x38).value_or(0) : 0;
		int actual = geometric_hit;
		for (const auto &hb : ctx.hitboxes)
			if (hb.descriptor && hb.descriptor == descriptor)
			{
				actual = hb.index;
				break;
			}
		out.hitbox = actual;
		out.hitgroup = group >= 1 && group <= 8 ? int(group) : systems::g_hitboxes.hitgroup_from_hitbox(actual);
		out.damage = info[i].damage;
		out.penetrated = penetrated;
		scale_damage(out.hitgroup, ctx.target_armor, ctx.has_helmet, ctx.target_team, ctx.armor_ratio,
					 ctx.headshot_multiplier, ctx.scales, out.damage);
		return std::isfinite(out.damage) && out.damage > 0;
	}
	return false;
}
bool shared::penetration::can(const math::vector3 &start, const math::vector3 &direction, float &out_damage,
							  const systems::local::snapshot &local) const
{
	out_damage = 0;
	if (m_weapon_data.damage <= 0 || m_weapon_data.penetration <= 0 || !nw_rage::finite(start) ||
		!nw_rage::finite(direction))
		return false;
	detail::trace_scope storage;
	auto *trace = &storage.data;
	auto filter = systems::g_tracing.make_filter(local.pawn, 0x1c300b, 3, 15);
	filter.v6 |= 2;
	systems::g_tracing.setup_trace(trace, start, direction * m_weapon_data.range, filter, 4, true);
	memory::call<void>(PATTERN(patterns::trace_bullet), trace, m_weapon_data.damage, m_weapon_data.penetration,
					   m_weapon_data.range_modifier, 4, local.team, std::uintptr_t(0));
	if (trace->num_hits <= 0 || trace->num_hits > 4096 || trace->num_hits > trace->hit_capacity ||
		!trace->hit_array_pointer)
		return false;
	const auto *hits = static_cast<const nw_rage::trace_info *>(trace->hit_array_pointer);
	for (int i = 0; i < trace->num_hits; ++i)
	{
		if (!std::isfinite(hits[i].damage) || hits[i].damage <= 0)
			return false;
		if (hits[i].penetration())
		{
			out_damage = hits[i].damage;
			return true;
		}
	}
	return false;
}
void shared::penetration::scale_damage(int hitgroup, int armor, bool has_helmet, int team, float armor_ratio,
									   float headshot_multiplier, const damage_scales &scales, float &damage) const
{
	const auto is_ct = (team == 3);
	const auto head_scale = is_ct ? scales.ct_head : scales.t_head;
	const auto body_scale = is_ct ? scales.ct_body : scales.t_body;
	switch (hitgroup)
	{
	case 1:
		damage *= headshot_multiplier * head_scale;
		break;
	case 2:
	case 4:
	case 5:
	case 8:
		damage *= body_scale;
		break;
	case 3:
		damage *= 1.25f * body_scale;
		break;
	case 6:
	case 7:
		damage *= 0.75f * body_scale;
		break;
	default:
		break;
	}
	const auto is_head = (hitgroup == 1);
	const auto is_armored = (hitgroup >= 1 && hitgroup <= 5) || (hitgroup == 8);
	if (armor <= 0 || !is_armored || (is_head && !has_helmet))
	{
		damage = std::floor(damage);
		return;
	}
	constexpr auto armor_bonus{0.5f};
	const auto armor_ratio_scaled = armor_ratio * 0.5f;
	auto damage_to_health = damage * armor_ratio_scaled;
	auto damage_to_armor = (damage - damage_to_health) * armor_bonus;
	if (damage_to_armor > static_cast<float>(armor))
	{
		damage_to_health = damage - (static_cast<float>(armor) / armor_bonus);
	}
	damage = std::floor(damage_to_health);
}
bool shared::lagcomp::record::setup(std::uintptr_t pawn)
{
	this->pawn = pawn;
	this->game_scene_node = memory::read<std::uintptr_t>(pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
	if (!this->game_scene_node)
	{
		return false;
	}
	this->bone_cache =
		memory::read<std::uintptr_t>(this->game_scene_node + SCHEMA("CSkeletonInstance", "m_modelState"_hash) + 0x80);
	if (!this->bone_cache)
	{
		return false;
	}
	this->bone_count = memory::read<int>(this->game_scene_node + 0x1d4);
	if (this->bone_count <= 0)
	{
		return false;
	}
	this->bone_count = (std::min)(this->bone_count, 128);
	const auto abs_origin =
		memory::read<math::vector3>(this->game_scene_node + SCHEMA("CGameSceneNode", "m_vecAbsOrigin"_hash));
	const auto abs_rotation =
		memory::read<math::vector3>(this->game_scene_node + SCHEMA("CGameSceneNode", "m_angAbsRotation"_hash));
	if (!std::isfinite(abs_origin.x) || !std::isfinite(abs_origin.y) || !std::isfinite(abs_origin.z))
	{
		return false;
	}
	this->origin = abs_origin;
	this->rotation = abs_rotation;
	this->observed_yaw = memory::read<math::vector3>(pawn + SCHEMA("C_CSPlayerPawn", "m_angEyeAngles"_hash)).y;
	this->simulation_time = memory::read<float>(pawn + SCHEMA("C_BaseEntity", "m_flSimulationTime"_hash));
	const auto global_vars = memory::read<std::uintptr_t>(addresses::globals::global_vars);
	if (!global_vars)
	{
		return false;
	}
	const auto backup_current_time = memory::read<float>(global_vars + 0x30);
	const auto backup_tick_count = memory::read<int>(global_vars + 0x44);
	memory::write<float>(global_vars + 0x30, this->simulation_time);
	memory::write<int>(global_vars + 0x44, cstypes::time_to_ticks(this->simulation_time));
	memory::call<void>(PATTERN(patterns::game_scene_node_set_mesh_group), this->game_scene_node, 0xfffff);
	memory::call<void>(PATTERN(patterns::game_scene_node_set_skeleton), this->game_scene_node, 0x100);
	memory::write<int>(global_vars + 0x44, backup_tick_count);
	memory::write<float>(global_vars + 0x30, backup_current_time);
	this->bone_cache =
		memory::read<std::uintptr_t>(this->game_scene_node + SCHEMA("CSkeletonInstance", "m_modelState"_hash) + 0x80);
	if (!this->bone_cache)
	{
		return false;
	}
	std::memcpy(this->bones, reinterpret_cast<void *>(this->bone_cache),
				sizeof(systems::bones::data) * this->bone_count);
	this->tick = cstypes::time_to_ticks(this->simulation_time);
	this->valid = true;
	return true;
}
bool shared::lagcomp::record::is_valid() const
{
	if (!this->valid)
	{
		return false;
	}
	const auto local_pawn = systems::g_local.get().pawn;
	const auto net_channel = memory::call<std::uintptr_t>(PATTERN(patterns::get_net_channel), 0, 0);
	const auto global_vars = memory::read<std::uintptr_t>(addresses::globals::global_vars);
	if (!local_pawn || !net_channel || !global_vars)
	{
		return false;
	}
	const auto max_unlag = []
	{
		const auto server_limit = CONVAR("sv_maxunlag")->get<float>();
		const auto player_limit = CONVAR("sv_maxunlag_player")->get<float>();
		return player_limit > 0.0f ? (std::min)(server_limit, player_limit) : server_limit;
	}();
	const auto current_time = memory::read<float>(global_vars + 0x30);
	const auto latency = memory::call_vfunc<float>(net_channel, 10, 0);
	if (!std::isfinite(max_unlag) || !std::isfinite(current_time) || !std::isfinite(latency))
	{
		return false;
	}
	const auto budget = max_unlag - (std::max)(latency, 0.0f);
	return budget > 0.0f && this->simulation_time >= current_time - budget;
}
void shared::lagcomp::record::apply()
{
	if (!this->valid || this->is_applied || !this->game_scene_node)
	{
		return;
	}
	this->bone_cache =
		memory::read<std::uintptr_t>(this->game_scene_node + SCHEMA("CSkeletonInstance", "m_modelState"_hash) + 0x80);
	if (!this->bone_cache)
	{
		return;
	}
	const auto size = sizeof(systems::bones::data) * this->bone_count;
	std::memcpy(this->bones_backup, reinterpret_cast<void *>(this->bone_cache), size);
	std::memcpy(reinterpret_cast<void *>(this->bone_cache), this->bones, size);
	this->is_applied = true;
}
void shared::lagcomp::record::restore()
{
	if (!this->valid || !this->is_applied || !this->bone_cache)
	{
		return;
	}
	const auto size = sizeof(systems::bones::data) * this->bone_count;
	std::memcpy(reinterpret_cast<void *>(this->bone_cache), this->bones_backup, size);
	this->is_applied = false;
}
void shared::lagcomp::run()
{
	std::unique_lock records_lock(this->m_records_mtx);
	const auto local = systems::g_local.get();
	if (!local.is_alive)
	{
		this->m_records.clear();
		resolver::g_resolver.clear();
		return;
	}
	std::unordered_set<std::uintptr_t> active{};
	for (const auto &p : systems::g_entities.get_by_type(systems::entities::type::player))
	{
		if (!p.ptr || p.ptr == local.controller)
		{
			continue;
		}
		if (!memory::read<bool>(p.ptr + SCHEMA("CCSPlayerController", "m_bPawnIsAlive"_hash)))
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
		active.insert(pawn);
	}
	std::erase_if(this->m_records, [&](const auto &pair) { return !active.contains(pair.first); });
	resolver::g_resolver.retain(active);
	struct pending_record
	{
		std::uintptr_t pawn{};
		int simulation_tick{};
	};
	std::vector<pending_record> pending;
	pending.reserve(active.size());
	for (const auto &pawn : active)
	{
		const auto health = memory::read<int>(pawn + SCHEMA("C_BaseEntity", "m_iHealth"_hash));
		if (health <= 0)
		{
			this->m_records.erase(pawn);
			resolver::g_resolver.forget(pawn);
			continue;
		}
		auto &records = this->m_records[pawn];
		const auto simulation_time = memory::read<float>(pawn + SCHEMA("C_BaseEntity", "m_flSimulationTime"_hash));
		const auto simulation_tick = cstypes::time_to_ticks(simulation_time);
		if (records.empty() || simulation_tick > records.front().tick)
		{
			pending.push_back({pawn, simulation_tick});
		}
		while (!records.empty() && !records.back().is_valid())
		{
			records.pop_back();
		}
	}
	if (pending.empty())
	{
		return;
	}
	for (auto &p : pending)
	{
		record rec{};
		if (rec.setup(p.pawn))
		{
			this->m_records[p.pawn].emplace_front(std::move(rec));
		}
	}
	for (auto &[pawn, records] : this->m_records)
	{
		for (auto &rec : records)
		{
			rec.was_valid = rec.is_valid();
		}
	}
}
std::vector<shared::lagcomp::record *> shared::lagcomp::get_valid_records(std::uintptr_t pawn)
{
	std::shared_lock records_lock(this->m_records_mtx);
	std::vector<record *> result;
	auto it = this->m_records.find(pawn);
	if (it == this->m_records.end())
	{
		return result;
	}
	result.reserve(it->second.size());
	for (auto &rec : it->second)
	{
		if (rec.is_valid())
		{
			result.push_back(&rec);
		}
	}
	if (result.empty())
	{
		return result;
	}
	const auto max_ticks = std::clamp(settings::g_combat.m_lagcomp.max_backtrack_ticks.value, 1,
									  static_cast<int>(rage::k_max_lagcomp_records));
	const auto newest_tick = result.front()->tick;
	result.erase(std::remove_if(result.begin(), result.end(), [newest_tick, max_ticks](const record *rec)
								{ return (newest_tick - rec->tick) > max_ticks; }),
				 result.end());
	return result;
}
std::array<systems::bones::data, 27> shared::lagcomp::get_skeleton(const record &record) const
{
	std::array<systems::bones::data, 27> skeleton;
	if (record.valid)
	{
		for (auto i = 0; i < 27; ++i)
		{
			skeleton[i] = record.bones[i];
		}
	}
	return skeleton;
}
void shared::shoot_history::snapshot(std::uintptr_t local_pawn, std::uintptr_t weapon_services)
{
	this->m_count = 0;
	if (!weapon_services)
		return;
	const auto local = systems::g_local.get();
	if (!local.controller)
		return;
	m_client_tick = systems::g_prediction.command_active()
						? systems::g_prediction.predicted_tick()
						: memory::read<int>(local.controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash)) + 1;
	m_client_tick_frac = 0;

	{
		const auto lerp_seconds = memory::call<float>(PATTERN(patterns::get_interp_amount), local_pawn);
		if (!std::isfinite(lerp_seconds) || lerp_seconds < 0 || lerp_seconds > 1)
			return;
		const auto lerp_ticks_f = lerp_seconds * 64.0f;
		const auto rounded = std::round(lerp_ticks_f);
		if (std::fabs(lerp_ticks_f - rounded) < 1e-4f)
		{
			this->m_lerp_ticks_int = static_cast<int>(rounded);
			this->m_lerp_ticks_frac = 0.0f;
		}
		else
		{
			this->m_lerp_ticks_int = static_cast<int>(std::floor(lerp_ticks_f));
			this->m_lerp_ticks_frac = lerp_ticks_f - static_cast<float>(this->m_lerp_ticks_int);
		}
	}
	const auto tail = memory::read<int>(weapon_services + 872);
	const auto count = memory::read<int>(weapon_services + 876);
	if (count <= 0 || count > 32 || tail < 0 || tail >= 32)
	{
		return;
	}
	for (auto i = 0; i < count; ++i)
	{
		const auto idx = (tail + i) % 32;
		const auto off = weapon_services + 232 + 20ull * idx;
		auto &e = this->m_entries[i];
		e.tick = memory::read<int>(off + 0x00);
		e.fraction = memory::read<float>(off + 0x04);
		e.position.x = memory::read<float>(off + 0x08);
		e.position.y = memory::read<float>(off + 0x0C);
		e.position.z = memory::read<float>(off + 0x10);
	}
	this->m_count = count;
}
shared::shoot_history::eye_candidates shared::shoot_history::get_candidates() const
{
	eye_candidates out{};
	if (m_count < 2 || m_count > 32 || m_client_tick < 0)
		return out;
	const double lerp = m_lerp_ticks_int + double(m_lerp_ticks_frac);
	if (!std::isfinite(lerp) || lerp < 0 || lerp > 64)
		return out;
	for (int i = 0; i < m_count; ++i)
	{
		const auto &e = m_entries[i];
		if (e.tick < 0 || !std::isfinite(e.fraction) || e.fraction < 0 || e.fraction >= 1 ||
			!nw_rage::finite(e.position))
			return out;
		if (i && e.tick + double(e.fraction) <= m_entries[i - 1].tick + double(m_entries[i - 1].fraction))
			return out;
	}
	const auto &first = m_entries[0];
	const auto &last = m_entries[m_count - 1];
	const double lower = (std::max)(first.tick + double(first.fraction) + lerp, double(m_client_tick) - 4.);
	const double upper = (std::min)(double(m_client_tick), last.tick + double(last.fraction) + lerp -
															   2. * std::numeric_limits<float>::epsilon());
	if (lower > upper)
		return out;
	const double time = upper - lerp;
	for (int i = 0; i + 1 < m_count; ++i)
	{
		const double a = m_entries[i].tick + double(m_entries[i].fraction),
					 b = m_entries[i + 1].tick + double(m_entries[i + 1].fraction);
		if (time < a || time > b)
			continue;
		auto &e = out.entries[0];
		e.position =
			m_entries[i].position + (m_entries[i + 1].position - m_entries[i].position) * float((time - a) / (b - a));
		e.player_tick = int(std::floor(time));
		e.player_frac = float(time - e.player_tick);
		e.lerp_ticks_int = m_lerp_ticks_int;
		e.lerp_ticks_frac = m_lerp_ticks_frac;
		out.count = 1;
		break;
	}
	return out;
}
void shared::update()
{
	this->m_ctx = {};
	const auto local = systems::g_local.get();
	if (!local.pawn)
	{
		return;
	}
	const auto global_vars = memory::read<std::uintptr_t>(addresses::globals::global_vars);
	const auto movement_services =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
	if (!global_vars || !movement_services)
	{
		return;
	}
	this->m_ctx.current_tick = memory::read<int>(global_vars + 0x44);
	this->m_ctx.current_time = memory::read<float>(global_vars + 0x30);
	this->m_ctx.is_scoped = memory::read<bool>(local.pawn + SCHEMA("C_CSPlayerPawn", "m_bIsScoped"_hash));
	this->m_ctx.ticks_since_land =
		this->m_ctx.current_tick -
		memory::read<int>(movement_services + SCHEMA("CCSPlayer_MovementServices", "m_ModernJump"_hash) +
						  SCHEMA("CCSPlayerModernJump", "m_nLastLandedTick"_hash));
	this->m_ctx.weapon_services =
		memory::read<std::uintptr_t>(local.pawn + SCHEMA("C_BasePlayerPawn", "m_pWeaponServices"_hash));
	if (!this->m_ctx.weapon_services)
	{
		return;
	}
	const auto weapon_handle = memory::read<std::uint32_t>(this->m_ctx.weapon_services +
														   SCHEMA("CPlayer_WeaponServices", "m_hActiveWeapon"_hash));
	if (!weapon_handle)
	{
		return;
	}
	this->m_ctx.weapon = systems::g_entities.lookup(weapon_handle);
	if (!this->m_ctx.weapon)
	{
		return;
	}
	this->m_ctx.weapon_vdata =
		memory::read<std::uintptr_t>(this->m_ctx.weapon + SCHEMA("C_BaseEntity", "m_nSubclassID"_hash) + 0x8);
	if (!this->m_ctx.weapon_vdata)
	{
		return;
	}
	this->m_ctx.range = memory::read<float>(this->m_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flRange"_hash));
	this->m_ctx.weapon_type =
		memory::read<std::uint32_t>(this->m_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_WeaponType"_hash));
	this->m_ctx.item_def_idx = memory::read<std::uint16_t>(
		this->m_ctx.weapon + SCHEMA("C_EconEntity", "m_AttributeManager"_hash) +
		SCHEMA("C_AttributeContainer", "m_Item"_hash) + SCHEMA("C_EconItemView", "m_iItemDefinitionIndex"_hash));
	this->m_ctx.num_bullets =
		memory::read<int>(this->m_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_nNumBullets"_hash));
	this->m_ctx.recoil_index =
		memory::read<float>(this->m_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_flRecoilIndex"_hash));
	this->m_ctx.weapon_max_speed =
		memory::read<float>(this->m_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flMaxSpeed"_hash));
	this->m_ctx.is_jump_scouting = (systems::g_prediction.pre().flags & cstypes::entity_flags::on_ground) == 0 &&
								   this->m_ctx.item_def_idx == cstypes::item_definition_index::weapon_ssg_08 &&
								   this->m_ctx.is_scoped;
	this->m_ctx.valid = true;
	this->m_pen.prepare(this->m_ctx.weapon_vdata, this->m_ctx.weapon);
}
void shared::invalidate_if_needed()
{
	const auto local = systems::g_local.get();
	if (!local.is_alive || !local.pawn || !local.controller)
	{
		this->m_ctx = {};
		this->m_last_shoot_tick = 0;
	}
}
std::uint32_t shared::get_spread_seed(const math::vector3 &angles, int tick) const
{
	return memory::call<std::uint32_t>(PATTERN(patterns::get_tick_view_angles), nullptr, &angles, tick);
}
math::vector2 shared::calculate_spread(int seed, float accuracy, float spread, float recoil_index, int item_def_idx,
									   int num_bullets) const
{
	// CalcSpread writes one x/y entry for every pellet, including shotgun patterns.
	if (num_bullets <= 0 || num_bullets > 32)
		return {};
	std::array<float, 32> x{}, y{};
	memory::call<void>(PATTERN(patterns::weapon_calculate_spread), static_cast<std::uint16_t>(item_def_idx),
					   num_bullets, 0, static_cast<std::uint32_t>(seed) + 1u, accuracy, spread, recoil_index, x.data(),
					   y.data());
	return {x[0], y[0]};
}
math::vector3 shared::get_aim_punch(std::uintptr_t local_pawn) const
{
	math::vector3 out{};
	memory::call<void>(PATTERN(patterns::get_aim_punch),
					   memory::read<std::uintptr_t>(local_pawn + SCHEMA("C_CSPlayerPawn", "m_pAimPunchServices"_hash)),
					   &out, 0u);
	return out;
}
float shared::calculate_hitchance(const math::vector3 &eye, const math::vector3 &angles,
								  const systems::hitboxes::entry &hitbox, const systems::bones::data &bone,
								  float inaccuracy, float spread, int samples, const lagcomp::record *record,
								  const systems::hitboxes::set *hitboxes, std::uint32_t allowed_hitboxes) const
{
	if (!nw_rage::finite(eye) || !nw_rage::finite(angles) || !std::isfinite(inaccuracy) || !std::isfinite(spread) ||
		inaccuracy < 0 || spread < 0 || samples <= 0 || !std::isfinite(m_ctx.range) || m_ctx.range <= 0 || !allowed_hitboxes)
		return 0;
	samples = (std::min)(samples, 256);
	math::vector3 forward{}, left{}, up{};
	math::helpers::angle_vectors_left(angles, &forward, &left, &up);
	struct spread_cache
	{
		float inaccuracy{-1}, spread{-1}, recoil{};
		int item{}, pellets{}, count{};
		std::array<math::vector2, 256> values{};
	};
	thread_local spread_cache cache;
	if (cache.inaccuracy != inaccuracy || cache.spread != spread || cache.recoil != m_ctx.recoil_index ||
		cache.item != m_ctx.item_def_idx || cache.pellets != m_ctx.num_bullets)
	{
		cache.inaccuracy = inaccuracy;
		cache.spread = spread;
		cache.recoil = m_ctx.recoil_index;
		cache.item = m_ctx.item_def_idx;
		cache.pellets = m_ctx.num_bullets;
		cache.count = 0;
	}
	const bool fixed = inaccuracy + spread < 1e-8f;
	if (!fixed)
		for (int i = cache.count; i < samples; ++i)
			cache.values[i] =
				calculate_spread(i, inaccuracy, spread, m_ctx.recoil_index, m_ctx.item_def_idx, m_ctx.num_bullets);
	if (!fixed)
		cache.count = (std::max)(cache.count, samples);
	const auto family = [](int group) { return group == 5 ? 4 : group == 7 ? 6 : group; };
	const int desired =
		record && hitboxes
			? family(hitbox.hitgroup ? hitbox.hitgroup : systems::g_hitboxes.hitgroup_from_hitbox(hitbox.index))
			: -1;
	std::array<nw_rage::prepared_hitbox, 20> prepared{};
	std::array<int, 20> groups{};
	std::array<int, 20> indices{};
	int prepared_count = 0;
	if (record && hitboxes)
		for (const auto &h : *hitboxes)
		{
			if (h.bone < 0 || h.bone >= record->bone_count || prepared_count >= 20)
				continue;
			prepared[prepared_count] = nw_rage::prepared_hitbox(h, record->bones[h.bone]);
			indices[prepared_count] = h.index;
			groups[prepared_count++] =
				family(h.hitgroup ? h.hitgroup : systems::g_hitboxes.hitgroup_from_hitbox(h.index));
		}
	const nw_rage::prepared_hitbox single(hitbox, bone);
	int hits = 0;
	for (int i = 0; i < (fixed ? 1 : samples); ++i)
	{
		const auto offset = fixed ? math::vector2{} : cache.values[i];
		const auto ray = (forward + left * offset.x + up * offset.y).normalized() * m_ctx.range;
		bool hit = false;
		if (record && hitboxes && hitboxes->count > 0)
		{
			float nearest = 1;
			int actual = -1;
			int actual_index = -1;
			for (int shape = 0; shape < prepared_count; ++shape)
			{
				float fraction = 1;
				if (prepared[shape].intersect(eye, ray, fraction) && fraction < nearest)
				{
					nearest = fraction;
					actual = groups[shape];
					actual_index = indices[shape];
				}
			}
			hit = actual == desired && actual_index >= 0 && actual_index < 32 && (allowed_hitboxes & (1u << actual_index));
		}
		else
		{
			float fraction = 1;
			hit = hitbox.index >= 0 && hitbox.index < 32 && (allowed_hitboxes & (1u << hitbox.index)) &&
				single.intersect(eye, ray, fraction);
		}
		if (fixed)
			return hit ? 1.f : 0.f;
		hits += hit;
	}
	return float(hits) / samples;
}
math::vector3 shared::find_spread_correction(const math::vector3 &aim_angle, int tick) const
{
	for (auto i = 0; i < 720; i++)
	{
		const auto test_angles = math::vector3{static_cast<float>(i) / 2.0f, aim_angle.y, 0.0f};
		const auto seed = this->get_spread_seed(test_angles, tick);
		const auto spread =
			this->calculate_spread(seed, this->m_ctx.inaccuracy, this->m_ctx.spread, this->m_ctx.recoil_index,
								   this->m_ctx.item_def_idx, this->m_ctx.num_bullets);
		auto adj_angle = aim_angle;
		adj_angle.x += math::helpers::rad_to_deg(std::atan(std::sqrt(spread.x * spread.x + spread.y * spread.y)));
		adj_angle.z = -math::helpers::rad_to_deg(std::atan2(spread.x, spread.y));
		if (this->get_spread_seed(adj_angle, tick) == seed)
		{
			return adj_angle;
		}
	}
	return {};
}
math::vector3 shared::get_eye_position(std::uintptr_t local_pawn) const
{
	const auto game_scene_node =
		memory::read<std::uintptr_t>(local_pawn + SCHEMA("C_BaseEntity", "m_pGameSceneNode"_hash));
	const auto origin = memory::read<math::vector3>(game_scene_node + SCHEMA("CGameSceneNode", "m_vecAbsOrigin"_hash));
	const auto view_offset =
		memory::read<math::vector3>(local_pawn + SCHEMA("C_BaseModelEntity", "m_vecViewOffset"_hash));
	return origin + view_offset;
}
math::vector3 shared::get_shoot_position() const
{
	const auto local = systems::g_local.get();
	return local.pawn ? get_eye_position(local.pawn) : math::vector3{};
}
math::vector3 shared::get_interpolated_shoot_position(std::uintptr_t local_pawn, bool newest) const
{
	const auto ws = this->m_ctx.weapon_services;
	const auto head = memory::read<int>(ws + 872);
	const auto count = memory::read<int>(ws + 876);
	if (count < 1)
	{
		return this->get_shoot_position();
	}
	if (newest)
	{
		const auto newest_idx = (head + count - 1) % 32;
		const auto newest_off = ws + 232 + 20ull * newest_idx;
		return memory::read<math::vector3>(newest_off + 8);
	}
	if (count < 2)
	{
		return this->get_shoot_position();
	}
	const auto interp = memory::call<float>(PATTERN(patterns::get_interp_amount), local_pawn);
	const auto newest_idx = (head + count - 1) % 32;
	const auto newest_off = ws + 232 + 20ull * newest_idx;
	const auto newest_tick = memory::read<int>(newest_off);
	const auto newest_frac = memory::read<float>(newest_off + 4);
	const auto target = cstypes::tick_fraction{newest_tick, newest_frac}.subtract_value(interp * 64.0f);
	for (auto i = 0; i < count - 1; ++i)
	{
		const auto idx_a = (head + static_cast<std::size_t>(i)) % 32;
		const auto idx_b = (head + static_cast<std::size_t>(i) + 1) % 32;
		const auto a_off = ws + 232 + 20ull * idx_a;
		const auto b_off = ws + 232 + 20ull * idx_b;
		const auto a_tick = memory::read<int>(a_off);
		const auto a_frac = memory::read<float>(a_off + 4);
		const auto b_tick = memory::read<int>(b_off);
		const auto b_frac = memory::read<float>(b_off + 4);
		const auto a_before = a_tick < target.tick || (a_tick == target.tick && a_frac <= target.frac);
		if (!a_before)
		{
			break;
		}
		const auto b_after = b_tick > target.tick || (b_tick == target.tick && b_frac >= target.frac);
		if (!b_after)
		{
			continue;
		}
		const auto a_pos = memory::read<math::vector3>(a_off + 8);
		const auto b_pos = memory::read<math::vector3>(b_off + 8);
		const auto span = cstypes::tick_fraction{b_tick, b_frac}.subtract({a_tick, a_frac});
		const auto partial = target.subtract({a_tick, a_frac});
		const auto total_f = static_cast<float>(span.tick) + span.frac;
		const auto partial_f = static_cast<float>(partial.tick) + partial.frac;
		const auto t = total_f > 0.0f ? partial_f / total_f : 0.0f;
		return a_pos + (b_pos - a_pos) * t;
	}
	return this->get_shoot_position();
}
int shared::calculate_stop_ticks(const math::vector3 &velocity, float max_speed, std::uintptr_t local_pawn,
								 float surface_friction_override) const
{
	auto vel = velocity;
	vel.z = 0.0f;
	auto ticks{0};
	const auto sv_friction = CONVAR("sv_friction")->get<float>();
	const auto sv_stopspeed = CONVAR("sv_stopspeed")->get<float>();
	const auto sv_accelerate = CONVAR("sv_accelerate")->get<float>();
	const auto surface_friction =
		surface_friction_override >= 0.0f ? surface_friction_override : systems::g_prediction.pre().surface_friction;
	const auto accurate_threshold = max_speed * 0.34f;
	const auto is_scoped = this->m_ctx.is_scoped;
	auto max_move_speed{250.0f};
	if (is_scoped && local_pawn)
	{
		const auto movement_services =
			memory::read<std::uintptr_t>(local_pawn + SCHEMA("C_BasePlayerPawn", "m_pMovementServices"_hash));
		if (movement_services)
		{
			max_move_speed =
				memory::read<float>(movement_services + SCHEMA("CPlayer_MovementServices", "m_flMaxspeed"_hash));
		}
	}
	while (vel.length_2d() > accurate_threshold && ticks < 15)
	{
		const auto speed = vel.length_2d();
		if (speed <= 0.0f)
		{
			break;
		}
		const auto control = std::fmaxf(speed, sv_stopspeed);
		const auto drop = sv_friction * surface_friction * control * cstypes::tick_interval;
		auto new_speed = std::fmaxf(speed - drop, 0.0f);
		auto accel = sv_accelerate;
		if (is_scoped)
		{
			const auto weapon_ratio = std::fminf(1.0f, max_speed / 250.0f);
			const auto scoped_max = std::fmaxf(250.0f, max_move_speed) * weapon_ratio * 0.52f;
			if (new_speed > scoped_max - 5.0f)
			{
				const auto t = 1.0f - std::fmaxf(0.0f, new_speed - (scoped_max - 5.0f)) / std::fmaxf(0.01f, 5.0f);
				accel *= std::clamp(t, 0.0f, 1.0f);
			}
		}
		const auto accel_speed = std::fminf(accel * max_speed * surface_friction * cstypes::tick_interval, new_speed);
		new_speed = std::fmaxf(new_speed - accel_speed, 0.0f);
		vel *= (new_speed / speed);
		ticks++;
	}
	return ticks;
}
float shared::get_spread() const
{
	static const auto get_spread = PATTERN(patterns::get_spread);
	return memory::call<float>(get_spread, this->m_ctx.weapon);
}
float shared::get_inaccuracy(bool update_accuracy_penalty) const
{
	const auto accuracy_state_begin = SCHEMA("C_CSWeaponBase", "m_flTurningInaccuracyDelta"_hash);
	const auto accuracy_state_end = SCHEMA("C_CSWeaponBase", "m_flRecoilIndex"_hash);
	if (!this->m_ctx.weapon || accuracy_state_begin <= 0 || accuracy_state_end < accuracy_state_begin)
	{
		return 0.0f;
	}
	const auto accuracy_state_size =
		static_cast<std::size_t>(accuracy_state_end - accuracy_state_begin) + sizeof(float);
	if (accuracy_state_size > 0x100)
	{
		return 0.0f;
	}
	std::vector<std::uint8_t> backup(accuracy_state_size);
	std::memcpy(backup.data(), reinterpret_cast<const void *>(this->m_ctx.weapon + accuracy_state_begin),
				accuracy_state_size);
	if (update_accuracy_penalty)
	{
		memory::call<void>(PATTERN(patterns::weapon_update_accuracy), this->m_ctx.weapon);
	}
	static const auto get_inaccuracy = PATTERN(patterns::get_inaccuracy);
	const auto inaccuracy = memory::call<float>(get_inaccuracy, this->m_ctx.weapon, static_cast<float *>(nullptr),
												static_cast<float *>(nullptr));
	std::memcpy(reinterpret_cast<void *>(this->m_ctx.weapon + accuracy_state_begin), backup.data(),
				accuracy_state_size);
	return inaccuracy;
}
bool shared::query_accuracy(float &inaccuracy, float &spread) const
{
	inaccuracy = spread = 0;
	const auto begin = SCHEMA("C_CSWeaponBase", "m_flTurningInaccuracyDelta"_hash);
	const auto end = SCHEMA("C_CSWeaponBase", "m_flRecoilIndex"_hash);
	const auto update = PATTERN(patterns::weapon_update_accuracy), get = PATTERN(patterns::get_inaccuracy),
			   get_spread = PATTERN(patterns::get_spread);
	if (!m_ctx.weapon || !begin || end < begin || end - begin + sizeof(float) > 0x100 || !update || !get || !get_spread)
		return false;
	const auto size = end - begin + sizeof(float);
	std::array<std::byte, 0x100> backup{};
	std::memcpy(backup.data(), reinterpret_cast<const void *>(m_ctx.weapon + begin), size);
	memory::call<void>(update, m_ctx.weapon);
	inaccuracy = memory::call<float>(get, m_ctx.weapon, static_cast<float *>(nullptr), static_cast<float *>(nullptr));
	spread = memory::call<float>(get_spread, m_ctx.weapon);
	std::memcpy(reinterpret_cast<void *>(m_ctx.weapon + begin), backup.data(), size);
	return std::isfinite(inaccuracy) && std::isfinite(spread) && inaccuracy >= 0 && spread >= 0;
}
float shared::get_inaccuracy_at_velocity(std::uintptr_t local_pawn, const math::vector3 &velocity) const
{
	const auto accuracy_state_begin = SCHEMA("C_CSWeaponBase", "m_flTurningInaccuracyDelta"_hash);
	const auto accuracy_state_end = SCHEMA("C_CSWeaponBase", "m_flRecoilIndex"_hash);
	if (!this->m_ctx.weapon || !local_pawn || accuracy_state_begin <= 0 || accuracy_state_end < accuracy_state_begin)
	{
		return 0.0f;
	}
	const auto accuracy_state_size =
		static_cast<std::size_t>(accuracy_state_end - accuracy_state_begin) + sizeof(float);
	if (accuracy_state_size > 0x100)
	{
		return 0.0f;
	}
	std::vector<std::uint8_t> backup(accuracy_state_size);
	std::memcpy(backup.data(), reinterpret_cast<const void *>(this->m_ctx.weapon + accuracy_state_begin),
				accuracy_state_size);
	const auto old_velocity = memory::read<math::vector3>(local_pawn + SCHEMA("C_BaseEntity", "m_vecAbsVelocity"_hash));
	const auto old_eflags = memory::read<std::uint32_t>(local_pawn + SCHEMA("C_BaseEntity", "m_iEFlags"_hash));
	memory::write(local_pawn + SCHEMA("C_BaseEntity", "m_iEFlags"_hash), old_eflags & ~0x1000u);
	memory::write(local_pawn + SCHEMA("C_BaseEntity", "m_vecAbsVelocity"_hash), velocity);
	memory::call<void>(PATTERN(patterns::weapon_update_accuracy), this->m_ctx.weapon);
	static const auto get_inaccuracy = PATTERN(patterns::get_inaccuracy);
	const auto inaccuracy = memory::call<float>(get_inaccuracy, this->m_ctx.weapon, static_cast<float *>(nullptr),
												static_cast<float *>(nullptr));
	memory::write(local_pawn + SCHEMA("C_BaseEntity", "m_vecAbsVelocity"_hash), old_velocity);
	memory::write(local_pawn + SCHEMA("C_BaseEntity", "m_iEFlags"_hash), old_eflags);
	std::memcpy(reinterpret_cast<void *>(this->m_ctx.weapon + accuracy_state_begin), backup.data(),
				accuracy_state_size);
	return inaccuracy;
}
float shared::get_air_inaccuracy(float vertical_speed, float jump_initial, float jump_apex) const
{
	constexpr auto sqrt_threshold{17.37795666f};
	const auto val = ((std::sqrtf(std::fabsf(vertical_speed)) - sqrt_threshold * 0.25f) * (jump_initial - jump_apex)) /
						 (sqrt_threshold * 0.75f) +
					 jump_apex;
	return std::clamp(val, 0.0f, jump_initial * 2.0f);
}
bool shared::can_shoot(systems::input::usercmd *cmd, std::uintptr_t local_controller, bool check_next_attack) const
{
	if (this->m_ctx.weapon_type != cstypes::weapon_type::knife)
	{
		if (memory::read<bool>(this->m_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_bInReload"_hash)))
		{
			return false;
		}
		if (memory::read<int>(this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_iClip1"_hash)) <= 0)
		{
			return false;
		}
	}
	if (!check_next_attack)
	{
		return true;
	}
	if (const auto ready = g_double_tap.weapon_ready(cmd))
		return *ready;
	// Attack timers use the weapon's world-group clock, not the command's
	// client/render tick. Prediction can advance those independently.
	const auto get_time = PATTERN(patterns::prediction_weapon_time);
	const auto identity =
		memory::read<std::uintptr_t>(this->m_ctx.weapon + SCHEMA("CEntityInstance", "m_pEntity"_hash));
	if (get_time && identity)
	{
		weapon_timing::time now{};
		memory::call<void>(get_time, &now, memory::read<std::uint32_t>(identity + 0x38));
		const auto primary =
			memory::read<int>(this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextPrimaryAttackTick"_hash));
		const auto primary_fraction = memory::read<float>(
			this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_flNextPrimaryAttackTickRatio"_hash));
		auto ready = now.reaches(primary, primary_fraction);
		if (this->m_ctx.weapon_type == cstypes::weapon_type::knife)
		{
			const auto secondary =
				memory::read<int>(this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextSecondaryAttackTick"_hash));
			const auto fraction = memory::read<float>(
				this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_flNextSecondaryAttackTickRatio"_hash));
			ready = ready || now.reaches(secondary, fraction);
		}
		const auto owner_next = memory::read<float>(this->m_ctx.weapon_services +
													SCHEMA("CCSPlayer_WeaponServices", "m_flNextAttack"_hash));
		return ready && std::isfinite(owner_next) &&
			   owner_next <= (double(now.tick) + now.fraction) * cstypes::tick_interval;
	}
	const auto tick_base = memory::read<int>(local_controller + SCHEMA("CBasePlayerController", "m_nTickBase"_hash));
	const auto base_cmd = cmd->csgo_user_cmd.base();
	const auto client_tick = base_cmd ? base_cmd->client_tick() : tick_base;
	const auto next_primary =
		memory::read<int>(this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextPrimaryAttackTick"_hash));
	if (this->m_ctx.weapon_type == cstypes::weapon_type::knife)
	{
		const auto next_secondary =
			memory::read<int>(this->m_ctx.weapon + SCHEMA("C_BasePlayerWeapon", "m_nNextSecondaryAttackTick"_hash));
		return tick_base >= this->m_last_shoot_tick + 2 &&
			   (client_tick >= next_primary || client_tick >= next_secondary);
	}
	return tick_base >= this->m_last_shoot_tick + 2 && client_tick >= next_primary;
}
bool shared::is_max_accuracy(float inaccuracy) const
{
	const auto &prestate = systems::g_prediction.pre();
	const auto on_ground = (prestate.flags & 1) != 0;
	const auto is_ducking = (prestate.flags & 4) != 0;
	const auto speed = prestate.networked_velocity.length_2d();
	if (on_ground)
	{
		if (this->m_ctx.weapon_type == cstypes::weapon_type::sniper)
		{
			if (!this->m_ctx.is_scoped)
			{
				return false;
			}
			if (is_ducking)
			{
				const auto rounded = std::floorf(inaccuracy * 300.0f) / 300.0f;
				return rounded < inaccuracy;
			}
			if (speed <= 0.1f)
			{
				const auto rounded = std::floorf(inaccuracy * 170.0f) / 170.0f;
				return rounded < inaccuracy;
			}
			return false;
		}
		return speed <= this->m_ctx.weapon_max_speed * 0.34f;
	}
	const auto inaccuracy_jump_apex =
		memory::read<float>(this->m_ctx.weapon_vdata + SCHEMA("CCSWeaponBaseVData", "m_flInaccuracyJumpApex"_hash));
	const auto accuracy_penalty =
		memory::read<float>(this->m_ctx.weapon + SCHEMA("C_CSWeaponBase", "m_fAccuracyPenalty"_hash));
	const auto min_air_inaccuracy = accuracy_penalty + inaccuracy_jump_apex;
	constexpr auto tolerance{0.001f};
	return inaccuracy <= min_air_inaccuracy + tolerance;
}
bool shared::ray_vs_capsule(const math::vector3 &start, const math::vector3 &direction, const math::vector3 &first,
							const math::vector3 &last, float radius, float &fraction) const
{
	return nw_rage::capsule(start, direction, first, last, radius, fraction);
}

} // namespace features::combat
