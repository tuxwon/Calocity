# Shot outcome and airborne movement regressions

Rage lookahead kernel (x64 VS developer prompt):

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\rage_prediction.cpp /Fe:rage_prediction_tests.exe
rage_prediction_tests.exe
```

Checks coherent movement/time/accuracy endpoints, copied-state ownership,
recovered accuracy math, hull collision/sliding, ledge rejection and bounded
work. Production adapter and active late-command history checks are in
`rage_firing_regression.cpp`. `subtick_reuse.cpp` checks sparse prediction-button
allocation with direct/indirect arenas and reuse across edits.

Shot tracking and jump-Scout regressions (from an x64 VS developer prompt):

```bat
cl /nologo /std:c++latest /EHsc /O1 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\shot_tracking.cpp <repo>\project\utilities\math\math.cpp /Fe:shot_tracking_tests.exe /link /OPT:REF /OPT:ICF
shot_tracking_tests.exe
```

Checks fire acknowledgement, penetration impacts, miss-then-hit sequences, late
hurt retraction, death/controller matching, command identity, result grace and
retention, shot-time high-index/scaled hitbox geometry, and air brake eligibility
and physics. `movement_features.cpp` additionally replays production air-stop
subticks with quantization and rotated command yaw, preserving jump/attack events,
neutral hold below accurate speed, apex splits, and repeated edits.
`rage_firing_regression.cpp` checks pre-prediction ownership while attack is held,
stale/grounded request rejection, and preservation of the selected simulation
tick and fractional time. Recovered air-stop scalar cases and artifact provenance
are documented in `project/core/features/combat/NW_AIRSTOP.md`.
Native services are substituted; these tests do not measure server hit rate.

# Memory string regression test

From an x64 Visual Studio Developer Command Prompt, create and enter a temporary
build directory. Compile `memory_read_string.cpp`, `project/utilities/memory/memory.cpp`,
and `project/utilities/logging/impl/console.cpp`, with `project` on the include path:

```bat
cl /nologo /std:c++latest /EHsc /O2 /Gy /MD /I<repo>\project <repo>\tests\memory_read_string.cpp <repo>\project\utilities\memory\memory.cpp <repo>\project\utilities\logging\impl\console.cpp /Fe:memory_read_string_tests.exe /link /OPT:REF /OPT:ICF
memory_read_string_tests.exe
```

Replace `<repo>` with the checkout's absolute path; quote paths containing spaces.
The test uses two allocated pages, with the second protected by `PAGE_NOACCESS`.
It checks normal and empty strings, bounded reads, null and inaccessible pointers,
a terminator at the page boundary, an inaccessible byte after a readable prefix,
address overflow, and restoration of the diagnostic probe scope after a fault.

The reported 2026-11-18 startup crash occurred at `velocity.dll+0xDD597` in the
previous Release DLL (SHA-256
`d56d3032e00df821ead23671d7f92f440944dbfaf20e977dd91adab7606363cc`).
Visual Studio `dumpbin /disasm` shows the instruction as
`cmp byte ptr [rdx+r8],cl`, inside `memory::read_string`'s unguarded byte loop.
The subsequent 22:16 startup log identified paint-kit parsing as the failing
stage: records repeatedly had ID 5 or 6 and a string pointer of `0x8` at `+0x10`.
A read-only snapshot of that process showed sticker-related data behind the
map at schema `+0x2F0`. The user's reference project at
`D:\dd3\pawhook-main\pawhook-main\Andromeda-CS2-Base\Andromeda-CS2-Base`
defines `g_CEconItemSchema_GetPaintKits = 0x2A0` in `CS2/SDK/Update/Offsets.hpp`.
Its `CUtlMap<int, CPaintKit*>` and `CPaintKit` definitions match the node stride
and record fields already used here. Both schema readiness and paint-kit parsing
now use that shared `0x2A0` offset. The corrected parser still requires a live
retest; the game was closed after the snapshot.

# Command angle regression test

Anti-aim mode/config regression:

```bat
cl /nologo /std:c++latest /EHsc /O2 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\antiaim_options.cpp /Fe:antiaim_options_tests.exe /link /OPT:REF /OPT:ICF
antiaim_options_tests.exe
```

Checks legacy defaults and enum compatibility, custom/zero/jitter pitch, yaw
bases and offsets, jitter intervals and repeat determinism, signed spin speed,
manual overrides, invalid values and config serialization without user files.
The movement entry-point regression also replays held-W jumps with yaw offsets,
centered/random jitter, spin and pitch jitter while preserving the world path.

From an x64 Visual Studio Developer Command Prompt, in a temporary build directory:

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\command_angles.cpp <repo>\project\utilities\proto\proto.cpp /Fe:command_angles_tests.exe
command_angles_tests.exe
```

This checks actual protobuf angle writes: silent shots preserve the base command
when shot history exists, visible shots update the base, and commands without
history retain a firing direction. It also covers anti-aim command intent, pitch
limits, yaw wrapping, stale roll, explicit no-spread roll and invalid values.
The old `ProcessSubTickInput` hook restored a pre-input snapshot through
`SetViewAngles`; it was removed so normal input is processed without that write.
The installed client's setter writes to the latest queued input sample when
samples are pending, so it is not a read-only camera restoration operation.
These tests do not exercise the game's input loop; camera motion, silent shots,
anti-aim toggling and manual firing still need an in-game retest.

