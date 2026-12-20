#pragma once
#include <core/settings.hpp>
#include <array>
#include <optional>
#include <string>

namespace features::changer::cosmetics {
	struct attribute { float value{}; bool present{}; bool operator==( const attribute& ) const = default; };
	struct values {
		std::uint16_t definition{};
		std::uint64_t item_id{};
		std::uint32_t id_high{}, id_low{}, account{};
		bool initialized{}, restore_material{}, disallow_soc{};
		int paint{}, seed{}, stattrak{};
		float wear{};
		std::array<attribute, 3> attributes{};
		bool operator==( const values& ) const = default;
	};
	struct original {
		values item{};
		std::uint32_t subclass{};
		std::string model{};
	};
	struct tracked {
		std::uintptr_t weapon{};
		std::uintptr_t observed_node{}, observed_model{};
		bool captured{};
		original saved{};
		std::optional<settings::changer::applied_skin> applied{};
	};
	[[nodiscard]] inline values desired( std::uint16_t definition, std::uint32_t handle, std::uint32_t account, const settings::changer::applied_skin& skin ) {
		values v{};
		v.definition = definition;
		v.item_id = 0xf000000000000000ull | handle;
		v.id_high = static_cast<std::uint32_t>( v.item_id >> 32 );
		v.id_low = static_cast<std::uint32_t>( v.item_id );
		v.account = account; v.initialized = v.restore_material = true;
		v.paint = skin.paint_kit_id; v.seed = skin.seed; v.wear = skin.wear; v.stattrak = skin.stattrak ? 0 : -1;
		v.attributes = { attribute{ float( v.paint ), true }, attribute{ float( v.seed ), true }, attribute{ v.wear, true } };
		return v;
	}
	[[nodiscard]] inline std::uint64_t mesh_mask( std::uint16_t definition, bool legacy ) {
		return ( legacy ? 2ull : 1ull ) | ( definition == 60 || definition == 61 ? 16ull : 0ull );
	}
	[[nodiscard]] bool ready( bool replace_model = false );
	[[nodiscard]] std::uintptr_t owned_weapon( std::uintptr_t pawn, std::uint32_t handle );
	[[nodiscard]] bool prepare( std::uintptr_t weapon, std::uintptr_t item_view, tracked& state );
	[[nodiscard]] std::optional<values> read( std::uintptr_t weapon, std::uintptr_t item_view );
	[[nodiscard]] bool capture( std::uintptr_t weapon, std::uintptr_t item_view, original& out );
	[[nodiscard]] bool write( std::uintptr_t weapon, std::uintptr_t item_view, const values& state );
	[[nodiscard]] bool refresh( std::uintptr_t weapon, std::uintptr_t item_view, std::uintptr_t pawn, std::uint16_t definition, bool legacy, const std::string& model = {}, std::optional<std::uint32_t> subclass = std::nullopt );
	void sync_view_model( std::uintptr_t pawn, std::uintptr_t weapon, std::uint16_t definition, bool legacy, const std::string& model = {} );
	[[nodiscard]] std::uint32_t subclass_token( std::uint16_t definition );
}
