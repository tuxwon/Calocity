#pragma once
#include <cmath>
#include <core/systems/systems.hpp>
#include <limits>

namespace features::combat::nw_rage
{
// nwcs2 RVA 0x46D9A0 reads uint16 at trace-info +0x12, not +0x10.
struct trace_info
{
	float previous_fraction{}, fraction{}, damage{};
	std::uint32_t penetration_count{}, handle{}, flags{};
	[[nodiscard]] unsigned contact() const
	{
		return handle >> 16;
	}
	[[nodiscard]] bool penetration() const
	{
		return (flags & 1u) != 0;
	}
};
static_assert(sizeof(trace_info) == 24 && offsetof(trace_info, handle) == 16);
inline bool finite(const math::vector3 &v)
{
	return std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z);
}
struct vector
{
	double x{}, y{}, z{};
	vector() = default;
	vector(const math::vector3 &v) : x(v.x), y(v.y), z(v.z) {}
	vector(double a, double b, double c) : x(a), y(b), z(c) {}
	vector operator-(const vector &v) const
	{
		return {x - v.x, y - v.y, z - v.z};
	}
	vector operator+(const vector &v) const
	{
		return {x + v.x, y + v.y, z + v.z};
	}
	vector operator*(double s) const
	{
		return {x * s, y * s, z * s};
	}
	double dot(const vector &v) const
	{
		return x * v.x + y * v.y + z * v.z;
	}
};
// Finite-segment geometry, independent of the DLL's internal object layout.
// Uses double intermediates so long-range small capsules retain their radius.
inline bool capsule(const math::vector3 &start, const math::vector3 &delta, const math::vector3 &first,
					const math::vector3 &last, float radius, float &fraction)
{
	if (!finite(start) || !finite(delta) || !finite(first) || !finite(last) || !std::isfinite(radius) || radius < 0)
		return false;
	const vector o = vector(start) - vector(first), d(delta), axis = vector(last) - vector(first);
	const double dd = d.dot(d), aa = axis.dot(axis), rr = double(radius) * radius;
	if (dd <= 1e-16)
		return false;
	double best = std::numeric_limits<double>::infinity();
	const auto sphere = [&](const vector &relative)
	{
		const double c = relative.dot(relative) - rr;
		if (c <= 0)
		{
			best = 0;
			return;
		}
		const double b = relative.dot(d), disc = b * b - dd * c;
		if (disc < 0)
			return;
		const double t = (-b - std::sqrt(disc)) / dd;
		if (t >= 0 && t <= 1)
			best = (std::min)(best, t);
	};
	if (aa > 1e-16)
	{
		const double ao = axis.dot(o), ad = axis.dot(d);
		const double along = std::clamp(ao / aa, 0., 1.);
		const auto closest = o - axis * along;
		if (closest.dot(closest) <= rr)
		{
			fraction = 0;
			return true;
		}
		const double a = aa * dd - ad * ad, b = aa * o.dot(d) - ao * ad, c = aa * (o.dot(o) - rr) - ao * ao;
		const double disc = b * b - a * c;
		if (a > 1e-16 * aa * dd && disc >= 0)
		{
			const double t = (-b - std::sqrt(disc)) / a, y = ao + t * ad;
			if (t >= 0 && t <= 1 && y >= 0 && y <= aa)
				best = t;
		}
		sphere(o - axis);
	}
	sphere(o);
	if (!std::isfinite(best))
		return false;
	fraction = float(best);
	return true;
}
struct prepared_hitbox
{
	math::vector3 first{}, last{}, position{}, mins{}, maxs{}, center{};
	math::quaternion inverse{};
	float radius{}, inverse_scale{1};
	double bound_squared{};
	bool valid{}, rounded{};
	prepared_hitbox() = default;
	prepared_hitbox(const systems::hitboxes::entry &h, const systems::bones::data &bone)
	{
		if (!finite(bone.position) || !finite(h.mins) || !finite(h.maxs) || !std::isfinite(h.radius) ||
			!std::isfinite(bone.scale))
			return;
		auto rotation = bone.rotation;
		if (h.translation_only)
		{
			rotation.x = rotation.y = rotation.z = 0;
			rotation.w = 1;
		}
		const float norm =
			rotation.x * rotation.x + rotation.y * rotation.y + rotation.z * rotation.z + rotation.w * rotation.w;
		if (!std::isfinite(norm) || std::abs(norm - 1.f) > .01f)
			return;
		const float scale = std::abs(bone.scale) > 1e-6f ? std::abs(bone.scale) : 1.f;
		inverse_scale = 1.f / scale;
		position = bone.position;
		mins = h.mins;
		maxs = h.maxs;
		rounded = h.radius > .001f;
		inverse = rotation;
		inverse.x = -inverse.x;
		inverse.y = -inverse.y;
		inverse.z = -inverse.z;
		if (rounded)
		{
			first = rotation.rotate_vector(h.mins * scale) + position;
			last = h.shape_type == 1 ? first : rotation.rotate_vector(h.maxs * scale) + position;
			radius = h.radius * scale;
			center = (first + last) * .5f;
			const double bound = std::sqrt(vector(last - first).dot(vector(last - first))) * .5 + radius;
			bound_squared = bound * bound + 1e-8;
		}
		else
		{
			center = rotation.rotate_vector((mins + maxs) * (.5f * scale)) + position;
			const vector extent((maxs - mins) * (.5f * scale));
			bound_squared = extent.dot(extent) + 1e-8;
		}
		valid = finite(center) && std::isfinite(bound_squared) && bound_squared >= 0;
	}
	bool intersect(const math::vector3 &start, const math::vector3 &delta, float &fraction) const
	{
		if (!valid || !finite(start) || !finite(delta))
			return false;
		const vector ray(delta), relative = vector(center) - vector(start);
		const double length = ray.dot(ray);
		if (length <= 1e-16)
			return false;
		const auto closest = relative - ray * std::clamp(relative.dot(ray) / length, 0., 1.);
		if (closest.dot(closest) > bound_squared)
			return false;
		if (rounded)
			return capsule(start, delta, first, last, radius, fraction);
		const auto origin = inverse.rotate_vector(start - position) * inverse_scale;
		const auto direction = inverse.rotate_vector(delta) * inverse_scale;
		double enter = 0, exit = 1;
		const auto slab = [&](double o, double d, double lo, double hi)
		{
			if (std::abs(d) < 1e-12)
				return o >= lo && o <= hi;
			double a = (lo - o) / d, b = (hi - o) / d;
			if (a > b)
				std::swap(a, b);
			enter = (std::max)(enter, a);
			exit = (std::min)(exit, b);
			return enter <= exit;
		};
		if (!slab(origin.x, direction.x, mins.x, maxs.x) || !slab(origin.y, direction.y, mins.y, maxs.y) ||
			!slab(origin.z, direction.z, mins.z, maxs.z))
			return false;
		fraction = float(enter);
		return true;
	}
};
inline bool intersect(const systems::hitboxes::entry &h, const systems::bones::data &bone, const math::vector3 &start,
					  const math::vector3 &delta, float &fraction)
{
	return prepared_hitbox(h, bone).intersect(start, delta, fraction);
}
struct quality
{
	float damage{}, chance{};
	int health{}, tick{};
	bool center{}, penetrated{};
	float fov{};
};
// Adapted default damage preference from comparator RVA 0x442E40:
// usable lethal shots first; 0.15 chance and 2 damage are material differences.
inline bool better(const quality &a, const quality &b, float required)
{
	if (!std::isfinite(a.damage) || !std::isfinite(a.chance))
		return false;
	const bool pass = a.chance >= required, oldpass = b.chance >= required;
	if (pass != oldpass)
		return pass;
	const bool lethal = pass && a.damage >= a.health, oldlethal = oldpass && b.damage >= b.health;
	if (lethal != oldlethal)
		return lethal;
	if (std::abs(a.chance - b.chance) >= .15f)
		return a.chance > b.chance;
	if (std::abs(a.damage - b.damage) > 2.f)
		return a.damage > b.damage;
	if (std::abs(a.chance - b.chance) >= .05f)
		return a.chance > b.chance;
	if (a.tick != b.tick)
		return a.tick > b.tick;
	if (a.center != b.center)
		return a.center;
	if (a.penetrated != b.penetrated)
		return !a.penetrated;
	return a.fov < b.fov;
}
} // namespace features::combat::nw_rage
