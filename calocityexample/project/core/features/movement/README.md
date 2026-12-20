# Subtick strafer

Enable **Misc → Movement → autostrafe** or **subtick strafer**. Both now use the
reference strafer, with the older strafers retained for stopping/fallback paths.
The reference path takes priority when it produces movement steps. It skips
grounded commands except an actual takeoff, as well as ladders, noclip, shift,
jumpbug, shots and autostops.

The implementation adapts `CMovement::AirStrafer` from the supplied reference:
`C:\Users\Admin\Downloads\reverie fix\reverie src\solution\Features\Movement\Movement.cpp`.
It retains the acceleration model, stamina recovery, ascent friction, speed
limits, crouch scaling, quantized yaw deltas and 1/64 fraction timing. It uses
this project's prediction snapshot, convars and protobuf allocation helpers.
It reserves existing steps and a shot slot, caps the list at 32 steps, sorts
steps by time, and keeps the final movement from being cleared by CreateMove.
The shared strafer chooses between 8, 12, 16, 24 and the available command budget
to retain at least 99% of the estimated dense-list acceleration gain. The fixed
8-sample cap caused a normal-server speed regression and has been removed from
this path. Low-speed input retains the original density because target alignment
also affects its acceleration. Legacy fallbacks retain their 8-sample budget.
The 32-step command capacity remains a safety limit. Direction vectors are built
once per command; the solver rotates them directly instead of converting through
atan2/acos/sin/cos for every analog sample. Uniform-state budget selection uses
an analytic gain calculation; stamina/friction transitions use a bounded replay.
The reference path reduces its sample count for late takeoffs and distributes
samples over distinct 1/64 timing boundaries, preserving the exact first jump
fraction and the remaining airborne time without zero-duration samples.
Reverie's separate duck-boost and peek-assist implementations are not imported.

Repeated edits compact away the previous movement/jump samples before prediction
and rebuild them from the current command buttons. Attack transitions and their
native timing/aim data remain intact. Cleared protobuf messages stay in the
arena for reuse; the shared allocator and every strafe fallback respect the
32-step limit. Sorting uses stable insertion without a temporary heap buffer.

CreateMove captures held input before anti-aim changes movement coordinates and
passes it to the shared strafer. W must remain forward player intent even if
anti-aim's takeoff correction encodes it as IN_BACK in the command frame. Both
anti-aim correction and strafe output update held, toggle and scroll state using
the native button transition rules. Generated directions cannot become new
opposing-key presses in the strafer's input history.

## Prediction and jump timing

The command pipeline now follows the relevant normal-command prediction order
from `solution\Features\Prediction\Prediction.cpp`: update pending commands while
temporarily selecting the previous command number, validate the local prediction
context, capture movement state, prepare jumps/strafe, and simulate the edited
command with movement-service slots 37/50/39/43 and the native movement/impact
helpers. Input backup/restore ranges, the movement-player pointer, temporary
global time/thread fields and prediction mode follow the reference. Finishing
the command commits input state and releases forced jump buttons. The legacy
speculative grenade simulation is not nested inside an active command prediction.

Landing callbacks collect the engine's landing fraction. Bhop uses modern-jump
press timing and `sv_jump_spam_penalty_time`, emits release/press at the same
allowed fraction and enables strafing on the takeoff command. Jumpbug also uses
the captured landing when command prediction is active. Analog steps can be
merged away from a landing boundary to reserve button events without dropping
cumulative movement. Trace-based movement remains a fallback if normal command
validation fails. With Rage > double tap enabled and a positive server repeat
budget, grounded late commands use zero frame time and retain the server tick;
airborne and jumping late commands still fail validation.

The command-number field is correctly represented as a 32-bit number followed
by simulation time. The native move-data offsets are compile-time checked
against Reverie's assertions. Its prediction-context stride `0xB8` was also
confirmed in the installed client's prediction-update instructions. The six
new helper patterns each have one executable-section match in that client.
The first successful use logs `[prediction] engine movement active`; a context
rejection logs command/tick details once.

The reference also preserves `current_move_data.viewangles` around `SendMove`
in `solution\SDK\Hooks\Hooks.cpp`. The new hook follows that behavior, restoring
only the live view field at input `+0x688`; it does not call `SetViewAngles` or
overwrite queued input samples. The signature has one match in the installed
build 14198 client, at RVA `0xCE1D00`. Camera rendering and anti-aim intent now
read the live field rather than potentially modified queued angles.

The physics and camera-isolation regression is `tests/subtick_movement.cpp`.
Timing, native-data reset and lossless event reservation are tested in
`tests/movement_prediction.cpp`.

## Movement fallback repair

Grounded bhop now generates a release/press pair before prediction even if the
normal command prediction context is unavailable. The fallback reads the modern
jump cooldown in the pawn's world clock, preserves held jump intent, and uses
the same bounded event reservation for landing jumps. Fractional cooldowns are
handled before prediction, so takeoff can strafe in that command. Fresh manual
jumps and server autobhop also enable takeoff strafing with client bhop disabled.
Ladder/noclip input cannot enter either jump path.

The shared auto/subtick strafer no longer requires a valid combat weapon context;
movement-service and server speed limits remain available without it. A valid
weapon context still supplies its additional speed limit. Ground takeoff samples
start at the scheduled jump fraction. Both older strafe fallbacks now query
`C_BaseEntity` for move type. Rage code and command-prediction ordering are
unchanged by this repair.

`tests/movement_features.cpp` runs the production bhop and subtick strafer entry
points with prediction available/unavailable, repeated edits, missing weapon
context, fractional/manual takeoffs, server autobhop, both strafe toggles,
quantization, landing traces, and shot/shift/ladder guards. Native calls and local
state are substituted; it does not establish in-game movement speed.
Actual movement gain, anti-aim camera motion and mouse input require an in-game
retest with the rebuilt DLL.

The entry-point regression also checks all 64 takeoff fractions, crowded commands
with retained attack transitions, and 100,000 repeated jump/strafe edits. An
ordinary takeoff in its normal-server fixture produces 26 total steps (2 jump
events plus 24 strafe samples) instead of filling 31 slots with Rage enabled.
`tests/subtick_movement.cpp` compares the optimized solver against the original
angle-based solver and checks that full-jump acceleration retains at least 99%
of the original dense result across analog/quantized modes, multiple speeds,
air acceleration values and stamina states. Its printed runtime substitutes
native prediction and is a component benchmark, not an in-game FPS measurement.