# Subtick movement and live-camera regression

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\subtick_movement.cpp /Fe:subtick_movement_tests.exe
subtick_movement_tests.exe
```

This checks the reference acceleration result, gravity, stamina recovery,
friction, analog and quantized movement, rotation into an anti-aim command frame,
subtick capacity, and replay of accumulated movement/yaw deltas. It also simulates
SendMove changing the live camera and queued input independently: restoration
must preserve camera intent, retain the queued sample and accept subsequent mouse
movement. The earlier camera-hook removal alone did not address command submission;
the new SendMove hook ports the reference's direct live-field restoration.

# Prediction and jump timing regression

The movement entry-point regression complements the timing/physics tests:

```bat
cl /nologo /std:c++latest /EHsc /O1 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\movement_features.cpp <repo>\project\core\systems\impl\input.cpp <repo>\project\utilities\math\math.cpp <repo>\project\utilities\proto\proto.cpp <repo>\project\signatures\patterns.cpp /Fe:movement_features_tests.exe /link /OPT:REF /OPT:ICF
movement_features_tests.exe
```

It exercises production bhop/strafe with unavailable command prediction and
weapon data, repeated held-jump commands, modern-jump cooldowns, fractional and
manual takeoff, engine landing fractions, trace fallback, both strafe toggles,
quantization and server autobhop. Shots, shift and ladders keep their priority.
Engine calls are substituted; this does not measure in-game movement speed.
The strafe performance regression checks adaptive sampling (24 samples for its
normal-server fixture) instead of the regressed fixed 8-sample cap. It sweeps all 64 takeoff fractions,
checks that crowded commands retain attacks and a reserved shot slot, and runs
100,000 production jump/strafe edits without native allocation. The reported
runtime excludes native movement prediction and does not measure in-game FPS.
The physics regression uses `strafe_reference.hpp`, an independent copy of the
original angle-based solver, to check the optimized vector math and at least 99%
retention of the dense strafer's full-jump speed gain across analog/quantized
input, low/high starting speeds, stamina and server acceleration settings.
The held-W regression runs production anti-aim movement correction before bhop
and strafing, then replays emitted movement over a 40-command jump. Both strafe
toggles, analog/quantized input, two edits per command and command yaw offsets of
0/90/180/-90 degrees must retain the same forward world trajectory. It also
checks native held/toggle/scroll semantics when movement buttons are rewritten.

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\movement_prediction.cpp <repo>\project\utilities\proto\proto.cpp /Fe:movement_prediction_tests.exe
movement_prediction_tests.exe
```

Checks native movement-layout assertions, resetting move data without losing
engine-owned vector storage, strict jump cooldown fractions, immediate grounded
takeoff, precise engine landing fractions, stale/end-of-command landings, and
reserving release/press plus a shot in a full 32-step list. Reservation must
preserve cumulative forward/left/pitch/yaw deltas, button events and the samples
adjacent to the landing boundary. The game's prediction loop and resulting
speed still require an in-game retest; these are component regressions.

