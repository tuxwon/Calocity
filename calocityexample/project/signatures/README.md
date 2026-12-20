# Signature reference

## Build 14200 movement allocation repair

The 2026-11-20 runtime log reports zero matches for `subtick_move_alloc` and
`button_state_alloc`. Their old entry patterns included literal bytes from a
relative call displacement that changed in this client update. Without the
subtick allocator, fresh command arenas cannot receive generated jump/strafe
events; movement math tests alone cannot detect that signature failure.

Both now use the call-site patterns from the updated supplied
`C:\Users\Admin\Downloads\include\patterns\patterns.json`, with `rel_call`
resolution at offset zero. They deliberately do not use a generic allocator
prefix: wildcarding its call displacement matches many unrelated protobuf
constructors.

| Binding | Unique call-site RVA | Resolved function RVA | Native message size |
| --- | --- | --- | --- |
| `subtick_move_alloc` | `0xB5C2DC` | `0x4F5700` | `0x38` |
| `button_state_alloc` | `0x4F729F` | `0x4F5680` | `0x30` |

REA identified the installed client, SHA-256
`07103341bc9e0ae2c596b2929075c5094cb397d7e370ea00986c720ed72414e1`.
Offline scans verified one match per replacement across the full mapped file
image. The resolved targets are executable unwind-function entries; instruction
inspection confirms the allocation sizes and arena argument handling. The input
builder/parser call sites and supplied engine layout headers identify the same
message types. The relevant command, CRC, camera, movement and prediction
patterns were also scanned; only these two allocator patterns failed in that
bounded check. This is not a refresh of every signature in the project.

Reports are retained under `bin/movement-patterns/`. No game process was attached,
no native client code was executed, and Rage/resolver source files were changed
by neither this signature repair nor its verification. Fresh allocation/reuse
and movement entry-point regressions use native-call substitutes; in-game
behavior still needs a retest with the rebuilt DLL.

## Earlier build 14198 comparison

`patterns.cpp` was compared with `C:\Users\Admin\Downloads\include\patterns\patterns.hpp`
and `patterns.json`, generated on 2026-11-18 for CS2 build **14198**.
Of 132 entries, 112 have a matching reference: 105 definitions were updated and
7 already matched. The reference files are not required to build the project.
An additional `send_move` signature was taken from the supplied Reverie source
and has one match in the installed client at RVA `0xCE1D00` (build 14198).

Function signatures use the exported function-entry patterns from `patterns.hpp`.
These resolve directly, including functions previously found through relative
calls or vtables. Global signatures retain RIP-relative resolution and the
pointer indirection expected by their callers. In particular, `csgo_input` now
dereferences `CInputPtrGlobal`; the event and trace managers also return their
objects, while other globals continue to return storage addresses.
`get_usercmd_base` follows the call at byte 4 of `GetUserCmdSequence`, and
`light_data_queue` retains its existing 8-byte field offset.
The legacy `kv3_alloc` entry is the type setter used by material loading; it now
uses the exported `SetTypeKV3` implementation in `client.dll`. The protobuf
insertion helper `utl_vector_push` maps to `RepeatedPtrField_AddAllocatedForParse`,
and the six-argument smoke hook maps to `DrawSmokeVertex`.

## Entries without a confirmed replacement

These 19 definitions retain their previous patterns. They are **not verified**
for build 14198. The dump's `status.json` explicitly lists `DrawLegs`,
`pWeaponRecoilTable`, `C_CSWeaponBase_UpdateAccuracyPenalty`, and the singular
weapon-skin regeneration functions as unresolved.

| Existing definition | Reason retained |
| --- | --- |
| `draw_legs` | `DrawLegs` is unresolved in the dump. |
| `filesystem_close` | No filesystem signature is exported. |
| `game_event_get_float` | The exported `GetFloat` does not establish compatibility with the existing string-key/default-value call. |
| `game_event_get_int` | No confirmed equivalent for the existing integer getter; `GetInt64` is a different API. |
| `game_event_get_string` | The exported `GetString` uses a different key API; existing callers also use this entry for pawn alpha changes. |
| `game_scene_node_set_mesh_group` | The exported skeleton mesh-group setter takes a pointer; existing callers pass an integer mask. |
| `kv3_destroy` | No matching destruction signature is exported. |
| `log_internal` | No matching logging signature is exported. |
| `parse_report_hit` | No confirmed matching handler is exported. |
| `prediction_finish_move` | No matching finish-move helper is exported. |
| `prediction_state` | `pPrediction` identifies an object, not the pointer-storage signature expected here. |
| `resource_system_load` | No resource-system signature is exported. |
| `resource_system_precache` | No resource-system signature is exported. |
| `service_read` | No filesystem signature is exported. |
| `simulation_player` | No matching simulation-player global is exported. |
| `play_sound` | No confirmed equivalent to the existing sound-call convention is exported. |
| `string_copy` | No matching string-copy helper is exported. |
| `weapon_recoil_data` | `pWeaponRecoilTable` is unresolved in the dump. |
| `weapon_update_accuracy` | `C_CSWeaponBase_UpdateAccuracyPenalty` is unresolved in the dump. |

Compiling the project verifies the definitions' integration, but does not verify
runtime scan uniqueness, addresses, or compatibility of game structures.

## Weapon cosmetic refresh repair

The supplied Pawhook `C_CSWeaponBase_UpdateSkin` pattern has one match in the
installed client at RVA `0x81BB10`. Shell disassembly confirms a weapon/flags
wrapper; the shorter prefix also matches an identical wrapper at `0x81BB60`,
so the complete reference signature is retained to distinguish the entry.
This replaces the old nonmatching skin regeneration signature.

`weapon_update_subclass` matches the supplied SDK's generic subclass update at
`0x208490`. `weapon_composite_owner` matches once at `0x800BD1`; its immediate
decodes to `+0x610`, and its following call must resolve to the selected material
refresh routine (`0x14E3990`) before the offset is accepted. The previous callers
used `+0x608`. The model setter now wildcards its global displacement and matches
once at `0x960350`.

All nine cosmetic bindings were checked for unique file matches against client
SHA-256 `9e0fd6aa19a8cb491c45ae5e9ce3d13716892a42c578e0c4911cf9c3ffaa67ee`.
REA opened/identified that artifact; instruction and pattern checks used local
PE bytes and Visual Studio `dumpbin`, not decompiler output or native execution.
Runtime addresses and the material offset are resolved rather than hardcoded.
