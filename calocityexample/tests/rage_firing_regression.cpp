// Exercise production target selection, spread and readiness with native-call substitutes.
#include <core/settings.hpp>
#include <filesystem>
#include <mutex>
#include <shared_mutex>
#define private public
#include <core/systems/systems.hpp>
#include <core/features/combat/combat.hpp>
#undef private
#include <core/features/combat/double_tap.hpp>
#include <core/features/features.hpp>
#include <iostream>
#include <signatures/game_addresses.hpp>
#include <stdexcept>
#include <utilities/weapon_timing.hpp>

// MSVC decorates member symbols with access specifiers. Build the unchanged
// implementation in this test translation unit after exposing its private seam.
#include "../project/core/features/combat/impl/rage.cpp"
#include "../project/core/features/combat/impl/shared.cpp"
#include "../project/core/features/combat/impl/legit.cpp"

namespace
{
void require(bool value, const char *message)
{
	if (!value)
		throw std::runtime_error(message);
}
std::array<std::byte, 512> weapon{}, identity{}, controller{};
std::array<std::byte, 1024> services{};
std::array<std::byte, 2048> forecast_pawn{};
std::array<std::byte, 4096> forecast_movement{};
std::array<std::byte, 512> forecast_scene{}, forecast_vdata{};
std::array<std::byte, 128> forecast_globals{};
bool forecast_enabled{};
float forecast_wall=(std::numeric_limits<float>::infinity)(), forecast_ledge=(std::numeric_limits<float>::infinity)();
int forecast_traces{};
std::array<c_convar, 6> forecast_convars{};
constexpr std::array<std::uint32_t,6> forecast_names{"sv_friction"_hash,"sv_stopspeed"_hash,"sv_accelerate"_hash,
	"sv_staminarecoveryrate"_hash,"sv_accelerate_use_weapon_speed"_hash,"sv_standable_normal"_hash};
std::uintptr_t address(auto &value)
{
	return reinterpret_cast<std::uintptr_t>(value.data());
}
weapon_timing::time clock_time{100, .5f};
int accuracy_updates{};
bool trace_enabled{}, wall_blocked{}, invalid_contact{};
std::array<std::byte, 0x70> native_head{};
constexpr std::uintptr_t target_pawn = 0x11110000;
int trace_frees{};
std::array<std::uintptr_t, 4> allocator_vtable{};
std::uintptr_t allocator_object{}, allocator_export{};
void free_trace(std::uintptr_t instance, void *buffer)
{
	require(instance == reinterpret_cast<std::uintptr_t>(&allocator_object) && buffer,
			"trace overflow free used wrong allocator ABI");
	++trace_frees;
}
void bullet_trace(systems::tracing::trace_data *trace, float, float, float, int count, int team, std::uintptr_t unused)
{
	require(trace_enabled && count == 4 && team == 3 && unused == 0, "bullet trace ABI");
	trace->num_hits = 2; // Contact count is produced by bullet simulation, not assumed beforehand.
	auto *hits = static_cast<features::combat::nw_rage::trace_info *>(trace->hit_array_pointer);
	hits[0] = {0, .5f, 50, 4, 0x7ffe, 1};
	hits[1] = {.5f, 1, wall_blocked ? 0.f : 50.f, 3, ((invalid_contact ? 9u : 2u) << 16) | 0x7ffe, 0};
}
float current_spread(std::uintptr_t w)
{
	return memory::read<float>(w + 0x50) * .5f;
}
void spread(std::uint16_t, int count, int, std::uint32_t, float, float amount, float, float *x, float *y)
{
	for (int i = 0; i < count; ++i)
	{
		x[i] = amount;
		y[i] = -amount * .25f;
	}
}
void update_accuracy(std::uintptr_t value)
{
	++accuracy_updates;
	memory::write<float>(value + 0x50, .125f);
}
float get_accuracy(std::uintptr_t value, float *, float *)
{
	return memory::read<float>(value + 0x50);
}
void get_time(weapon_timing::time *out, std::uint32_t world)
{
	require(world == 7, "wrong weapon world group");
	*out = clock_time;
}
float get_interp(std::uintptr_t pawn) {
	require(pawn == address(forecast_pawn), "unexpected interpolated pawn");
	return 1.f/64.f;
}
} // namespace
namespace xui::binds
{
void register_setting(setting *) {}
} // namespace xui::binds
namespace logging::console
{
void print_raw(const char *) {}
} // namespace logging::console
namespace features::combat
{
std::optional<bool> double_tap::weapon_ready(systems::input::usercmd *) const
{
	return std::nullopt;
}
} // namespace features::combat
namespace memory
{
std::uintptr_t get_module_export_with_base(std::uintptr_t, std::string_view name)
{
	require(name == "g_pMemAlloc", "unexpected allocator export");
	return reinterpret_cast<std::uintptr_t>(&allocator_export);
}
std::uintptr_t resolve_signature(const signatures::signature_t &signature)
{
	if (&signature == &patterns::weapon_calculate_spread)
		return reinterpret_cast<std::uintptr_t>(&spread);
	if (&signature == &patterns::weapon_update_accuracy)
		return reinterpret_cast<std::uintptr_t>(&update_accuracy);
	if (&signature == &patterns::get_inaccuracy)
		return reinterpret_cast<std::uintptr_t>(&get_accuracy);
	if (&signature == &patterns::prediction_weapon_time)
		return reinterpret_cast<std::uintptr_t>(&get_time);
	if (&signature == &patterns::trace_bullet)
		return reinterpret_cast<std::uintptr_t>(&bullet_trace);
	if (&signature == &patterns::get_spread)
		return reinterpret_cast<std::uintptr_t>(&current_spread);
	if (&signature == &patterns::get_interp_amount)
		return reinterpret_cast<std::uintptr_t>(&get_interp);
	throw std::runtime_error("unexpected signature");
}
} // namespace memory
namespace systems
{
void legit_input::add_mouse_delta(float, float) { std::abort(); }
// Unused engine/UI services must never be reached by these component cases.
math::vector3 input::get_view_angles() const
{
	std::abort();
}
void input::set_view_angles(const math::vector3 &) const
{
	std::abort();
}
std::uintptr_t entities::lookup(std::uint32_t handle) const
{
	require(trace_enabled, "unexpected entity lookup");
	return handle == 123 ? target_pawn : 0;
}
std::vector<entities::cached> entities::get_by_type(type) const
{
	std::abort();
}
hitboxes::set hitboxes::query(std::uintptr_t, bool)
{
	std::abort();
}
int hitboxes::hitgroup_from_hitbox(int)
{
	std::abort();
}
tracing::result tracing::trace(const math::vector3 &, const math::vector3 &, const filter &) const
{
	std::abort();
}
tracing::result tracing::trace_sphere(const math::vector3 &, const math::vector3 &, float, const filter &) const
{
	std::abort();
}
tracing::player_movement_filter tracing::make_player_movement_filter(std::uintptr_t pawn, std::uintptr_t mask, std::uint8_t group) const {
	require(forecast_enabled && pawn == address(forecast_pawn) && mask == 0x1234 && group == 11, "forecast movement filter ABI");
	return {};
}
std::uint64_t tracing::player_trace_mask(std::uintptr_t pawn) const {
	require(forecast_enabled && pawn == address(forecast_pawn), "unexpected player trace-mask query");
	return 0x1234;
}
tracing::result tracing::trace_player_bbox(const math::vector3& start, const math::vector3& end,
	const bbox_collision& bbox, const player_movement_filter&, std::uintptr_t movement) const {
	require(forecast_enabled && movement == address(forecast_movement), "unexpected native forecast trace");
	require(bbox.mins.x == -16 && bbox.maxs.z == 72, "forecast did not use player collision hull");
	++forecast_traces;
	tracing::result result{}; result.fraction=1; result.end_pos=end;
	if (end.z < start.z) {
		if (start.x < forecast_ledge) { result.fraction=0; result.end_pos=start; result.normal={0,0,1}; }
	} else if (end.x > forecast_wall && end.x > start.x) {
		result.fraction=(forecast_wall-start.x)/(end.x-start.x);
		result.end_pos={forecast_wall,start.y+(end.y-start.y)*result.fraction,start.z}; result.normal={-1,0,0};
	}
	return result;
}
tracing::filter tracing::make_filter(std::uintptr_t, std::uint64_t, std::uint8_t, int) const
{
	require(trace_enabled, "unexpected filter");
	return {};
}
tracing::filter tracing::make_filter(std::uintptr_t, std::uint64_t, std::uint8_t) const
{
	std::abort();
}
void tracing::setup_trace(trace_data *trace, const math::vector3 &, const math::vector3 &, const filter &f, int count,
						  bool world) const
{
	require(trace_enabled && (f.v6 & 2) && count == 4 && world, "precise trace filter or setup ABI");
	trace->unknown1 = 3;
	trace->num_hits = 0;
	const auto segment = reinterpret_cast<std::uintptr_t>(trace->array_pointer) + 2 * sizeof(trace_array_element);
	memory::write<std::uint32_t>(segment + 0x2c, 123);
	memory::write<std::uint8_t>(segment + 0x33, 1);
	memory::write(segment + 0x10, address(native_head));
}
std::uint32_t schemas::lookup(const char *, std::uint32_t field)
{
	switch (field)
	{
	case "m_bInReload"_hash:
		return 0x10;
	case "m_iClip1"_hash:
		return 0x14;
	case "m_pEntity"_hash:
		return 0x18;
	case "m_nNextPrimaryAttackTick"_hash:
		return 0x20;
	case "m_flNextPrimaryAttackTickRatio"_hash:
		return 0x24;
	case "m_nNextSecondaryAttackTick"_hash:
		return 0x28;
	case "m_flNextSecondaryAttackTickRatio"_hash:
		return 0x2c;
	case "m_flNextAttack"_hash:
		return 0x30;
	case "m_nTickBase"_hash:
		return 0x40;
	case "m_nActualMoveType"_hash:
		return 0x78;
	case "m_weaponMode"_hash: return 0x74;
	case "m_vecVelocity"_hash: return 0x100;
	case "m_pMovementServices"_hash: return 0x120;
	case "m_pGameSceneNode"_hash: return 0x128;
	case "m_fFlags"_hash: return 0x130;
	case "m_bIsWalking"_hash: return 0x134;
	case "m_Collision"_hash: return 0x150;
	case "m_vecMins"_hash: return 0;
	case "m_vecMaxs"_hash: return 0xc;
	case "m_vecAbsOrigin"_hash: return 0x100;
	case "m_flStamina"_hash: return 0x100;
	case "m_flDuckAmount"_hash: return 0x104;
	case "m_flSurfaceFriction"_hash: return 0x108;
	case "m_flMaxspeed"_hash: return 0x10c;
	case "m_bDucking"_hash: return 0x110;
	case "m_flInaccuracyStand"_hash: return 0x10;
	case "m_flInaccuracyCrouch"_hash: return 0x18;
	case "m_flInaccuracyMove"_hash: return 0x20;
	case "m_flRecoveryTimeStand"_hash: return 0x30;
	case "m_flRecoveryTimeCrouch"_hash: return 0x34;
	case "m_flRecoveryTimeStandFinal"_hash: return 0x38;
	case "m_flRecoveryTimeCrouchFinal"_hash: return 0x3c;
	case "m_nRecoveryTransitionStartBullet"_hash: return 0x40;
	case "m_nRecoveryTransitionEndBullet"_hash: return 0x44;
	case "m_flTurningInaccuracyDelta"_hash:
		return 0x50;
	case "m_flRecoilIndex"_hash:
		return 0x70;
	default:
		throw std::runtime_error("unexpected schema");
	}
}
} // namespace systems
namespace xdraw
{
void draw_list::rect_filled(float, float, float, float, color)
{
	std::abort();
}
void draw_list::circle(float, float, float, color, float, int, bool) { std::abort(); }
draw_list &get_glow(layer)
{
	std::abort();
}
std::pair<int, int> viewport_size()
{
	std::abort();
}
} // namespace xdraw
namespace features::misc
{
void impacts::on_boom(std::uintptr_t, int, float, float, float, float, const math::vector3 &, const math::vector3 &,
					  int, const std::array<systems::bones::data, 27> &,
					  const features::combat::resolver::shot_context &, const shot_tracking::geometry &, int)
{
	std::abort();
}
} // namespace features::misc
namespace interfaces
{
c_convar *c_engine_cvar::find(std::uint32_t hash)
{
	if (forecast_enabled) for (std::size_t i=0;i<forecast_names.size();++i)
		if (forecast_names[i] == hash) return &forecast_convars[i];
	std::abort();
}
} // namespace interfaces
namespace threadpool
{
void parallel_for(int, int, const std::function<void(int, int)> &, int, job_priority)
{
	std::abort();
}
} // namespace threadpool
int main()
{
	try {
	using namespace features::combat;
	auto &shared = g_shared;
	auto &ctx = shared.ctx();
	ctx.weapon = address(weapon);
	ctx.weapon_services = address(services);
	ctx.weapon_type = cstypes::weapon_type::rifle;
	ctx.num_bullets = 1;
	ctx.item_def_idx = 7;
	ctx.range = 8192;
	memory::write(ctx.weapon + 0x18, address(identity));
	memory::write<std::uint32_t>(address(identity) + 0x38, 7);
	memory::write<int>(ctx.weapon + 0x14, 30);
	memory::write<int>(ctx.weapon + 0x20, 100);
	memory::write<float>(ctx.weapon + 0x24, .4f);
	memory::write<float>(ctx.weapon_services + 0x30, 1.0f);
	memory::write<int>(address(controller) + 0x40, 2);
	systems::input::usercmd cmd{};
	{
		struct history_message { std::array<std::byte, proto::message_impl_offset> header{}; proto::input_history_entry value{}; } history;
		struct angle_message { std::array<std::byte, proto::message_impl_offset> header{}; proto::msg_qangle value{}; } angles;
		struct history_rep { int allocated{1}; void* elements[1]{}; } storage;
		storage.elements[0] = &history;
		history.value.m_view_angles = reinterpret_cast<proto::msg_qangle*>(&angles);
		cmd.csgo_user_cmd.m_input_history.m_rep = reinterpret_cast<proto::repeated_ptr_field<proto::input_history_entry>::rep_t*>(&storage);
		cmd.csgo_user_cmd.m_input_history.m_current_size = cmd.csgo_user_cmd.m_input_history.m_total_size = 1;
		shared::shoot_history::eye_candidate eye{}; eye.is_uninterpolated = true;
		require(g_rage.write_input_history_entry(&cmd, 0, {12, 33, 0}, {}, cstypes::tick_fraction::from_value(123.75f), eye),
			"saved shot history was rejected");
		require(history.value.m_render_tick_count == 123 && history.value.m_render_tick_fraction == .75f &&
			angles.value.x() == 12 && angles.value.y() == 33, "fast target rewind was rounded away from the saved pose");
		cmd.csgo_user_cmd.m_input_history = {};
	}
	{
		const auto previous_context=ctx;
		const auto previous_local=systems::g_local.m_snapshot;
		const auto previous_pre=systems::g_prediction.m_prestate;
		const auto previous_controller=controller;
		const auto previous_weapon=weapon;
		const auto previous_services=services;
		const auto previous_globals=addresses::globals::global_vars;
		std::uintptr_t globals_pointer=address(forecast_globals);
		addresses::globals::global_vars=reinterpret_cast<std::uintptr_t>(&globals_pointer);
		forecast_enabled=true;
		forecast_convars[0].m_value.fl=5.2f; forecast_convars[1].m_value.fl=80;
		forecast_convars[2].m_value.fl=5.5f; forecast_convars[3].m_value.fl=60;
		forecast_convars[4].m_value.i1=true; forecast_convars[5].m_value.fl=.7f;
		auto& local=systems::g_local.m_snapshot;
		local.pawn=address(forecast_pawn); local.controller=address(controller); local.is_alive=true;
		ctx.valid=true; ctx.weapon_vdata=address(forecast_vdata); ctx.weapon_max_speed=250;
		memory::write(local.pawn+0x120,address(forecast_movement));
		memory::write(local.pawn+0x128,address(forecast_scene));
		memory::write<std::uint32_t>(local.pawn+0x130,cstypes::entity_flags::on_ground);
		memory::write<math::vector3>(local.pawn+0x100,{100,0,0});
		memory::write<std::uint8_t>(local.pawn+0x78,2);
		memory::write<math::vector3>(local.pawn+0x150,{-16,-16,0});
		memory::write<math::vector3>(local.pawn+0x15c,{16,16,72});
		memory::write<math::vector3>(address(forecast_scene)+0x100,{10,20,0});
		memory::write<float>(address(forecast_movement)+0x108,1);
		memory::write<float>(address(forecast_movement)+0x10c,250);
		memory::write<int>(address(controller)+0x40,100);
		memory::write<float>(address(forecast_vdata)+0x10,.01f);
		memory::write<float>(address(forecast_vdata)+0x18,.005f);
		memory::write<float>(address(forecast_vdata)+0x20,.1f);
		memory::write<float>(address(forecast_vdata)+0x30,.4f);
		memory::write<float>(address(forecast_vdata)+0x34,.3f);
		memory::write<float>(address(forecast_vdata)+0x38,.4f);
		memory::write<float>(address(forecast_vdata)+0x3c,.3f);
		memory::write<int>(address(forecast_vdata)+0x40,3);
		memory::write<int>(address(forecast_vdata)+0x44,10);
		memory::write<int>(ctx.weapon+0x74,0);
		memory::write<float>(ctx.weapon+0x70,0);
		memory::write<float>(address(forecast_globals)+48,1234.5f);
		memory::write<float>(address(forecast_globals)+52,.015625f);
		memory::write<int>(address(forecast_globals)+68,79008);
		const auto pawn_before=forecast_pawn;
		const auto movement_before=forecast_movement;
		const auto scene_before=forecast_scene;
		const auto weapon_before=weapon;
		const auto globals_before=forecast_globals;
		const auto vdata_before=forecast_vdata;
		const auto controller_before=controller;
		const auto services_before=services;
		const auto updates_before=accuracy_updates;
		rage::aim_context forecast_context{};
		forecast_context.on_ground=true; forecast_context.weapon_max_speed=250;
		forecast_context.accurate_threshold=85; forecast_context.inaccuracy=.2f;
		const auto predicted=g_rage.predict_stop(forecast_context,{10,20,64},local);
		const auto penalty=.2f-.1f*std::pow((100.f-85.f)/152.5f,.25f);
		const auto expected_accuracy=.01f+(penalty-.01f)*std::exp(-std::log(10.f)/64.f/.4f);
		require(predicted && std::abs(predicted->eye.x-11.0998535f)<.0001f && predicted->eye.y==20 && predicted->eye.z==64 &&
			std::abs(predicted->inaccuracy-expected_accuracy)<.0001f && std::abs(predicted->velocity.x-70.390625f)<.0001f &&
			predicted->time.tick==101 && predicted->time.frac==0 && predicted->ticks==1,
			"production Rage forecast did not return one coherent endpoint");
		require(forecast_traces==3, "production forecast did not check initial support, sweep, and endpoint support");
		auto missing_controller=local; missing_controller.controller=0;
		require(!g_rage.predict_stop(forecast_context,{10,20,64},missing_controller) && forecast_traces==3,
			"incomplete local prediction identity reached native forecast work");
		forecast_wall=10.5f;
		const auto wall_stop=g_rage.predict_stop(forecast_context,{10,20,64},local);
		require(wall_stop && std::abs(wall_stop->eye.x-10.5f)<.0001f, "production Rage forecast passed through a wall");
		forecast_wall=(std::numeric_limits<float>::infinity)(); forecast_ledge=10.5f;
		require(!g_rage.predict_stop(forecast_context,{10,20,64},local), "production Rage forecast invented ground after a ledge");
		forecast_ledge=(std::numeric_limits<float>::infinity)();
		require(forecast_pawn==pawn_before && forecast_movement==movement_before && forecast_scene==scene_before &&
			weapon==weapon_before && forecast_vdata==vdata_before && forecast_globals==globals_before &&
			controller==controller_before && services==services_before && accuracy_updates==updates_before,
			"Rage forecast mutated live movement/time/weapon/accuracy state");

		// A late command executes at the existing target tick. Prepared-only
		// state must not masquerade as an active predicted clock either.
		systems::g_prediction.m_command_prepared=true; systems::g_prediction.m_command_active=true;
		systems::g_prediction.m_prestate.command_tick=77;
		systems::g_prediction.m_move_data.target_tick=77;
		shared.sh().snapshot(local.pawn,ctx.weapon_services);
		require(shared.sh().m_client_tick==77, "late command shoot history advanced an extra tick");
		systems::g_prediction.m_command_active=false;
		shared.sh().snapshot(local.pawn,ctx.weapon_services);
		require(shared.sh().m_client_tick==101, "unstarted command used a stale prepared prediction clock");
		systems::g_prediction.m_command_prepared=false;
		systems::g_prediction.m_prestate=previous_pre; systems::g_prediction.m_move_data.target_tick=0;
		ctx=previous_context; local=previous_local;
		controller=previous_controller; weapon=previous_weapon; services=previous_services;
		addresses::globals::global_vars=previous_globals; forecast_enabled=false;
	}
	require(shared.can_shoot(&cmd, address(controller)),
			"ready weapon must not depend on a mismatched client/controller tick");
	{
		ctx.valid = true; ctx.weapon_type = cstypes::weapon_type::sniper;
		ctx.item_def_idx = cstypes::item_definition_index::weapon_ssg_08;
		settings::g_combat.m_ragebot.enabled.value = true;
		settings::g_combat.m_ragebot.get_group(ctx.weapon_type).autostop.value = true;
		auto& local = systems::g_local.m_snapshot;
		local.pawn = address(weapon); local.controller = address(controller); local.is_alive = true;
		auto& pre = const_cast<systems::prediction::state&>(systems::g_prediction.pre());
		pre.flags = 0;
		cmd.buttons.value = cstypes::command_buttons::in_attack;
		g_rage.m_air_stop_requested = true;
		g_rage.begin_command(); g_rage.prepare_air_stop(&cmd);
		require(g_rage.air_stop_this_command() && g_rage.should_stop(), "held fire disabled pre-prediction Scout air stop");
		g_rage.begin_command(); g_rage.prepare_air_stop(&cmd);
		require(!g_rage.air_stop_this_command(), "air stop retained a stale target request");
		for (auto move_type : {cstypes::move_type::ladder, cstypes::move_type::noclip}) {
			memory::write<std::uint8_t>(local.pawn + 0x78, move_type);
			g_rage.m_air_stop_requested = true; g_rage.prepare_air_stop(&cmd);
			require(!g_rage.air_stop_this_command(), "air stop replaced ladder/noclip movement");
		}
		memory::write<std::uint8_t>(local.pawn + 0x78, 2);
		g_rage.m_air_stop_requested = true;
		pre.flags = cstypes::entity_flags::on_ground;
		g_rage.prepare_air_stop(&cmd);
		require(!g_rage.air_stop_this_command(), "air stop took ownership before takeoff");
		pre.flags = 0;
		local = {}; ctx.valid = false; ctx.weapon_type = cstypes::weapon_type::rifle; ctx.item_def_idx = 7;
		cmd.buttons = {}; g_rage.begin_command();
	}
	clock_time.fraction = .3f;
	require(!shared.can_shoot(&cmd, address(controller)), "fractional weapon cooldown must be honored");
	clock_time.fraction = .5f;
	memory::write<float>(ctx.weapon_services + 0x30, 2.0f);
	require(!shared.can_shoot(&cmd, address(controller)), "weapon switch cooldown must be honored");
	memory::write<float>(ctx.weapon_services + 0x30, 1.0f);
	memory::write<bool>(ctx.weapon + 0x10, true);
	require(!shared.can_shoot(&cmd, address(controller)), "reload must block firing");
	memory::write<bool>(ctx.weapon + 0x10, false);
	memory::write<float>(ctx.weapon + 0x50, .01f);
	require(shared.get_inaccuracy(true) == .125f && accuracy_updates == 1,
			"hitchance must use the refreshed accuracy state");
	require(memory::read<float>(ctx.weapon + 0x50) == .01f, "accuracy query must restore the weapon");
	const auto pellets = shared.calculate_spread(17, .1f, .02f, 0, 25, 8);
	require(pellets.x == .02f && pellets.y == -.005f, "multi-pellet spread outputs must not corrupt the stack");
	shared::lagcomp::record record{};
	record.valid = true;
	record.bone_count = 1;
	record.bones[0].position = {100, 0, 0};
	record.bones[0].rotation.w = 1;
	record.bones[0].scale = 1;
	rage::scan_hit head{};
	head.record = &record;
	head.bone_index = 0;
	head.damage = 120;
	head.health = 100;
	head.hitbox_index = 0;
	head.hitbox.index = 0;
	head.hitbox.bone = 0;
	head.hitbox.radius = .1f;
	head.is_center = true;
	auto body = head;
	body.damage = 40;
	body.hitbox_index = 4;
	body.hitbox.index = 4;
	body.hitbox.radius = 4;
	rage::aim_context aim{};
	aim.spread = .01f;
	auto &config = settings::g_combat.m_ragebot.get_group(ctx.weapon_type);
	config.hitchance = 60;
	// Settings must remain hard gates at scan, selection and final emission.
	config.min_damage = 101;
	config.min_damage_override_value = 120;
	require(g_rage.get_min_damage(config, 100, false) == 101 &&
			g_rage.get_min_damage(config, 40, false) == 41 &&
			g_rage.get_min_damage(config, 40, true) == 60,
			"HP-plus damage convention differs between base and override");
	config.min_damage = 90;
	require(g_rage.get_min_damage(config, 40, false) == 90, "absolute minimum damage was silently reduced to HP+1");
	for (int health : {1, 40, 100})
	for (int damage = 0; damage <= 130; ++damage) {
		config.min_damage = damage; config.min_damage_override_value = damage;
		const auto required = float(damage > 100 ? health + damage - 100 : damage);
		require(g_rage.get_min_damage(config, health, false) == required &&
				g_rage.get_min_damage(config, health, true) == required, "damage slider/override boundaries disagree");
	}
	config.min_damage = 30;
	const std::array<int, 19> regions{0, -1, 2, 2, 1, 1, 1, 4, 4, 4, 4, 5, 5, 3, 3, 3, 3, 3, 3};
	for (int region = 0; region < 6; ++region) {
		std::fill(std::begin(config.hitboxes.values), std::end(config.hitboxes.values), false);
		config.hitboxes.values[region] = true;
		for (int index = 0; index < 19; ++index) {
			auto hit = head;
			hit.hitbox_index = index; hit.hitbox.index = index;
			hit.cached_hitchance = 1; hit.cached_inaccuracy = .001f; hit.cached_spread = aim.spread;
			hit.cached_hitbox_mask = rage_policy::selected_mask(config);
			require(g_rage.select_best(aim, {hit}, .001f).valid == (regions[index] == region),
					"weapon hitbox category selection leaked to another body part");
		}
	}
	std::fill(std::begin(config.hitboxes.values), std::end(config.hitboxes.values), false);
	systems::local::snapshot empty_local{};
	rage::candidate candidate{};
	candidate.health = 100;
	require(g_rage.scan_player({}, .001f, aim, candidate, &record, {}, empty_local).empty(),
			"empty hitbox selection fell back to head/body scans");
	require(!g_rage.select_best(aim, {head, body}, .001f).valid, "selector accepted deselected hitboxes");
	settings::g_combat.m_ragebot.enabled.value = true;
	g_rage.run_gun(&cmd, aim, empty_local);
	require(!g_rage.is_firing_this_tick(), "empty hitbox selection reached automatic firing");
	config.hitboxes.values[0] = true;
	settings::g_combat.m_ragebot.no_spread.value = true;
	auto forbidden_body = body;
	forbidden_body.damage = 999;
	auto selected = g_rage.select_best(aim, {head, forbidden_body}, .001f);
	require(selected.valid && selected.hit.hitbox_index == 0, "high-damage body bypassed a head-only selection");
	config.min_damage = 101;
	auto under_damage = head;
	under_damage.damage = 100;
	require(!g_rage.select_best(aim, {under_damage}, .001f).valid, "selector accepted damage below HP+1");
	// Rejected targets must return before any native aiming/history/attack write.
	cmd.csgo_user_cmd.m_input_history.m_current_size = 1;
	auto missed = head;
	missed.aim_angle = {0, 90, 0};
	const auto impossible = g_rage.select_best(aim, {missed}, .001f);
	require(impossible.valid && impossible.hitchance == 0, "nospread blindly treated an off-target ray as certain");
	g_rage.fire_gun(&cmd, impossible, {}, empty_local);
	require(!g_rage.is_firing_this_tick(), "nospread bypassed final geometry/hitchance rejection");
	rage::target rejected{forbidden_body, 1, 0, true};
	g_rage.fire_gun(&cmd, rejected, {}, empty_local);
	require(!g_rage.is_firing_this_tick() && !(cmd.buttons.value & cstypes::command_buttons::in_attack),
			"final fire gate accepted a disabled body hitbox");
	rejected.hit = under_damage;
	g_rage.fire_gun(&cmd, rejected, {}, empty_local);
	require(!g_rage.is_firing_this_tick(), "final fire gate accepted insufficient damage");
	config.min_damage = 30;
	rejected.hit = head; rejected.hitchance = .1f;
	g_rage.fire_gun(&cmd, rejected, {}, empty_local);
	require(!g_rage.is_firing_this_tick(), "final fire gate accepted failed hitchance");
	cmd.csgo_user_cmd.m_input_history.m_current_size = 0;
	settings::g_combat.m_ragebot.no_spread.value = false;
	settings::g_combat.m_legitbot.enabled.value = true;
	g_legit.m_should_stop = true;
	g_legit.m_target.best_point.valid = true;
	g_legit.on_create_move(&cmd); // Every native input/aim service aborts if reached.
	require(!g_legit.has_target() && !g_legit.should_stop(), "legitbot can override active ragebot shot policy");
	settings::g_combat.m_legitbot.enabled.value = false;
	std::fill(std::begin(config.hitboxes.values), std::end(config.hitboxes.values), true);
	std::vector<rage::scan_hit> hits{head, body};
	auto best = g_rage.select_best(aim, hits, .001f);
	require(best.valid && best.hit.hitbox_index == 4 && best.hitchance >= .6f,
			"a failing lethal head shot must not block a viable body shot");
	hits.clear();
	hits.push_back(head);
	for (int i = 0; i < 12; ++i)
	{
		auto point = head;
		point.is_center = false;
		hits.push_back(point);
	}
	hits.push_back(body);
	best = g_rage.select_best(aim, hits, .001f);
	require(best.valid && best.hit.hitbox_index == 4,
			"lethal multipoints must not evict body centers before hitchance");
	settings::g_combat.m_ragebot.no_spread.value = true;
	best = g_rage.select_best(aim, hits, .001f);
	require(best.valid && best.hit.hitbox_index == 0, "no-spread must retain lethal target preference");
	settings::g_combat.m_ragebot.no_spread.value = false;
	hits.clear();
	for (int i = 0; i < 12; ++i)
	{
		auto center = head;
		center.hitbox_index = i;
		hits.push_back(center);
	}
	auto edge = body;
	edge.is_center = false;
	hits.push_back(edge);
	best = g_rage.select_best(aim, hits, .001f);
	require(best.valid && !best.hit.is_center && best.hitchance >= .6f,
			"many failing centers must not evict an exposed passing edge");
	auto cached = body;
	cached.cached_hitchance = .75f;
	cached.cached_inaccuracy = .001f;
	cached.cached_spread = aim.spread;
	cached.cached_hitbox_mask = rage_policy::selected_mask(config);
	require(g_rage.evaluate_hitchance(cached, aim, .001f) == .75f, "unchanged accuracy must reuse center hitchance");
	config.hitboxes.values[5] = false;
	require(g_rage.evaluate_hitchance(cached, aim, .001f) != .75f, "changed hitbox selection reused stale hitchance");
	config.hitboxes.values[5] = true;
	require(g_rage.evaluate_hitchance(cached, aim, .002f) != .75f, "changed accuracy must invalidate center hitchance");
	float fraction = 1;
	systems::hitboxes::entry box{};
	box.mins = {-2, -1, -1};
	box.maxs = {2, 1, 1};
	systems::bones::data box_bone{};
	box_bone.position = {100, 0, 0};
	box_bone.scale = 2;
	box_bone.rotation.z = std::sqrt(.5f);
	box_bone.rotation.w = std::sqrt(.5f);
	require(nw_rage::intersect(box, box_bone, {}, {200, 0, 0}, fraction) && std::abs(fraction - .49f) < .0001f,
			"scaled rotated box intersection failed");
	require(!nw_rage::intersect(box, box_bone, {0, 5, 0}, {200, 0, 0}, fraction),
			"rotated box accepted an outside ray");
	box.translation_only = true;
	require(nw_rage::intersect(box, box_bone, {}, {200, 0, 0}, fraction) && std::abs(fraction - .48f) < .0001f,
			"translation-only box incorrectly applied bone rotation");
	box.translation_only = false;
	box_bone.rotation.w = 4;
	require(!nw_rage::intersect(box, box_bone, {}, {200, 0, 0}, fraction), "invalid rotation accepted");
	require(nw_rage::capsule({}, {8192, 0, 0}, {5000, 0, 0}, {5000, 0, 0}, .1f, fraction) && fraction > .60f &&
				fraction < .62f,
			"long-distance small sphere lost its radius");
	require(!nw_rage::capsule({}, {8192, 0, 0}, {5000, .2f, 0}, {5000, .2f, 0}, .1f, fraction),
			"long-distance near miss became a hit");
	auto distant = head.hitbox;
	distant.index = 0;
	distant.hitgroup = 1;
	distant.radius = 4;
	shared::lagcomp::record distant_record{};
	distant_record.valid = true;
	distant_record.bone_count = 2;
	distant_record.bones[0].position = {5000, 0, 0};
	distant_record.bones[0].scale = 1;
	require(shared.calculate_hitchance({}, {}, distant, distant_record.bones[0], 0, 0) == 1,
			"zero-spread center must intersect");
	ctx.range = 1000;
	require(shared.calculate_hitchance({}, {}, distant, distant_record.bones[0], 0, 0) == 0,
			"zero spread bypassed weapon range");
	ctx.range = 8192;
	require(shared.calculate_hitchance({}, {0, 5, 0}, distant, distant_record.bones[0], 0, 0) == 0,
			"zero spread bypassed hitbox geometry");
	systems::hitboxes::set shapes{};
	shapes.count = 2;
	shapes.entries[0] = distant;
	shapes.entries[0].bone = 0;
	shapes.entries[1] = distant;
	shapes.entries[1].bone = 1;
	shapes.entries[1].index = 13;
	shapes.entries[1].hitgroup = 4;
	distant_record.bones[1] = distant_record.bones[0];
	distant_record.bones[1].position.x = 4900;
	require(shared.calculate_hitchance({}, {}, distant, distant_record.bones[0], 0, 0, 196, &distant_record, &shapes) ==
				0,
			"nearer arm counted as a head hit");
	distant_record.bones[1].position.y = 50;
	require(shared.calculate_hitchance({}, {}, distant, distant_record.bones[0], 0, 0, 196, &distant_record, &shapes) ==
				1,
			"unobstructed head was rejected");
	// Feet share leg hitgroups, but disabling feet must still exclude them from HC.
	auto leg = distant;
	leg.index = 7; leg.hitgroup = 7;
	shapes.entries[0] = leg;
	shapes.entries[1] = leg;
	shapes.entries[1].index = 11; shapes.entries[1].bone = 1;
	distant_record.bones[1].position = {4900, 0, 0};
	require(shared.calculate_hitchance({}, {}, leg, distant_record.bones[0], 0, 0, 196, &distant_record, &shapes,
			1u << 7) == 0, "disabled nearer foot counted toward leg hitchance");
	require(shared.calculate_hitchance({}, {}, leg, distant_record.bones[0], 0, 0, 196, &distant_record, &shapes,
			(1u << 7) | (1u << 11)) == 1, "selected foot/leg geometry was rejected");
	shapes.entries[0] = distant;
	shapes.entries[1] = distant;
	shapes.entries[1].index = 13; shapes.entries[1].bone = 1; shapes.entries[1].hitgroup = 4;
	float inaccuracy{}, current{};
	require(shared.query_accuracy(inaccuracy, current) && inaccuracy == .125f && current == .0625f &&
				memory::read<float>(ctx.weapon + 0x50) == .01f,
			"accuracy and spread must share an updated/restored state");
	trace_enabled = true;
	memory::write<std::uint8_t>(address(native_head) + 0x38, 1);
	shapes.count = 1;
	shapes.entries[0].descriptor = address(native_head);
	shared::penetration::run_context pen_ctx{};
	pen_ctx.target_pawn = target_pawn;
	pen_ctx.record = &distant_record;
	pen_ctx.hitboxes = shapes;
	pen_ctx.target_team = 3;
	pen_ctx.scales = {1, 1, 1, 1};
	pen_ctx.headshot_multiplier = 4;
	pen_ctx.armor_ratio = 1;
	const_cast<shared::penetration::weapon_data &>(shared.pen().get_weapon_data()) = {100, 2, .98f, 8192, 1, 4};
	shared::penetration::result impact{};
	require(shared.pen().run({}, {5000, 0, 0}, pen_ctx, 0x2222, 3, impact) && impact.damage == 200 &&
				impact.hitbox == 0 && impact.penetrated,
			"native high-half contact decoding or target damage failed");
	require(!shared.autowalling() && !shared.current_autowall_record(), "trace left resolver hook context active");
	wall_blocked = true;
	require(!shared.pen().run({}, {5000, 0, 0}, pen_ctx, 0x2222, 3, impact), "solid wall produced target damage");
	wall_blocked = false;
	invalid_contact = true;
	require(!shared.pen().run({}, {5000, 0, 0}, pen_ctx, 0x2222, 3, impact), "out-of-range native contact accepted");
	trace_enabled = false;
	invalid_contact = false;
	allocator_vtable[3] = reinterpret_cast<std::uintptr_t>(&free_trace);
	allocator_object = reinterpret_cast<std::uintptr_t>(allocator_vtable.data());
	allocator_export = reinterpret_cast<std::uintptr_t>(&allocator_object);
	std::array<std::byte, 64> overflow_segments{}, overflow_contacts{};
	{
		detail::trace_scope owned;
		owned.data.array_pointer = overflow_segments.data();
		owned.data.hit_array_pointer = overflow_contacts.data();
		owned.data.unknown4 = owned.data.hit_flags = 0;
	}
	require(trace_frees == 2, "trace overflow buffers were not both released");
	{
		detail::trace_scope borrowed;
		borrowed.data.array_pointer = overflow_segments.data();
		borrowed.data.hit_array_pointer = overflow_contacts.data();
		borrowed.data.unknown4 = static_cast<int>(0x80000000u);
		borrowed.data.hit_flags = 0x40000000;
	}
	require(trace_frees == 2, "trace released externally owned buffers");
	shared::shoot_history history{};
	history.m_count = 3;
	history.m_client_tick = 102;
	history.m_lerp_ticks_int = 2;
	history.m_entries[0] = {98, 0, {0, 0, 64}};
	history.m_entries[1] = {99, 0, {10, 0, 64}};
	history.m_entries[2] = {100, 0, {20, 0, 64}};
	const auto eye = history.get_candidates();
	require(eye.count == 1 && eye.entries[0].player_tick == 99 && eye.entries[0].player_frac > .99f &&
				eye.entries[0].player_frac < 1 && eye.entries[0].position.x > 19.99f && eye.entries[0].position.x < 20,
			"shot origin/time pair or newest exclusive boundary failed");
	std::cout << "NW-derived trace decoding, range/occlusion geometry, paired timing and accuracy regressions passed\n";
	std::cout << "Rage firing regressions passed\n";
	} catch (const std::exception &error) { std::cerr << error.what() << '\n'; return 1; }
}
