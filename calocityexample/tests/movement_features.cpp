// Run the movement entry points with command prediction unavailable as well as
// active. Pure physics tests alone do not catch early-return/input failures.
#include <core/settings.hpp>
#include <filesystem>
#include <mutex>
#include <shared_mutex>
#include <utilities/movement_prediction.hpp>
#define private public
#include <core/features/features.hpp>
#include <core/systems/systems.hpp>
#undef private
#include "../project/core/features/movement/impl/bunnyhop.cpp"
#include "../project/core/features/movement/impl/subtick_strafer.cpp"
#include "../project/core/features/combat/impl/misc.cpp"
#include <iostream>
#include <chrono>
#include <signatures/game_addresses.hpp>
#include <stdexcept>

namespace
{
void require(bool value, const char *text)
{
	if (!value)
		throw std::runtime_error(text);
}
template <class T> struct message
{
	std::array<std::byte, proto::message_impl_offset> header{};
	T value{};
};
struct representation
{
	int allocated{32};
	void *elements[32]{};
};
struct command_fixture
{
	systems::input::usercmd cmd{};
	message<proto::base_usercmd_pb> base{};
	message<proto::msg_qangle> angles{};
	std::array<message<proto::subtick_move_step>, 32> steps{};
	representation storage{};
	command_fixture()
	{
		cmd.command_number = 100;
		cmd.csgo_user_cmd.m_base = reinterpret_cast<proto::base_usercmd_pb *>(&base);
		base.value.m_viewangles = reinterpret_cast<proto::msg_qangle *>(&angles);
		base.value.m_subtick_moves.m_total_size = 32;
		base.value.m_subtick_moves.m_rep =
			reinterpret_cast<proto::repeated_ptr_field<proto::subtick_move_step>::rep_t *>(&storage);
		for (int i = 0; i < 32; ++i)
			storage.elements[i] = &steps[i];
	}
	void reset()
	{
		systems::g_input.desubtick(&cmd);
	}
};
std::array<std::byte, 1024> pawn{}, movement{}, controller{}, identity{};
template <class T> std::uintptr_t addr(T &value)
{
	return reinterpret_cast<std::uintptr_t>(value.data());
}
std::array<c_convar, 10> variables{};
const std::array<std::uint32_t, 10> names{
	"sv_autobunnyhopping"_hash,	 "sv_jump_spam_penalty_time"_hash,	"sv_airaccelerate"_hash,
	"sv_air_max_wishspeed"_hash, "sv_quantize_movement_input"_hash, "sv_maxspeed"_hash,
	"sv_gravity"_hash,			 "sv_staminarecoveryrate"_hash,		"sv_enablebunnyhopping"_hash,
	"sv_standable_normal"_hash};
float landing_fraction = 1;
int world_tick = 100;
void from_global(int *out, int tick, std::uint32_t world)
{
	require(tick == 100 && world == 7, "wrong fallback jump world/clock");
	*out = world_tick;
}
void reset_features(bool grounded)
{
	using namespace features::movement;
	g_bhop = {};
	g_subtick_strafer = {};
	g_jumpbug.m_active_this_tick = false;
	features::combat::g_shared.ctx() = {}; // Movement must work without weapon data.
	features::combat::g_rage.m_firing_this_tick = false;
	features::combat::g_rage.m_should_stop = false;
	features::combat::g_rage.m_air_stop = false;
	features::combat::g_rage.m_air_stop_requested = false;
	features::misc::g_projectile_trajectory.m_needs_air_stop = false;
	systems::g_prediction.m_command_prepared = false;
	systems::g_prediction.m_command_active = false;
	auto &pre = systems::g_prediction.m_prestate;
	pre = {};
	pre.flags = grounded ? cstypes::entity_flags::on_ground : 0;
	pre.networked_velocity = {250, 0, -20};
	pre.surface_friction = 1;
	pre.movement_buttons = cstypes::command_buttons::in_jump;
	settings::g_movement.bhop.value = true;
	settings::g_movement.airstrafe.value = true;
	settings::g_movement.subtick_strafer.value = false;
	settings::g_combat.m_ragebot.enabled.value = true;
	variables[0].m_value.i1 = false;
	variables[1].m_value.fl = .1f;
	variables[4].m_value.i1 = false;
	memory::write<std::uint8_t>(addr(pawn) + 0x10, 2); // walk
	memory::write<int>(addr(movement) + 0x80, 80);
	memory::write<float>(addr(movement) + 0x84, 0);
}
void check_jump(const command_fixture &fixture, float when)
{
	require(features::movement::g_bhop.jumped_this_command(), "jump was not registered");
	const auto &moves = fixture.base.value.m_subtick_moves;
	require(moves.size() >= 2, "missing jump release/press");
	const auto up = proto::impl_ptr<proto::subtick_move_step>(moves.m_rep->elements[0]);
	const auto down = proto::impl_ptr<proto::subtick_move_step>(moves.m_rep->elements[1]);
	require(up->button() == 2 && !up->pressed() && down->button() == 2 && down->pressed() &&
				std::abs(up->when() - when) < .0001f && up->when() == down->when(),
			"incorrect jump transitions/time");
}
// Replay the emitted movement rather than the strafer's private simulated
// velocity. Anti-aim must only change command coordinates, never W's world path.
math::vector3 held_w_jump(float command_yaw, bool quantized, bool auto_strafe, bool animated = false)
{
	using namespace features::movement;
	using namespace cstypes::command_buttons;
	reset_features(true);
	settings::g_movement.airstrafe.value = auto_strafe;
	settings::g_movement.subtick_strafer.value = !auto_strafe;
	variables[4].m_value.i1 = quantized;
	command_fixture test;
	class features::combat::misc::antiaim antiaim;
	if (animated) command_yaw = antiaim.get_yaw({}, 100);
	math::vector3 velocity{250, 0, 0}, position{};
	constexpr float radians = std::numbers::pi_v<float> / 180;
	float forward = std::cos(command_yaw * radians), left = -std::sin(command_yaw * radians);
	if (std::abs(forward) < .001f) forward = 0;
	if (std::abs(left) < .001f) left = 0;
	std::uintptr_t previous_buttons = in_jump | (forward > 0 ? in_forward : forward < 0 ? in_back : 0) |
		(left > 0 ? in_moveleft : left < 0 ? in_moveright : 0);
	float friction = 1;
	for (int tick = 0; tick < 40; ++tick)
	{
		if (animated) command_yaw = antiaim.get_yaw({}, 100 + tick);
		auto &pre = systems::g_prediction.m_prestate;
		pre.flags = tick == 0 ? cstypes::entity_flags::on_ground : 0;
		pre.networked_velocity = velocity;
		pre.last_movement_impulses = {forward, left, 0};
		pre.movement_buttons = previous_buttons;
		pre.surface_friction = friction;
		// Exercise repeated edits too. Each native edit starts from held W.
		for (int edit = 0; edit < 2; ++edit)
		{
			test.reset();
			test.cmd.command_number = 100 + tick;
			test.cmd.buttons = {};
			test.cmd.buttons.value = in_jump | in_forward;
			test.cmd.buttons.value_changed = tick == 0 ? in_jump | in_forward : 0;
			test.base.value.set_forwardmove(1);
			test.base.value.set_leftmove(0);
			test.angles.value.set_y(command_yaw);
			const auto input_buttons = test.cmd.buttons.value; // Same capture point as CreateMove.
			antiaim.m_old_angles = {};
			antiaim.m_modified_angles = {animated ? antiaim.get_pitch(0, 100 + tick) : 89, command_yaw, 0};
			antiaim.m_should_correct = true;
			antiaim.correct_movement(&test.cmd);
			if (tick == 0 && command_yaw == 180)
				require((test.cmd.buttons.value & in_back) && !(test.cmd.buttons.value & in_forward),
						"anti-aim regression did not reproduce W-to-back command correction");
			g_bhop.before_prediction(&test.cmd);
			g_subtick_strafer.on_create_move(&test.cmd, input_buttons);
			require(g_subtick_strafer.handled_this_tick() && g_subtick_strafer.m_last_pressed == in_forward,
					"held W was replaced by anti-aim/generated strafe direction");
			require(test.base.value.subtick_moves_size() <= 31 && (test.cmd.buttons.value & in_jump),
					"W regression lost jump intent or exceeded the subtick budget");
		}
		float yaw = command_yaw;
		const auto &base = test.base.value;
		for (int i = 0; i < base.subtick_moves_size(); ++i)
		{
			const auto step = proto::impl_ptr<proto::subtick_move_step>(base.m_subtick_moves.m_rep->elements[i]);
			forward += step->m_analog_forward_delta;
			left += step->m_analog_left_delta;
			yaw += step->m_yaw_delta;
			if (step->button() == in_jump && step->pressed()) velocity.z = 240;
			const auto next_when = i + 1 < base.subtick_moves_size() ?
				proto::impl_ptr<proto::subtick_move_step>(base.m_subtick_moves.m_rep->elements[i + 1])->when() : 1.f;
			const auto dt = (std::nearbyint(next_when * 64) - std::nearbyint(step->when() * 64)) / 4096.f;
			if (dt <= 0) continue;
			const auto cy = std::cos(yaw * radians), sy = std::sin(yaw * radians);
			auto wx = cy * forward - sy * left, wy = sy * forward + cy * left;
			const auto length = std::hypot(wx, wy);
			require(std::isfinite(length) && length > .9f, "held W emitted zero/non-finite air movement");
			wx /= length; wy /= length;
			const auto wishspeed = std::min(250.f, 250.f * length);
			const auto add = std::min(wishspeed, 30.f) - velocity.x * wx - velocity.y * wy;
			if (add > 0) {
				const auto gain = std::min(12.f * wishspeed * friction * dt, add);
				velocity.x += wx * gain; velocity.y += wy * gain;
			}
			velocity.z -= 800 * dt;
			friction = velocity.z > 0 && velocity.z <= 140 ? .25f : 1.f;
			position += velocity * dt;
		}
		previous_buttons = test.cmd.buttons.value;
		require(velocity.x > 240, "holding W braked/reversed forward air movement");
	}
	return position;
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
namespace xdraw
{
void draw_list::polyline_gradient(std::span<const float>, std::span<const color>, bool, float, bool) { std::abort(); }
draw_list &get_glow(layer) { std::abort(); }
}
namespace interfaces
{
c_convar *c_engine_cvar::find(std::uint32_t hash)
{
	for (std::size_t i = 0; i < names.size(); ++i)
		if (names[i] == hash)
			return &variables[i];
	throw std::runtime_error("unexpected movement convar");
}
} // namespace interfaces
namespace memory
{
std::uintptr_t resolve_signature(const signatures::signature_t &signature)
{
	if (&signature == &patterns::prediction_from_global)
		return reinterpret_cast<std::uintptr_t>(&from_global);
	throw std::runtime_error("unexpected native call or arena allocation");
}
} // namespace memory
namespace systems
{
math::vector2 view::project(const math::vector3 &) { std::abort(); }
tracing::result tracing::trace(const math::vector3 &, const math::vector3 &, std::uintptr_t, std::uintptr_t, std::uint8_t) const
{
	std::abort();
}
std::uintptr_t entities::lookup(std::uint32_t) const
{
	std::abort();
}
std::uint32_t schemas::lookup(const char *type, std::uint32_t field)
{
	switch (field)
	{
	case "m_nActualMoveType"_hash:
		require(std::string_view(type) == "C_BaseEntity", "incorrect move-type schema class");
		return 0x10;
	case "m_pMovementServices"_hash:
		return 0x18;
	case "m_flMaxspeed"_hash:
		return 0x30;
	case "m_flActualGravityScale"_hash:
		return 0x38;
	case "m_nTickBase"_hash:
		return 0x40;
	case "m_pEntity"_hash:
		return 0x48;
	case "m_ModernJump"_hash:
		return 0x80;
	case "m_nLastActualJumpPressTick"_hash:
		return 0;
	case "m_flLastActualJumpPressFrac"_hash:
		return 4;
	case "m_flDuckAmount"_hash:
		return 0xa0;
	case "m_Collision"_hash:
		return 0x100;
	case "m_vecMins"_hash:
		return 0;
	case "m_vecMaxs"_hash:
		return 12;
	default:
		throw std::runtime_error("unexpected movement schema");
	}
}
std::uint64_t tracing::player_trace_mask(std::uintptr_t) const
{
	return 1;
}
tracing::player_movement_filter tracing::make_player_movement_filter(std::uintptr_t, std::uintptr_t, std::uint8_t) const
{
	return {};
}
tracing::result tracing::trace_player_bbox(const math::vector3 &, const math::vector3 &, const bbox_collision &,
										   const player_movement_filter &, std::uintptr_t) const
{
	tracing::result result{};
	result.fraction = landing_fraction;
	result.normal.z = 1;
	return result;
}
} // namespace systems

int main()
{
	using namespace features::movement;
	try
	{
		systems::g_local.m_snapshot.pawn = addr(pawn);
		systems::g_local.m_snapshot.controller = addr(controller);
		systems::g_local.m_snapshot.is_alive = true;
		memory::write(addr(pawn) + 0x18, addr(movement));
		memory::write(addr(pawn) + 0x48, addr(identity));
		memory::write<int>(addr(controller) + 0x40, 100);
		memory::write<std::uint32_t>(addr(identity) + 0x38, 7);
		memory::write<float>(addr(movement) + 0x30, 250);
		memory::write<float>(addr(pawn) + 0x38, 1);
		memory::write<math::vector3>(addr(pawn) + 0x100, {-16, -16, 0});
		memory::write<math::vector3>(addr(pawn) + 0x10c, {16, 16, 72});
		variables[2].m_value.fl = 12;
		variables[3].m_value.fl = 30;
		variables[5].m_value.fl = 320;
		variables[6].m_value.fl = 800;
		variables[7].m_value.fl = 60;
		variables[9].m_value.fl = .7f;
		for (bool quantized : {false, true})
		for (float yaw : {0.f, 90.f, 180.f, -135.f})
		for (float vertical : {175.f, 6.f})
		for (float speed : {0.f, 5.f, 90.f, 250.f}) {
			using namespace cstypes::command_buttons;
			reset_features(false);
			variables[4].m_value.i1 = quantized;
			auto& pre = systems::g_prediction.m_prestate;
			pre.networked_velocity = {speed * .8f, speed * .6f, vertical};
			pre.surface_friction = vertical == 6 ? .25f : 1.f;
			pre.last_movement_impulses = {1, 0, 0};
			pre.movement_buttons = in_jump | in_forward;
			auto& weapon_ctx = features::combat::g_shared.ctx();
			weapon_ctx.item_def_idx = cstypes::item_definition_index::weapon_ssg_08;
			weapon_ctx.weapon_max_speed = 250;
			features::combat::g_rage.m_air_stop = features::combat::g_rage.m_should_stop = true;
			command_fixture air;
			air.angles.value.set_y(yaw);
			air.cmd.buttons.value = in_jump | in_forward;
			const auto moves = air.base.value.mutable_subtick_moves();
			auto step = systems::g_input.acquire_subtick_step(moves);
			step->set_button(in_jump); step->set_pressed(true); step->set_when(0);
			step = systems::g_input.acquire_subtick_step(moves);
			step->set_button(in_attack); step->set_pressed(false); step->set_when(.5f);
			for (int i = 0; i < 24; ++i) {
				step = systems::g_input.acquire_subtick_step(moves);
				step->set_when(i / 32.f); step->set_analog_left_delta(.1f); step->set_yaw_delta(1);
			}
			for (int edit = 0; edit < 3; ++edit) {
				features::combat::g_misc.autostop().on_create_move(&air.cmd);
				require(moves->size() >= 3 && moves->size() <= 4, "air stop retained strafe samples or accumulated edits");
				int jump_events{}, attack_events{};
				float forward = 1, left = 0, angle = yaw;
				math::vector3 velocity = pre.networked_velocity;
				for (int i = 0; i < moves->size(); ++i) {
					const auto s = moves->mutable_at(i);
					if (s->button() == in_jump && s->pressed()) ++jump_events;
					if (s->button() == in_attack && !s->pressed()) ++attack_events;
					forward += s->m_analog_forward_delta; left += s->m_analog_left_delta; angle += s->m_yaw_delta;
					const float end = i + 1 < moves->size() ? moves->mutable_at(i + 1)->when() : 1;
					const auto dt = (end - s->when()) * cstypes::tick_interval;
					if (dt <= 0) continue;
					const auto radians = angle * std::numbers::pi_v<float> / 180;
					const auto wx = forward * std::cos(radians) - left * std::sin(radians);
					const auto wy = forward * std::sin(radians) + left * std::cos(radians);
					const auto length = std::hypot(wx, wy);
					if (length > .0001f) {
						const auto friction = vertical == 6 && s->when() < 31.f / 64 ? .25f : 1.f;
						const auto gain = std::min(12.f * 250.f * length * friction * dt, std::min(30.f, 250.f * length) - (velocity.x * wx + velocity.y * wy) / length);
						if (gain > 0) { velocity.x += wx / length * gain; velocity.y += wy / length * gain; }
					}
				}
				require(jump_events == 1 && attack_events == 1 && (air.cmd.buttons.value & in_jump), "air brake discarded jump/attack events");
				require((speed > 84.15f ? velocity.length_2d() < speed : std::abs(velocity.length_2d() - speed) < .001f) &&
					velocity.x * pre.networked_velocity.x + velocity.y * pre.networked_velocity.y >= -.01f && velocity.z == vertical,
					"air brake accelerated/reversed horizontal motion or modified vertical velocity");
				if (speed < 84.15f) require(air.base.value.forwardmove() == 0 && air.base.value.leftmove() == 0,
					"air stop did not hold neutral input below accurate speed");
				require(std::abs(forward - air.base.value.forwardmove()) < .0001f && std::abs(left - air.base.value.leftmove()) < .0001f,
					"air stop subticks disagree with final command input");
			}
		}
		// Button changes must retain native toggle/scroll semantics and other keys.
		{
			using namespace cstypes::command_buttons;
			systems::input::in_button_state buttons{};
			buttons.value = in_jump | in_attack;
			buttons.set_button(in_forward, true);
			require((buttons.value & in_forward) && (buttons.value_changed & in_forward) && !(buttons.value_scroll & in_forward),
					"new movement press did not update button transition state");
			buttons.set_button(in_forward, false);
			require(!(buttons.value & in_forward) && !(buttons.value_changed & in_forward) && (buttons.value_scroll & in_forward),
					"movement release lost same-command press/release state");
			buttons.set_button(in_forward, true);
			require((buttons.value & in_forward) && (buttons.value_changed & in_forward) && (buttons.value_scroll & in_forward) &&
					(buttons.value & (in_jump | in_attack)) == (in_jump | in_attack),
					"movement rewrite lost jump/attack or repeated button transitions");
		}
		for (bool auto_strafe : {false, true})
		for (bool quantized : {false, true})
		{
			const auto baseline = held_w_jump(0, quantized, auto_strafe);
			require(baseline.x > 150, "held W did not advance through a full jump");
			for (float yaw : {90.f, 180.f, -90.f}) {
				const auto rotated = held_w_jump(yaw, quantized, auto_strafe);
				require(std::abs(rotated.x - baseline.x) < .05f && std::abs(rotated.y - baseline.y) < .05f,
						"anti-aim changed held-W jump trajectory");
			}
		}
		{
			auto& cfg = settings::g_combat.m_antiaim;
			using aa = settings::combat::antiaim;
			cfg.auto_yaw_adjust.value = false;
			cfg.yaw_offset = 47;
			cfg.pitch = aa::pitch_mode::jitter;
			cfg.pitch_jitter_min = -65; cfg.pitch_jitter_max = 42; cfg.pitch_jitter_interval = 3;
			cfg.yaw_jitter_range = 80; cfg.yaw_jitter_interval = 3; cfg.spin_speed = -330;
			for (bool auto_strafe : {false, true})
			for (bool quantized : {false, true}) {
				const auto baseline = held_w_jump(0, quantized, auto_strafe);
				for (auto mode : {aa::yaw_modifier_mode::centered_jitter, aa::yaw_modifier_mode::random_jitter,
					aa::yaw_modifier_mode::spin}) {
					cfg.yaw_modifier = mode;
					const auto animated = held_w_jump(0, quantized, auto_strafe, true);
					require(std::abs(animated.x - baseline.x) < .05f && std::abs(animated.y - baseline.y) < .05f,
							"yaw offset/jitter/spin or pitch jitter changed held-W jump trajectory");
				}
			}
			cfg.pitch = aa::pitch_mode::down; cfg.yaw_offset = 0;
			cfg.yaw_modifier = aa::yaw_modifier_mode::none; cfg.auto_yaw_adjust.value = true;
		}
		reset_features(true);
		command_fixture test;
		test.cmd.buttons.value = cstypes::command_buttons::in_jump;
		g_bhop.before_prediction(&test.cmd);
		check_jump(test, 0);
		g_subtick_strafer.on_create_move(&test.cmd);
		require(g_subtick_strafer.handled_this_tick() && test.base.value.subtick_moves_size() == 26,
				"fallback takeoff did not strafe without a weapon context");
		g_bhop.on_create_move(&test.cmd);
		require(test.base.value.subtick_moves_size() == 26, "post-prediction bhop duplicated the jump");
		test.reset();
		g_bhop.before_prediction(&test.cmd);
		check_jump(test, 0);
		require(test.base.value.subtick_moves_size() == 2, "repeated command retained old movement");

		reset_features(true);
		test.reset();
		memory::write<int>(addr(movement) + 0x80, 94); // .1 s penalty leaves 26/64 this command.
		g_bhop.before_prediction(&test.cmd);
		check_jump(test, 26.f / 64);
		g_subtick_strafer.on_create_move(&test.cmd);
		for (int i = 2; i < test.base.value.subtick_moves_size(); ++i)
			require(test.base.value.mutable_subtick_moves(i)->when() >= 26.f / 64,
					"strafe preceded fractional takeoff");

		reset_features(true);
		test.reset();
		memory::write<int>(addr(movement) + 0x80, 100);
		g_bhop.before_prediction(&test.cmd);
		require(!g_bhop.jumped_this_command() && test.base.value.subtick_moves_size() == 0, "jump cooldown ignored");

		for (bool auto_strafe : {false, true})
			for (bool quantized : {false, true})
			{
				reset_features(false);
				test.reset();
				settings::g_movement.airstrafe.value = auto_strafe;
				settings::g_movement.subtick_strafer.value = !auto_strafe;
				variables[4].m_value.i1 = quantized;
				test.cmd.buttons.value = cstypes::command_buttons::in_jump;
				g_bhop.before_prediction(&test.cmd);
				g_subtick_strafer.on_create_move(&test.cmd);
				require(g_subtick_strafer.handled_this_tick() && test.base.value.subtick_moves_size() == 24,
						"air strafe toggle/quantized mode failed");
			}
		// Sweep the entire takeoff grid: every emitted sample must advance native
		// prediction, including jumps in the last 1/64 of a command.
		for (int fraction = 0; fraction < 64; ++fraction)
		{
			reset_features(true);
			test.reset();
			test.cmd.buttons.value = cstypes::command_buttons::in_jump;
			systems::g_prediction.m_command_prepared = true;
			systems::g_prediction.m_prestate.next_jump_fraction = float(fraction) / 64;
			g_bhop.before_prediction(&test.cmd);
			g_subtick_strafer.on_create_move(&test.cmd);
			check_jump(test, float(fraction) / 64);
			const auto &base = test.base.value;
			require(g_subtick_strafer.handled_this_tick() &&
					base.subtick_moves_size() <= 2 + std::min(29, 64 - fraction),
					"fractional takeoff exceeded the useful sample budget");
			int previous = fraction - 1;
			for (int i = 2; i < base.subtick_moves_size(); ++i)
			{
				const auto when = proto::impl_ptr<proto::subtick_move_step>(base.m_subtick_moves.m_rep->elements[i])->when();
				const auto boundary = int(std::nearbyint(when * 64));
				require(boundary > previous && boundary < 64, "duplicate/zero-duration takeoff sample");
				previous = boundary;
			}
		}
		// Existing events and the reserved shot slot still limit a crowded command.
		reset_features(false);
		test.reset();
		for (int i = 0; i < 30; ++i)
		{
			const auto step = systems::g_input.acquire_subtick_step(test.base.value.mutable_subtick_moves());
			step->set_button(cstypes::command_buttons::in_attack);
			step->set_pressed(i % 2 == 0);
			step->set_when(.5f);
		}
		g_subtick_strafer.on_create_move(&test.cmd);
		require(g_subtick_strafer.handled_this_tick() && test.base.value.subtick_moves_size() == 31,
				"crowded command lost its shot reservation");
		int attacks{};
		for (int i = 0; i < test.base.value.subtick_moves_size(); ++i)
			if (test.base.value.mutable_subtick_moves(i)->button() == cstypes::command_buttons::in_attack) ++attacks;
		require(attacks == 30, "strafe overwrote existing attack transitions");
		// Retained attacks are intentional; remove them before unrelated cases.
		test.base.value.m_subtick_moves.clear();
		reset_features(true);
		test.reset();
		settings::g_movement.bhop.value = false;
		systems::g_prediction.m_prestate.movement_buttons = 0;
		g_bhop.before_prediction(&test.cmd);
		g_subtick_strafer.on_create_move(&test.cmd);
		require(g_bhop.jumped_this_command() && g_subtick_strafer.handled_this_tick(),
				"manual takeoff could not strafe with bhop disabled");

		reset_features(false);
		test.reset();
		landing_fraction = .5f;
		g_bhop.before_prediction(&test.cmd);
		g_bhop.on_create_move(&test.cmd);
		check_jump(test, .5f);
		landing_fraction = 1;
		reset_features(false);
		test.reset();
		systems::g_prediction.m_command_prepared = true;
		systems::g_prediction.m_command_active = true;
		auto &pre = systems::g_prediction.m_prestate;
		pre.command_tick = 100;
		pre.ground_tick = -1;
		pre.landed_tick = 100;
		pre.landed_fraction = .375f;
		g_bhop.before_prediction(&test.cmd);
		g_bhop.on_create_move(&test.cmd);
		check_jump(test, .375f);

		reset_features(true);
		test.reset();
		systems::g_prediction.m_command_prepared = true;
		systems::g_prediction.m_prestate.next_jump_fraction = .25f;
		g_bhop.before_prediction(&test.cmd);
		check_jump(test, .25f);
		g_subtick_strafer.on_create_move(&test.cmd);
		require(g_subtick_strafer.handled_this_tick(), "prepared fractional takeoff skipped strafe");

		reset_features(true);
		test.reset();
		test.cmd.buttons.value = 0;
		g_bhop.before_prediction(&test.cmd);
		g_subtick_strafer.on_create_move(&test.cmd);
		require(!g_bhop.jumped_this_command() && !g_subtick_strafer.handled_this_tick(),
				"grounded command strafed without jumping");
		reset_features(true);
		test.reset();
		test.cmd.buttons.value = cstypes::command_buttons::in_jump;
		variables[0].m_value.i1 = true;
		g_bhop.before_prediction(&test.cmd);
		g_subtick_strafer.on_create_move(&test.cmd);
		require(g_bhop.jumped_this_command() && g_subtick_strafer.handled_this_tick() &&
					test.base.value.mutable_subtick_moves(0)->button() == 0,
				"server autobhop generated duplicate jump events");

		reset_features(false);
		test.reset();
		test.cmd.buttons.value = cstypes::command_buttons::in_jump | cstypes::command_buttons::in_sprint;
		g_subtick_strafer.on_create_move(&test.cmd);
		require(!g_subtick_strafer.handled_this_tick(), "shift stop was ignored");
		test.cmd.buttons.value = cstypes::command_buttons::in_jump;
		features::combat::g_rage.m_firing_this_tick = true;
		g_subtick_strafer.on_create_move(&test.cmd);
		require(!g_subtick_strafer.handled_this_tick(), "shot priority was ignored");
		reset_features(true);
		test.reset();
		memory::write<std::uint8_t>(addr(pawn) + 0x10, cstypes::move_type::ladder);
		g_bhop.before_prediction(&test.cmd);
		g_subtick_strafer.on_create_move(&test.cmd);
		systems::g_prediction.m_command_active = true;
		systems::g_prediction.m_prestate.command_tick = 100;
		systems::g_prediction.m_prestate.ground_tick = 100;
		g_bhop.on_create_move(&test.cmd);
		require(!g_bhop.jumped_this_command() && !g_subtick_strafer.handled_this_tick(),
				"ladder generated jump/strafe");
		reset_features(true);
		test.reset();
		constexpr int edits = 100000;
		const auto started = std::chrono::steady_clock::now();
		std::size_t total_steps{};
		for (int edit = 0; edit < edits; ++edit)
		{
			test.reset();
			test.cmd.buttons.value = cstypes::command_buttons::in_jump;
			g_bhop.before_prediction(&test.cmd);
			g_subtick_strafer.on_create_move(&test.cmd);
			total_steps += test.base.value.subtick_moves_size();
		}
		const auto elapsed = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - started).count();
		check_jump(test, 0);
		require(g_subtick_strafer.handled_this_tick(), "repeated jump edits stopped strafing");
		require(total_steps == edits * 26ull, "repeated jump edits accumulated or overproduced samples");
		std::cout << "Production jump/strafe: " << edits << " edits, " << total_steps << " steps, "
				  << elapsed << " ms (native prediction substituted)\n";
		std::cout << "PASS: movement entry points, prediction fallback, repeated bhop, jump cooldown, "
					 "fractional/manual takeoff, both strafers and shot/ladder priority\n";
	}
	catch (const std::exception &error)
	{
		std::cerr << error.what() << '\n';
		return 1;
	}
}
