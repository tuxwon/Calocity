#include <core/features/combat/rage_prediction.hpp>
#include <iostream>
#include <stdexcept>
#include <limits>

namespace rp=features::combat::rage_prediction;
namespace {
void require(bool value,const char* message) { if (!value) throw std::runtime_error(message); }
bool close(float a,float b,float tolerance=.0001f) { return std::abs(a-b)<=tolerance; }
struct world {
	float wall{(std::numeric_limits<float>::infinity)()}, ledge{(std::numeric_limits<float>::infinity)()};
	bool floor{true}, solid{}, invalid{};
	int calls{};
	rp::trace_result operator()(const math::vector3& start,const math::vector3& end) {
		++calls;
		rp::trace_result out{}; out.end=end;
		out.valid=!invalid; out.allsolid=solid;
		if (end.z<start.z) {
			if (floor && start.x<ledge) {
				out.fraction=0; out.end=start; out.normal={0,0,1};
			}
			return out;
		}
		if (end.x>wall && end.x>start.x) {
			out.fraction=(wall-start.x)/(end.x-start.x);
			out.end={wall,start.y+(end.y-start.y)*out.fraction,start.z};
			out.normal={-1,0,0};
		}
		return out;
	}
};
rp::state player(float speed=100) {
	rp::state s{}; s.velocity={speed,0,0}; s.view_offset={0,0,64}; s.tick=100; s.flags=rp::grounded;
	s.accuracy_penalty=.2f;
	return s;
}
}
int main() {
	try {
		rp::parameters p{}; p.inaccuracy_stand=.01f; p.inaccuracy_crouch=.005f; p.inaccuracy_move=.1f;
		auto initial=player(); const auto original=initial;
		world flat;
		const auto stopped=rp::forecast(initial,p,flat);
		require(stopped && stopped->ticks==1 && stopped->endpoint.tick==101 && stopped->endpoint.fraction==0,
			"one-step accuracy horizon did not retain its own clock");
		// 100 -> 91.875 after friction -> 70.390625 after the brake. This
		// endpoint is already accurate; it must not borrow full-stop velocity.
		require(close(stopped->endpoint.velocity.x,70.390625f) && close(stopped->endpoint.origin.x,1.099853515625f),
			"forecast mixed full-stop velocity with the shorter accurate-speed horizon");
		require(close(stopped->eye.x,stopped->endpoint.origin.x) && stopped->eye.z==64 && stopped->inaccuracy>.18f,
			"eye/accuracy did not belong to the stopping endpoint");
		require(close(stopped->endpoint.accuracy_penalty,.01f+.19f*std::exp(-std::log(10.f)/64.f/.4f)) &&
			close(stopped->inaccuracy,stopped->endpoint.accuracy_penalty), "recovered ln(10) accuracy recovery");
		require(initial.origin.x==original.origin.x && initial.velocity.x==original.velocity.x &&
			initial.tick==original.tick && initial.accuracy_penalty==original.accuracy_penalty,
			"speculation changed its input state");

		// Quarter-power movement recovery when running; walking is linear.
		auto moving=player(161.25f); moving.accuracy_penalty=0;
		require(close(rp::basic_accuracy(moving,p),.1f*std::pow(.5f,.25f)), "recovered running movement exponent");
		auto walking=p; walking.walking=true;
		require(close(rp::basic_accuracy(moving,walking),.05f), "walking movement accuracy should remain linear");
		auto crouched=player(); crouched.duck_amount=.5f; crouched.flags |= 2u;
		world crouch_floor;
		const auto crouch=rp::forecast(crouched,p,crouch_floor);
		require(crouch && close(crouch->endpoint.accuracy_penalty,.005f+(.2f-.005f)*std::exp(-std::log(10.f)/64.f/.4f)),
			"native crouch flag and penalty recovery diverged");

		world wall; wall.wall=.5f;
		const auto blocked=rp::forecast(player(),p,wall);
		require(blocked && close(blocked->endpoint.origin.x,.5f) && close(blocked->endpoint.velocity.x,0),
			"stop forecast crossed a blocking wall");
		world diagonal_wall; diagonal_wall.wall=.5f;
		auto diagonal=player(); diagonal.velocity={100,100,0};
		const auto slide=rp::forecast(diagonal,p,diagonal_wall);
		require(slide && slide->endpoint.origin.x<=.5001f && slide->endpoint.origin.y>0 &&
			close(slide->endpoint.velocity.x,0), "wall collision failed to preserve tangential movement");
		world ledge; ledge.ledge=.5f;
		require(!rp::forecast(player(),p,ledge), "unsupported ledge was treated as grounded");
		world no_floor; no_floor.floor=false;
		require(!rp::forecast(player(0),p,no_floor), "stationary unsupported state bypassed support checks");
		world allsolid; allsolid.solid=true;
		require(!rp::forecast(player(),p,allsolid), "all-solid hull result accepted");
		world broken; broken.invalid=true;
		require(!rp::forecast(player(),p,broken), "failed native trace fabricated a forecast");
		auto bad_normal=[](const math::vector3& start,const math::vector3&) {
			rp::trace_result r{}; r.end=start; r.fraction=0; r.normal={0,0,.4f}; return r;
		};
		require(!rp::forecast(player(),p,bad_normal), "non-unit trace normal accepted");
		auto steep=[](const math::vector3& start,const math::vector3&) {
			rp::trace_result r{}; r.end=start; r.fraction=0; r.normal={.8660254f,0,.5f}; return r;
		};
		require(!rp::forecast(player(),p,steep), "steep slope fabricated ground support");

		world fraction_floor;
		auto fraction=player(90); fraction.fraction=.5f;
		const auto half=rp::forecast(fraction,p,fraction_floor);
		require(half && half->ticks==1 && half->endpoint.tick==101 && close(half->endpoint.origin.x,75.6015625f/128.f),
			"fractional first interval used an extra full movement tick");
		auto icy=p; icy.friction=0; icy.acceleration=0;
		world ice;
		require(!rp::forecast(player(1000),icy,ice) && ice.calls<=1+16*5, "non-converging forecast exceeded its fixed budget");
		auto one_tick=p; one_tick.max_ticks=1;
		world short_floor;
		require(!rp::forecast(player(250),one_tick,short_floor), "truncated forecast returned an inaccurate endpoint");
		world accurate_floor;
		const auto accurate=rp::forecast(player(50),p,accurate_floor);
		require(accurate && accurate->ticks==0 && accurate->endpoint.tick==100 && accurate->endpoint.origin.x==0,
			"already-accurate state advanced unnecessarily");
		for (float value : {-1.f,(std::numeric_limits<float>::infinity)(),(std::numeric_limits<float>::quiet_NaN)()}) {
			auto invalid=p; invalid.max_speed=value; world ground;
			require(!rp::forecast(player(),invalid,ground) && ground.calls==0, "invalid parameters reached native tracing");
		}
		auto no_recovery=p; no_recovery.recovery_time=0; world unsafe_recovery;
		require(!rp::forecast(player(),no_recovery,unsafe_recovery), "missing recovery time produced optimistic accuracy");
		auto airborne=player(); airborne.flags=0; world air_floor;
		require(!rp::forecast(airborne,p,air_floor), "ground forecast accepted airborne state");
		auto overflow=player(); overflow.tick=(std::numeric_limits<int>::max)(); world overflow_floor;
		require(!rp::forecast(overflow,p,overflow_floor), "prediction clock overflow accepted");
		std::cout<<"PASS: coherent Rage stopping endpoint, recovered accuracy, wall slide, support rejection, fractional time and bounded state ownership\n";
	} catch(const std::exception& error) { std::cerr<<error.what()<<'\n'; return 1; }
}
