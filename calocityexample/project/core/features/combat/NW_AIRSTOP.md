# Air-stop recovery from the supplied artifact

Target: `C:\Users\Admin\Desktop\REPurposes\nwcs2.dll`

SHA-256: `6b0479eb5ec7bd1f6a146602bc4795f152c79c9de0add90c9dea3267be0df21d`

Image base: `0x180000000`. IDA/Hex-Rays 9.4, static analysis only. The REA
connection identified the PE but reported no configured native provider. The
installed IDA command-line engine was used directly on a private copy of a
matching existing database. Its recorded input digest was checked before use.
Fresh pseudocode, references and extracted function bytes are retained under
`bin/nwcs2-airstop`; `byte-verification.json` compares the recovered functions
with the supplied PE. No target entry point, game process or target DLL code
was executed. These are ordinary IDA observations, not REA runtime Evidence.

Observed routines:

| Address / RVA | Observed behavior |
| --- | --- |
| `0x18045BBE0` / `0x45BBE0` | Stop routine. Tests grounded state at context +104. Air branch removes earlier generated movement, computes desired speed from context +308 multiplied by `.34` then `.99`, and counteracts only excess horizontal speed. Analog counter-input scales by excess divided by air acceleration gain; a quantized flag forces full counter-input. Below the threshold it emits no new counter-acceleration. |
| `0x18045B7D0` / `0x45B7D0` | Computes interval movement speed, squares the remaining stamina scale, recovers stamina over the interval, and applies duck-fraction speed scaling. |
| `0x18045B910` / `0x45B910` | Converts command movement into normalized horizontal wish direction and speed. |
| `0x18045BB30` / `0x45BB30` | Removes earlier generated movement entries before replacing them. |
| `0x180430790` / `0x430790` | A caller constructs movement context, invokes the stop routine, then copies the edited command back. |

The air branch has two paths. The usual path uses a full tick. When positive
vertical velocity crosses zero within the tick and the caller permits splitting,
it rounds the apex fraction upward on the 1/64 grid, creates movement before and
after that fraction, and recalculates interval speed/acceleration. The recovered
context uses live `sv_airaccelerate` and `sv_air_max_wishspeed` values with saved
context values as fallbacks.

Implementation decisions for this codebase:

- Use the recovered threshold, stamina scaling, full quantized counter-input,
  neutral hold, and apex split; retain the engine's vertical movement.
- Schedule from the preceding damage-eligible target and validate readiness,
  weapon and airborne state before prediction. This avoids replacing already
  predicted movement after Rage calculates accuracy. A newly acquired target
  starts braking on the next command; a lost target can retain one command of
  braking.
- Keep existing jump and attack button entries and mask previous analog impulses
  by native held-direction bits. The held attack button does not cancel stopping.
- Leave the takeoff command to ground/bhop physics and disable the old airborne
  fallback. Below accurate speed, retain neutral movement ownership so strafing
  cannot immediately undo the stop.
- Exclude ladders/noclip. Preserve the predicted movement's base yaw on firing
  commands; history supplies shot angles and visible aim updates the camera.
- For custom acceleration large enough to reverse horizontal velocity, add a
  timed release. This guard is specific to this adaptation.

The recovered routine is not called in-process and its structure/offsets are not
copied into the game SDK. Decompiler output has incomplete types and reports
warnings around inferred read-only globals. Tests check the observed scalar
cases, emitted subtick trajectories, apex timing and production scheduling;
they do not prove full equivalence or establish in-game hit rate.