# Double tap command ranges

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\command_repeats.cpp <repo>\project\utilities\proto\proto.cpp /Fe:command_repeat_tests.exe
command_repeat_tests.exe
```

Checks all three budget limits and missing convars, real-command preservation,
shot/button/subtick/aim changes, ignored protobuf fields, finite input, bounded
charging, release after server substitution, reduced budgets, duplicate and
missing commands, 150-slot ring wrap, reconnection, and normal versus zero-time
late prediction. Static binary findings and port limitations are recorded in
`project/core/features/combat/DOUBLE_TAP.md`. These tests do not execute either
the supplied DLL or the game's networking code.

The charging regression also exercises all combinations of FX prediction
options, repeated edits of one command, firing introduced by an overwrite,
retention of the preceding distinct input baseline, and actionable rejection
reasons. FX options must not be mistaken for shot events.

# Double tap weapon timing

```bat
cl /nologo /std:c++latest /EHsc /O2 /MD /I<repo>\project <repo>\tests\weapon_timing.cpp /Fe:weapon_timing_tests.exe
weapon_timing_tests.exe
```

Checks stock server echoes, exact timer-rule detection, restoring original
cooldowns, fractional attack boundaries, invalid clocks/cycles, bounded cooldown
reduction, integer overflow, tagged acknowledgements, ring wrap, reprediction and
pawn/weapon changes. These component tests do not execute native RunCommand or
prove two shots are accepted by a live server.

# Rage firing regression

```bat
cl /nologo /std:c++latest /EHsc /O1 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\rage_firing_regression.cpp <repo>\project\utilities\proto\proto.cpp <repo>\project\utilities\math\math.cpp <repo>\project\utilities\random\random.cpp <repo>\project\signatures\patterns.cpp <repo>\project\skeet\resolver.cpp <repo>\project\core\features\combat\impl\rage_resolver.cpp /Fe:rage_firing_tests.exe /link /OPT:REF /OPT:ICF
rage_firing_tests.exe
```

Runs production target selection, hitchance geometry, spread buffer handling,
accuracy queries and attack readiness against native-call substitutes. Checks
that a lethal head shot below hitchance cannot block a passing body shot, body
centers survive multipoint trimming, and no-spread retains lethal preference.
Weapon readiness must use the world-group clock despite a different controller
tick, respect fractional attack and weapon-switch cooldowns, and block reloads.
Accuracy refresh must restore the weapon state; shotgun output requires separate
arrays for every pellet. Unused engine/UI services abort if reached. These
component checks do not run the game's command processing or verify live shots.

The expanded Rage regression also checks small distant capsules, rotated/scaled
and translation-only boxes, invalid rotations, real weapon range even at zero
spread, nearer body-part occlusion, and head/body/edge shortlist diversity.
Cached center hitchance must be invalidated by changed accuracy. Synthetic native
trace contacts exercise the high-half segment index, contact creation after
bullet simulation, actual hitgroup decoding, solid cover rejection and invalid
indices. Trace cleanup must release both owned overflow buffers through the
native allocator and leave borrowed storage alone. Shoot-origin interpolation
must retain its matching time stamp and
exclusive newest boundary. Inaccuracy and spread must share one refreshed,
restored weapon state. These tests use substitutes, not the game's native trace.

The shot-policy regression checks every hitbox category against all 19 indices,
no-selection scanning/firing, head-only selection despite higher body damage,
base/override minimum damage across 0–130 and multiple health values, and final
shot rejection for disabled hitboxes, insufficient damage and failed hitchance.
Nospread must still pass ray geometry. Disabled feet cannot contribute to leg
hitchance, changed selection invalidates cached hitchance, and enabled Rage
prevents legit aim/trigger/RCS from editing its command.

# Resolver selector and Rage integration

```bat
cl /nologo /std:c++latest /EHsc /O1 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\resolver_regression.cpp <repo>\project\skeet\resolver.cpp <repo>\project\core\features\combat\impl\rage_resolver.cpp <repo>\project\utilities\math\math.cpp /Fe:resolver_tests.exe /link /OPT:REF /OPT:ICF
resolver_tests.exe
```

Checks supplied rounding precision at half-step boundaries, signed zero,
nonfinite inputs, all byte attempts and variant modes, wrapped yaw ordering,
unordered pose clamping and matrix copies. Production Rage record copies must
preserve captured bones and simulation timing, reuse cached selections and keep
in-flight snapshots alive when attempts change. Feedback is isolated by target,
serial, spawn and generation; stale or duplicate results cannot advance it.
Impact segments are checked against spherical/cylindrical capsules and oriented
boxes, including spread, occlusion and invalid inputs. The local +/-60-degree
hypotheses are an adapter for the missing variant generator; these tests do not
validate live animation reconstruction or resolver accuracy.

# Weapon cosmetic refresh regression

```bat
cl /nologo /std:c++latest /EHsc /O1 /Gy /MD /I<repo>\project <repo>\tests\weapon_cosmetics_regression.cpp <repo>\project\core\features\changer\impl\weapon_cosmetics.cpp <repo>\project\signatures\patterns.cpp /Fe:weapon_cosmetics_tests.exe /link /OPT:REF /OPT:ICF
weapon_cosmetics_tests.exe
weapon_cosmetics_tests.exe --missing
weapon_cosmetics_tests.exe --bad-target
```

The production refresh path runs against engine-call substitutes. Checks cover
the decoded material-owner pointer and call order, complete item identity and
paint attributes, changes to wear/seed/StatTrak with the same paint, matching a
HUD model by its weapon owner, late/recreated HUD models, silencer mesh bits,
restoring original fields/models and absent attributes, malformed attribute
lists and invalid wear. New purchases must complete econ initialization and
model loading, then survive one stable frame before capture/apply. Reused entity
indices with stale serials, deletion flags and HUD owners are rejected. Refresh
must not re-enter the weapon's network-update callback. Missing functions and a
mismatched decoded call target prevent writes and cannot report success. These
checks do not run the game's material generator; purchases and appearance require
an in-game retest.

# Subtick command reuse and allocation regression

```bat
cl /nologo /std:c++latest /EHsc /O2 /Gy /Zc:inline /MD /I<repo>\project <repo>\tests\subtick_reuse.cpp <repo>\project\core\systems\impl\input.cpp <repo>\project\utilities\proto\proto.cpp <repo>\project\signatures\patterns.cpp /Fe:subtick_reuse_tests.exe /link /OPT:REF /OPT:ICF
subtick_reuse_tests.exe
```

Exercises production command cleanup, message allocation and sorting against
arena substitutes for 100,000 repeated edits. Old analog/yaw and regenerated
jump events must not accumulate. Both attack transitions retain timing and
native deltas, all allocated message pointers remain unique/reusable, and even
a larger arena must respect the 32-step command limit. Repeated edits must retain
a shot reservation and perform no further native or heap allocations after
warmup. This component benchmark does not measure in-game FPS.
