#pragma once
#include <skeet/resolver.hpp>
#include <unordered_set>

namespace features::combat::resolver {
	struct stamp {
		std::uintptr_t pawn{};
		std::uint64_t generation{};
		std::uint8_t attempt{}, mode{};
		bool operator==( const stamp& ) const = default;
		explicit operator bool( ) const { return pawn && generation && mode >= 1 && mode <= 3; }
	};
	struct shot_context {
		stamp selection{};
		systems::hitboxes::entry hitbox{};
		systems::bones::data bone{};
	};
	[[nodiscard]] bool intersects_selected_pose( const shot_context& shot, const math::vector3& origin, const math::vector3& impact ) noexcept;
	class controller {
		struct state { std::uint32_t handle{}; float spawn{}; stamp selected{}; };
		std::mutex m_mutex{};
		std::unordered_map<std::uintptr_t, state> m_targets{};
		std::uint64_t m_generation{};
	public:
		stamp bind( std::uintptr_t pawn, std::uint32_t handle, float spawn, std::uint8_t mode );
		bool feedback( const stamp& selection, bool hit );
		void retain( const std::unordered_set<std::uintptr_t>& active );
		void forget( std::uintptr_t pawn );
		void clear( );
	};
	inline controller g_resolver{};
}
