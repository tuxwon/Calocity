#include "memory.hpp"
#include <signatures/game_addresses.hpp>
#include <utilities/logging/logging.hpp>
#include <span>
#include <array>
#include <algorithm>
namespace memory {
	namespace detail {
		[[nodiscard]] static bool copy_string_impl (
			std::uintptr_t address, char* destination, std::size_t max_length,
			std::size_t& length) {
			__try {
				for (length = 0; length < max_length; ++length) {
					const auto value = *reinterpret_cast<const volatile char*>(address + length);
					if (value == '\0')
						break;
					destination[length] = value;
				}
				return true;
			} __except (EXCEPTION_EXECUTE_HANDLER) {
				return false;
			}
		}
		struct pattern_byte_t {
			std::uint8_t byte;
			bool wildcard;
		};
		[[nodiscard]] static int hex_char_to_int (char c) {
			if (c >= '0' && c <= '9') {
				return c - '0';
			}
			if (c >= 'a' && c <= 'f') {
				return c - 'a' + 10;
			}
			if (c >= 'A' && c <= 'F') {
				return c - 'A' + 10;
			}
			return -1;
		}
		enum class resolve_op : std::uint8_t {
			direct,
			rel_call,
			rip_relative,
			absolute_ptr
		};
		struct parsed_t {
			std::size_t byte_count {};
			resolve_op op {resolve_op::direct};
			std::size_t op_byte_offset {};
			std::int64_t post_offset {};
			bool deref_final {};
		};
		[[nodiscard]] static parsed_t parse_pattern (std::string_view pattern, std::span<pattern_byte_t> out_bytes) {
			parsed_t result;
			if (pattern.empty () || out_bytes.empty ()) {
				return result;
			}
			auto count {0ull};
			auto idx {0ull};
			while (idx < pattern.length () && count < out_bytes.size ()) {
				const auto c = pattern [idx];
				if (c == ' ' || c == '\t') {
					idx++;
					continue;
				}
				if (c == '>') {
					result.op = resolve_op::rel_call;
					result.op_byte_offset = count;
					idx++;
					continue;
				}
				if (c == '*') {
					result.op = resolve_op::rip_relative;
					result.op_byte_offset = count;
					idx++;
					continue;
				}
				if (c == '^') {
					result.op = resolve_op::absolute_ptr;
					result.op_byte_offset = count;
					idx++;
					continue;
				}
				if (c == '~') {
					result.deref_final = true;
					idx++;
					continue;
				}
				if (c == '+' || c == '-') {
					const auto negate = (c == '-');
					idx++;
					auto val {0ll};
					while (idx < pattern.length ()) {
						const auto h = hex_char_to_int (pattern [idx]);
						if (h < 0) {
							break;
						}
						val = (val << 4) | h;
						idx++;
					}
					result.post_offset = negate ? -val : val;
					continue;
				}
				if (c == '?') {
					out_bytes [count++] = {.byte = 0, .wildcard = true};
					idx++;
					if (idx < pattern.length () && pattern [idx] == '?') {
						idx++;
					}
					continue;
				}
				const auto high = hex_char_to_int (pattern [idx++]);
				if (idx < pattern.length ()) {
					const auto low = hex_char_to_int (pattern [idx]);
					if (low != -1) {
						out_bytes [count++] = {.byte = static_cast<std::uint8_t> ((high << 4) | low), .wildcard = false};
						idx++;
					} else {
						out_bytes [count++] = {.byte = static_cast<std::uint8_t> (high), .wildcard = false};
					}
				} else {
					out_bytes [count++] = {.byte = static_cast<std::uint8_t> (high), .wildcard = false};
				}
			}
			result.byte_count = count;
			return result;
		}
		struct qualified_name_t {
			std::string_view module {};
			std::string_view symbol {};
			bool has_module_prefix {};
		};
		[[nodiscard]] static qualified_name_t split_qualified_name (std::string_view qualified) {
			const auto colon = qualified.find (':');
			if (colon == std::string_view::npos) {
				return {.symbol = qualified, .has_module_prefix = false};
			}
			return {
				.module = qualified.substr (0, colon),
				.symbol = qualified.substr (colon + 1),
				.has_module_prefix = true,
			};
		}
	}
	std::uintptr_t get_module_base (std::string_view module_name) {
		return reinterpret_cast<std::uintptr_t>(GetModuleHandleA (std::string (module_name).c_str ()));
	}
	std::uintptr_t get_module_export (std::string_view export_name) {
		const auto qualified = detail::split_qualified_name (export_name);
		if (qualified.has_module_prefix) {
			const auto module_base = get_module_base (qualified.module);
			if (!module_base) {
				logging::console::print (xs ("[error] module not found | module: {}"), qualified.module);
				return 0;
			}
			const auto result = get_module_export_with_base (module_base, qualified.symbol);
			if (!result) {
				logging::console::print (xs ("[error] export not found | {}:{}"), qualified.module, qualified.symbol);
			}
			return result;
		}
		static constexpr std::string_view known_modules [] = {
			"client.dll",
			"engine2.dll",
			"server.dll",
			"scenesystem.dll",
			"materialsystem2.dll",
			"rendersystemdx11.dll",
			"panorama.dll",
			"gameoverlayrenderer64.dll",
			"schemasystem.dll",
			"inputsystem.dll",
			"soundsystem.dll",
			"tier0.dll",
			"particles.dll",
			"resourcesystem.dll",
			"localize.dll",
			"meshsystem.dll",
			"filesystem_stdio.dll",
			"vphysics2.dll",
			"ntdll.dll",
			"steam_api64.dll",
		};
		for (const auto& module_name : known_modules) {
			const auto module_base = get_module_base (module_name);
			if (!module_base)
				continue;
			const auto result = GetProcAddress (reinterpret_cast<HMODULE>(module_base), std::string (export_name).c_str ());
			if (result)
				return reinterpret_cast<std::uintptr_t>(result);
		}
		logging::console::print (xs ("[error] export not found | {}"), export_name);
		return 0;
	}
	std::uintptr_t get_module_export_with_base(std::uintptr_t module_base, std::string_view export_name) {
		return reinterpret_cast<std::uintptr_t>(GetProcAddress (reinterpret_cast<HMODULE>(module_base), std::string (export_name).c_str ()));
	}
	std::uintptr_t get_module_interface (std::string_view interface_name) {
		const auto qualified = detail::split_qualified_name (interface_name);
		const auto lookup_name = qualified.has_module_prefix ? qualified.symbol : interface_name;
		if (qualified.has_module_prefix) {
			const auto module_base = get_module_base (qualified.module);
			if (!module_base) {
				logging::console::print (xs ("[error] module not found | module: {}"), qualified.module);
				return 0;
			}
			const auto create_interface = get_module_export_with_base (module_base, xs ("CreateInterface"));
			if (!create_interface) {
				logging::console::print (xs ("[error] CreateInterface not found | module: {}"), qualified.module);
				return 0;
			}
			struct interface_reg_t {
				std::uintptr_t (*create_fn)();
				const char* name;
				interface_reg_t* next;
			};
			const auto interface_list_offset = *reinterpret_cast<std::int32_t*>(create_interface + 3);
			const auto interface_regs = *reinterpret_cast<interface_reg_t**>(create_interface + 7 + interface_list_offset);
			for (auto current = interface_regs; current; current = current->next) {
				if (!current->name || !current->create_fn) {
					continue;
				}
				if (std::string_view (current->name) == lookup_name) {
					return current->create_fn ();
				}
			}
			logging::console::print (xs ("[error] interface not found | {}:{}"), qualified.module, lookup_name);
			return 0;
		}
		static constexpr std::string_view known_modules [] = {
			"client.dll",
			"engine2.dll",
			"server.dll",
			"scenesystem.dll",
			"materialsystem2.dll",
			"rendersystemdx11.dll",
			"panorama.dll",
			"gameoverlayrenderer64.dll",
			"schemasystem.dll",
			"inputsystem.dll",
			"soundsystem.dll",
			"tier0.dll",
			"particles.dll",
			"resourcesystem.dll",
			"localize.dll",
			"meshsystem.dll",
			"filesystem_stdio.dll",
			"vphysics2.dll",
		};
		struct interface_reg_t {
			std::uintptr_t (*create_fn)();
			const char* name;
			interface_reg_t* next;
		};
		for (const auto& module_name : known_modules) {
			const auto module_base = get_module_base (module_name);
			if (!module_base)
				continue;
			const auto create_interface = get_module_export_with_base (module_base, xs ("CreateInterface"));
			if (!create_interface)
				continue;
			const auto interface_list_offset = *reinterpret_cast<std::int32_t*>(create_interface + 3);
			const auto interface_regs = *reinterpret_cast<interface_reg_t**>(create_interface + 7 + interface_list_offset);
			for (auto current = interface_regs; current; current = current->next) {
				if (!current->name || !current->create_fn)
					continue;
				if (std::string_view (current->name) == lookup_name)
					return current->create_fn ();
			}
		}
		logging::console::print (xs ("[error] interface not found | {}"), lookup_name);
		return 0;
	}
	std::uintptr_t resolve_signature (const signatures::signature_t& signature) {
		const auto module_name = std::string_view (signature.module);
		const auto pattern_str = std::string_view (signature.pattern);
		const auto module_base = get_module_base (module_name);
		if (!module_base) {
			logging::console::print (xs ("[error] module not found | module: {}"), module_name);
			return 0;
		}
		const auto module_size = get_module_size (module_base);
		if (!module_size) {
			logging::console::print (xs ("[error] invalid module size | pattern: {}"), pattern_str);
			return 0;
		}
		std::array<detail::pattern_byte_t, 128> parsed {};
		const auto info = detail::parse_pattern (pattern_str, parsed);
		const auto op = signature.op;
		const auto op_byte_offset = signature.op_byte_offset;
		const auto post_offset = signature.post_offset;
		const auto deref_final = signature.deref_final;
		if (info.byte_count == 0) {
			logging::console::print (xs ("[error] failed to parse pattern | pattern: {}"), pattern_str);
			return 0;
		}
		const auto pattern_length = info.byte_count;
		if ( pattern_length > module_size ) {
			logging::console::print (xs ("[error] pattern exceeds module size | module: {} | pattern: {}"), module_name, pattern_str);
			return 0;
		}
		std::size_t anchor = pattern_length;
		for (std::size_t i = pattern_length; i > 0; --i) {
			if (!parsed [i - 1].wildcard) {
				anchor = i - 1;
				break;
			}
		}
		if (anchor == pattern_length) {
			logging::console::print (xs ("[error] no first byte | pattern: {}"), pattern_str);
			return 0;
		}
		const auto module_end = module_base + module_size;
		auto match {0ull};
		std::array<std::size_t, 256> shifts{};
		shifts.fill (anchor + 1);
		for (std::size_t i = 0; i < anchor; ++i) {
			const auto distance = anchor - i;
			if (parsed [i].wildcard) {
				for (auto& shift : shifts) shift = (std::min)(shift, distance);
			} else {
				shifts [parsed [i].byte] = (std::min)(shifts [parsed [i].byte], distance);
			}
		}
		for (auto candidate = module_base; candidate <= module_end - pattern_length;) {
			auto i = pattern_length;
			while (i > 0) {
				--i;
				if (!parsed [i].wildcard && *reinterpret_cast<const std::uint8_t*> (candidate + i) != parsed [i].byte)
					break;
			}
			if (i == 0 && (parsed [0].wildcard || *reinterpret_cast<const std::uint8_t*> (candidate) == parsed [0].byte)) {
				match = candidate;
				break;
			}
			const auto tail = *reinterpret_cast<const std::uint8_t*> (candidate + anchor);
			candidate += shifts [tail] ? shifts [tail] : 1;
		}
		if (!match) {
			logging::console::print (xs ("[error] pattern not found | {}"), pattern_str);
			return 0;
		}
		auto result = match;
		switch (op) {
			case signatures::resolve_op::direct:
				break;
			case signatures::resolve_op::rel_call: {
				const auto operand_addr = match + op_byte_offset + 1;
				if (operand_addr + 4 > module_end) return 0;
				const auto rel = *reinterpret_cast<const std::int32_t*>(operand_addr);
				result = operand_addr + 4 + rel;
				break;
			}
			case signatures::resolve_op::rip_relative: {
				const auto operand_addr = match + op_byte_offset;
				if (operand_addr + 4 > module_end) return 0;
				const auto rel = *reinterpret_cast<const std::int32_t*>(operand_addr);
				result = operand_addr + 4 + rel;
				break;
			}
			case signatures::resolve_op::absolute_ptr: {
				const auto ptr_addr = match + op_byte_offset;
				if (ptr_addr + sizeof (std::uintptr_t) > module_end) return 0;
				result = *reinterpret_cast<const std::uintptr_t*>(ptr_addr);
				break;
			}
		}
		result += post_offset;
		if (deref_final) {
			if (result + sizeof (std::uintptr_t) > module_end || result < module_base) return 0;
			result = *reinterpret_cast<const std::uintptr_t*> (result);
		}
		return result;
	}
	std::uintptr_t get_module_export (std::uintptr_t module_base, std::uint16_t ordinal) {
		return reinterpret_cast<std::uintptr_t>(GetProcAddress (reinterpret_cast<HMODULE>(module_base), MAKEINTRESOURCEA (ordinal)));
	}
	std::uintptr_t get_module_size (std::uintptr_t module_base) {
		const auto dos_header = reinterpret_cast<IMAGE_DOS_HEADER*>(module_base);
		if (dos_header->e_magic != IMAGE_DOS_SIGNATURE) {
			return 0;
		}
		const auto nt_headers = reinterpret_cast<IMAGE_NT_HEADERS*>(module_base + dos_header->e_lfanew);
		if (nt_headers->Signature != IMAGE_NT_SIGNATURE) {
			return 0;
		}
		return nt_headers->OptionalHeader.SizeOfImage;
	}
	std::uintptr_t find_vtable_by_rtti (std::uintptr_t module_base, std::string_view class_name) {
		const auto dos_header = reinterpret_cast<IMAGE_DOS_HEADER*>(module_base);
		if (dos_header->e_magic != IMAGE_DOS_SIGNATURE) {
			return 0;
		}
		const auto nt_headers = reinterpret_cast<IMAGE_NT_HEADERS*>(module_base + dos_header->e_lfanew);
		if (nt_headers->Signature != IMAGE_NT_SIGNATURE) {
			return 0;
		}
		auto type_descriptor_name {".?AV" + std::string (class_name) + "@@"};
		auto type_descriptor_addr {0ull};
		for (auto i = 0; i < nt_headers->FileHeader.NumberOfSections; i++) {
			const auto section = IMAGE_FIRST_SECTION (nt_headers) + i;
			if ((section->Characteristics & IMAGE_SCN_CNT_INITIALIZED_DATA) && (section->Characteristics & IMAGE_SCN_MEM_READ)) {
				const auto section_start = module_base + section->VirtualAddress;
				const auto section_end = section_start + section->Misc.VirtualSize - type_descriptor_name.length ();
				for (auto current = section_start; current < section_end; current++) {
					if (std::memcmp (reinterpret_cast<const void*> (current), type_descriptor_name.data (), type_descriptor_name.length () + 1) == 0) {
						type_descriptor_addr = current - 0x10;
						goto found_type_descriptor;
					}
				}
			}
		}
found_type_descriptor:
		if (!type_descriptor_addr) {
			return 0;
		}
		const auto type_descriptor_rva = static_cast<std::uint32_t>(type_descriptor_addr - module_base);
		for (auto i = 0; i < nt_headers->FileHeader.NumberOfSections; i++) {
			const auto section = IMAGE_FIRST_SECTION (nt_headers) + i;
			if (std::string_view (reinterpret_cast<const char*> (section->Name), 8).find (".rdata") != std::string_view::npos) {
				const auto section_start = module_base + section->VirtualAddress;
				const auto section_end = section_start + section->Misc.VirtualSize - 0x30;
				for (auto current = section_start; current < section_end; current += 8) {
					const auto potential_col = reinterpret_cast<std::uint32_t*> (current);
					if (potential_col [3] == type_descriptor_rva) {
						for (auto vt_search = section_start; vt_search < section_end; vt_search += 8) {
							const auto ptr_val = *reinterpret_cast<std::uintptr_t*> (vt_search);
							if (ptr_val == current) {
								return vt_search + 8;
							}
						}
					}
				}
			}
		}
		return 0;
	}
	std::uintptr_t find_instance_by_rtti (std::uintptr_t module_base, std::string_view class_name) {
		const auto vtable = find_vtable_by_rtti (module_base, class_name);
		if (!vtable) {
			return 0;
		}
		return find_global_instance_by_vtable (module_base, vtable);
	}
	std::uintptr_t find_global_instance_by_vtable (std::uintptr_t module_base, std::uintptr_t vtable_address) {
		const auto dos_header = reinterpret_cast<IMAGE_DOS_HEADER*>(module_base);
		if (dos_header->e_magic != IMAGE_DOS_SIGNATURE) {
			return 0;
		}
		const auto nt_headers = reinterpret_cast<IMAGE_NT_HEADERS*>(module_base + dos_header->e_lfanew);
		if (nt_headers->Signature != IMAGE_NT_SIGNATURE) {
			return 0;
		}
		for (auto i = 0; i < nt_headers->FileHeader.NumberOfSections; i++) {
			const auto section = IMAGE_FIRST_SECTION (nt_headers) + i;
			std::string_view section_name (reinterpret_cast<const char*> (section->Name), 8);
			if (section_name.find (".data") != std::string_view::npos || section_name.find (".bss") != std::string_view::npos) {
				const auto section_start = module_base + section->VirtualAddress;
				const auto section_end = section_start + section->Misc.VirtualSize - 8;
				for (auto current = section_start; current < section_end; current += 8) {
					const auto ptr_val = *reinterpret_cast<std::uintptr_t*> (current);
					if (ptr_val == vtable_address) {
						return current;
					}
				}
			}
		}
		return 0;
	}
	std::uintptr_t get_vfunc (std::uintptr_t instance, std::size_t index) {
		const auto vtable = *reinterpret_cast<std::uintptr_t*>(instance);
		if (!vtable) {
			return 0;
		}
		return *reinterpret_cast<std::uintptr_t*>(vtable + index * sizeof (std::uintptr_t));
	}
	std::optional<std::string> try_read_string (std::uintptr_t address, std::size_t max_length) {
		if (!address || max_length > UINTPTR_MAX - address)
			return std::nullopt;
		std::string result (max_length, '\0');
		std::size_t length{};
		{
			diag::probe_scope probe;
			if (!detail::copy_string_impl (address, result.data (), max_length, length))
				return std::nullopt;
		}
		result.resize (length);
		return result;
	}
	std::string read_string (std::uintptr_t address, std::size_t max_length) {
		auto result = try_read_string (address, max_length);
		return result ? std::move (*result) : std::string{};
	}
}
