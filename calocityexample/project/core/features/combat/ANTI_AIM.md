# Anti-aim controls

The Anti aim tab exposes two scrollable columns. Existing pitch enum values
and config keys are retained; the default output remains down pitch with
backward yaw and the existing 33-degree compensation when enabled.

- **Pitch:** none, down, up, zero, custom, or jitter. Custom and jitter endpoints
  range from -89 to 89 degrees. Jitter alternates between the ordered endpoints
  at the selected interval of 1–64 commands.
- **Yaw base:** backward, forward, left, or right relative to the live camera.
  **Yaw offset** adds -180 to 180 degrees.
- **Yaw modifier:** none, centered jitter (±range), offset jitter (0/range),
  random jitter (within ±range), or spin. Jitter range is 0–180 degrees and its
  switch interval is 1–64 commands. Signed spin speed supports both directions,
  from -720 to 720 degrees per second on the command clock.
- **Static manual directions:** manual left/right bypass the yaw modifier.
  Yaw offset and roll compensation still apply. Manual directions remain relative
  to the live camera regardless of the chosen yaw base.
- **Compensate roll:** its popup adjusts the existing yaw compensation angle
  from -90 to 90 degrees. This does not introduce command roll.

Every setting participates in the existing config registry. The indicator follows
the final yaw. Jitter and spin derive their phase from the command number, and
random jitter uses a stateless integer mixer, so repeated command edits produce
the same angles. These modes add no traces, allocations or subtick samples.

The existing shot/use/grenade/ladder/noclip guards, live-camera isolation and
movement correction remain in the command path. Held movement is captured before
anti-aim correction so generated directions do not become new player input.

`tests/antiaim_options.cpp` checks legacy defaults, modes, limits, timing,
determinism and config roundtrips. `tests/movement_features.cpp` also replays
held-W jumps with custom offsets, pitch jitter and animated yaw modes through
the production movement correction/strafer paths. Native engine processing,
network acceptance and the rendered menu need an in-game retest.
