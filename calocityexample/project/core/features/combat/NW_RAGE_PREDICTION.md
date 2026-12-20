# Rage prediction adapted from nwcs2.dll

The supplied artifact is `C:\Users\Admin\Desktop\REPurposes\nwcs2.dll`, SHA-256
`6b0479eb5ec7bd1f6a146602bc4795f152c79c9de0add90c9dea3267be0df21d`.
Image base is `0x180000000`. Static IDA/Hex-Rays 9.4 extraction reused the
matching private database from the air-stop investigation. Sixteen extracted
function byte ranges were compared with the supplied PE; all matched. The
extracted pseudocode, bytes, call references, accuracy assembly/constants and
`byte-verification.json` are in `bin/nwcs2-rage-prediction`. No DLL entry point,
TLS initializer or game process was executed for this analysis. REA native
providers were unavailable in the preceding investigation; these observations
come from the installed IDA command-line engine, not REA runtime Evidence.

## Observations

| RVA | Static behavior |
| --- | --- |
| `0x471510` | Rage entry obtains command-minus-one state from a command-tagged ring, checks record/player identity and state flags, copies that state, and sets the next predicted tick before command processing. |
| `0x466580` | Copies movement state into a separate context and refreshes its references/settings. |
| `0x4735D0` | Constructs an owned command description, including movement and timed input/history. |
| `0x45AD20` | Advances the copied simulation state by one command, increments its tick and sets tick fraction/frame time. |
| `0x45D020` | Bounded lookahead clones each command, applies stopping, advances the snapshot, and tests speed and state conditions on that endpoint. |
| `0x45CC00` | Builds per-step predictions containing position, time and weapon state; it does not combine terminal velocity with an independently estimated travel time. |
| `0x47D300` | Chooses recovery time from stance, recoil and transition fields, including the observed final-time sentinel fallback. |
| `0x47D4F0` | Movement accuracy normalizes horizontal speed between `.34` and `.95` of weapon max speed. Running applies `pow(ratio, .25)`; walking uses the linear ratio. Adds the copied accuracy penalty. |
| `0x47D770` | Recovers penalty toward stance accuracy by `exp(-ln(10) * dt / recovery_time)` and updates copied weapon state. |

The quarter-power and logarithmic constants were checked in assembly because
decompiler output omitted some floating-point arguments. The original custom
movement dispatcher also implements collision, jumping, air movement and other
engine behavior. No undocumented DLL context offsets are used as game offsets.

## Production adaptation

`rage_prediction.hpp` owns its input/output state. Ground stop lookahead advances
origin, velocity, stamina, time and accuracy together, bounded to 16 ticks. The
first interval respects the state's fractional time. Native player-hull sweeps
provide collision results; bounded wall sliding preserves tangential velocity.
Each endpoint must retain walkable ground support. Ledges, steep/step contacts,
all-solid/invalid traces and non-converging simulations return no forecast.

`rage::predict_stop` captures the current predicted local state, live server
movement convars, current collision hull and weapon-mode accuracy/recovery
fields. It anchors the copied penalty to the refreshed current accuracy, then
returns eye, velocity, tick/fraction, elapsed ticks and accuracy from the same
endpoint. The former independent near-zero-velocity and shorter stop-time
calculations have been removed. The result plans stopping only; it does not
submit a future shot or replace the actual current-command hitbox/damage gates.
An unavailable forecast retains the existing current-target stop decision.

The live current-command movement backend remains the existing engine predictor.
Sparse commands now allocate/synchronize their button protobuf before prediction,
using the command's native direct/indirect arena. Repeated edits reuse it. Shoot
history uses the actual active prediction target tick, including late commands
whose tick does not advance, rather than always adding one to the pre-state tick.

This preserves the DLL's copied-state/coherent-endpoint design in the existing
codebase; it is not its complete custom engine or a full binary-equivalent
transplant. Air-stop continues through its separately recovered pre-prediction
path. Ground lookahead holds the captured stance/hull and current collision
world. Weapon mode and recoil-dependent recovery parameters remain captured
values throughout lookahead; no future attacks are simulated. Changing stance,
moving platforms, stairs and future world changes are
outside that forecast model. Unsupported geometry is rejected conservatively.
The broader speculative `prediction::simulate` fallback is not used by Rage.

## Verification

- Pure tests cover coherent one-tick/partial-tick horizons, recovered movement
  accuracy and penalty recovery, walls/slides, unsupported terrain, invalid
  inputs and bounded work, with unchanged source snapshots.
- Rage integration tests use the production forecast adapter and native-call
  substitutes to check hull use, endpoint fields, late-command shoot history,
  blocked/unsupported worlds and unchanged live state.
- Sparse-button tests check held/changed/scroll state, direct/indirect arena
  allocation and reuse across edits.

These checks and the Release build do not establish native server execution,
in-game hit rate or complete equivalence with the reference DLL.
