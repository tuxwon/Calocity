#include <utilities/shot_tracking.hpp>
#include <utilities/air_stop.hpp>
#include <iostream>
#include <stdexcept>
#include <string_view>
#include <vector>

namespace xui::binds { void register_setting(setting*) {} }
namespace {
void require(bool value, const char* message) { if (!value) throw std::runtime_error(message); }
struct shot {
	std::uint64_t id{};
	int command_number{};
	std::uintptr_t victim_pawn{100}, victim_controller{200};
	float time{10}, fire_time{}, impact_time{}, predicted_inaccuracy{}, predicted_spread{};
	math::vector3 shoot_position{}, server_shoot_position{}, aim_angle{}, impact_position{};
	bool server_confirmed{}, impact_confirmed{}, server_shoot_position_confirmed{}, resolved{}, miss_reported{};
};
struct log_entry { std::uint64_t shot_id{}; bool is_miss{}; };
void ack(shot& value, float now) { value.server_confirmed = true; value.fire_time = now; }
}
int main() {
	try {
		using namespace shot_tracking;
		std::vector<shot> shots(2);
		shots[0].id = 1; shots[0].command_number = 100;
		shots[1].id = 2; shots[1].command_number = 101; shots[1].time = 10.1f;
		require(match_command(shots, 100) == 0 && match_command(shots, 0) == no_match, "command re-edit identity");
		require(match_fire(shots, 10.1f) == 0, "fire acknowledgement order");
		ack(shots[0], 10.1f);
		require(match_fire(shots, 10.1f) == 1, "second fire acknowledgement order");
		auto index = match_impact(shots, 1, 10.1f, {50, 0, 0});
		require(index == 0, "first impact pairing"); record_impact(shots[index], {50, 0, 0}, 10.1f);
		index = match_impact(shots, 1, 10.1f, {150, 0, 0});
		require(index == 0, "penetration impact consumed the next queued command");
		record_impact(shots[index], {150, 0, 0}, 10.1f); record_impact(shots[index], {70, 0, 0}, 10.1f);
		require(shots[0].impact_position.x == 150 && !shots[1].impact_confirmed, "farthest penetration endpoint was lost");
		require(match_impact(shots, 1, 10.1f, {0, 100, 0}) == 0, "acknowledged wide miss was discarded by the angle gate");
		require(match_impact(shots, 1, 10.2f, {0, 100, 0}) == no_match, "expired active impact batch accepted an unrelated impact");
		require(!reportable(shots[0], 10.5f) && reportable(shots[0], 11.2f) && !reportable(shots[1], 12), "unconfirmed/premature miss reporting");
		{
			std::vector<shot> missing_fire(2);
			missing_fire[0].id = 10; missing_fire[1].id = 11;
			index = match_impact(missing_fire, 0, 10.1f, {50, 0, 0});
			require(index == 0, "impact-only shot did not match");
			record_impact(missing_fire[index], {50, 0, 0}, 10.1f);
			require(match_impact(missing_fire, 10, 10.1f, {150, 0, 0}) == 0,
				"penetration without weapon_fire consumed another command");
			require(reportable(missing_fire[0], 11.2f), "missing weapon_fire suppressed a proven missed bullet");
			require(match_impact(missing_fire, 10, 10.2f, {150, 0, 0}) == 1,
				"stale active impact consumed the next bullet without weapon_fire");
			require(match_fire(missing_fire, 10.2f) == 1, "old impact-only bullet consumed a later fire acknowledgement");
			require(match_fire(missing_fire, 10.1f) == 0, "reordered fire after impact was discarded");
			require(!reportable(missing_fire[1], 11.2f), "unacknowledged command fabricated a miss");
			ack(missing_fire[1], 10.2f);
			require(reportable(missing_fire[1], 11.3f), "missing bullet_impact suppressed an acknowledged miss");
			require(!recent(missing_fire[1], 14) && reportable(missing_fire[1], 14),
				"a stalled result check silently lost an expired acknowledged miss");
			std::vector<log_entry> late_logs{{10, true}, {11, true}};
			resolve_hurt(missing_fire[0], late_logs); resolve_hurt(missing_fire[1], late_logs);
			require(late_logs.empty() && !reportable(missing_fire[0], 12) && !reportable(missing_fire[1], 12),
				"partial event streams bypassed confirmed-hit cancellation");
		}
		// A first miss followed by a hit must resolve the current fire event.
		ack(shots[1], 10.2f); record_impact(shots[1], {150, 0, 0}, 10.2f);
		index = match_hurt(shots, 2, 10.2f, 100, 200);
		require(index == 1, "an earlier miss consumed the later bullet's hurt");
		std::vector<log_entry> logs{{1, true}, {2, true}, {2, false}};
		require(resolve_hurt(shots[index], logs) && !reportable(shots[index], 12), "confirmed hit still reportable as miss");
		require(logs.size() == 2 && logs[0].shot_id == 1 && !logs[1].is_miss, "late hurt did not retract only its own miss");
		require(!resolve_hurt(shots[index], logs), "repeated hurt generated repeated resolver feedback");
		shots[0].miss_reported = true;
		index = match_hurt(shots, 0, 11.5f, 0, 200);
		require(index == 0 && resolve_hurt(shots[index], logs) && logs.size() == 1, "late/death hurt lost controller identity");
		require(recent(shots[0], 13) && !recent(shots[0], 13.2f), "late result retention boundary");
		std::vector<shot> early(1); early[0].id = 3;
		require(match_hurt(early, 0, 10, 100, 200) == 0, "hurt before impact/ack was discarded");
		resolve_hurt(early[0], logs); ack(early[0], 10);
		require(match_impact(early, 3, 10, {100, 0, 0}) == 0 && !reportable(early[0], 12), "impact after hurt resurrected a miss");

		geometry saved{}; saved.valid = true;
		saved.hitbox.index = 0; saved.hitbox.bone = 80; saved.hitbox.hitgroup = 1;
		saved.hitbox.mins = {-2, -2, -2}; saved.hitbox.maxs = {2, 2, 2};
		saved.bone.position = {100, 0, 90}; saved.bone.scale = 1; saved.bone.rotation.w = 1;
		const math::vector3 origin{0, 0, 90};
		const auto reason = [&](const geometry& shape, math::vector3 impact, math::vector3 aim = {}) {
			return std::string_view(deviation(shape, origin, impact, aim, .01f, .01f));
		};
		require(reason(saved, {200, 0, 90}) == "unknown", "jumping high-index snapshot falsely called occluded");
		auto live_bone = saved.bone; live_bone.position += math::vector3{200, 0, 150};
		require(reason(saved, {200, 0, 90}) == "unknown", "live high-velocity pose contaminated saved geometry");
		require(reason(saved, {50, 0, 90}) == "occlusion", "actual blocking impact not recognized");
		require(reason(saved, {200, 6, 90}) == "spread", "spread miss mislabeled occlusion");
		require(reason(saved, {0, 200, 90}) == "impact mismatch", "wrong bullet classified as occlusion");
		require(reason(saved, {200, 0, 90}, {0, 90, 0}) == "impact mismatch", "inconsistent aim accepted");
		auto invalid = saved; invalid.valid = false;
		require(reason(invalid, {50, 0, 90}) == "unknown", "missing geometry fabricated occlusion");
		saved.hitbox.translation_only = true; saved.bone.rotation = {}; saved.bone.scale = 3;
		require(reason(saved, {96, 0, 90}) == "unknown", "scaled translation-only hitbox boundary ignored");
		saved.hitbox.radius = 4; saved.hitbox.shape_type = 1;
		require(reason(saved, {100, 0, 90}) == "unknown" && reason(saved, {50, 0, 90}) == "occlusion", "capsule/sphere snapshot geometry");

		for (int flag = 0; flag < 5; ++flag) {
			require(!air_stop::should_brake(flag != 0, flag != 1, flag == 2, flag != 3, flag != 4, flag == 5, 250), "air brake eligibility leaked");
		}
		require(air_stop::should_brake(true, true, false, true, true, false, 250) &&
			air_stop::should_brake(true, true, false, true, true, true, 0), "Scout air stop must retain neutral ownership at low speed/viable HC");
		for (bool quantized : {false, true})
		for (float speed : {1.1f, 5.f, 100.f, 300.f})
		for (float yaw : {0.f, 90.f, -90.f, 180.f}) {
			const math::vector3 velocity{speed * .8f, speed * .6f, 190};
			const auto brake = air_stop::counter_move(velocity, yaw, 250, 12, 1, quantized);
			require(brake.valid && brake.velocity.z == velocity.z && brake.velocity.length_2d() <= speed + .001f &&
				brake.velocity.x * velocity.x + brake.velocity.y * velocity.y >= -.01f, "air braking reversed/accelerated motion or changed gravity");
		}
		require(!air_stop::counter_move({250, 0, 1}, 0, 250, 0, 1).valid, "invalid acceleration accepted");
		const auto partial = air_stop::counter_move({250, 0, 190}, 0, 250, 12, 1, false, .5f);
		require(partial.valid && std::abs(partial.velocity.x - 226.5625f) < .001f && partial.velocity.z == 190,
			"fractional takeoff used a full tick of air braking");
		// Arithmetic recovered from nwcs2.dll +45BBE0 air branch. Normal
		// acceleration is 12*250/64=46.875; accurate speed is 250*.34*.99.
		require(std::abs(air_stop::counter_move({100,0,0}, 0, 250, 12, 1).velocity.x - 84.15f) < .001f &&
			std::abs(air_stop::counter_move({100,0,0}, 0, 250, 12, 1, true).velocity.x - 53.125f) < .001f &&
			air_stop::counter_move({80,0,0}, 0, 250, 12, 1, true).movement.x == 0,
			"recovered accuracy-threshold/quantized air-stop behavior");
		const auto apex = air_stop::make_plan({250,0,6}, 90, 250, 12, .25f, false, 0, 0, 800);
		require(apex.valid && apex.count == 2 && apex.samples[1].when == 31.f/64 &&
			apex.velocity.x < 225 && apex.velocity.z == 6, "recovered apex split was not emitted");
		std::cout << "PASS: fire/impact/hurt tracking, late-hit correction, immutable airborne geometry and air brake physics\n";
	} catch (const std::exception& error) { std::cerr << error.what() << '\n'; return 1; }
}
