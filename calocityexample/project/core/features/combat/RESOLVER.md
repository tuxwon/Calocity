# Resolver adapter

Rage → General → resolver enables the supplied `skeet::select_resolver_variant`.
It defaults off for existing configurations. Its popup selects center-first
(native modes 1/2) or yaw-delta ordering (mode 3, the default order).

The selector preserves the supplied ceil/difference rounding, byte attempts,
strict >180 wrapping, zero/NaN sign branch, unordered pose clamp and matrix copy.
The supplied addresses and record offsets are documentation, not CS2 offsets.
`project/skeet/core.hpp` adapts matrices to this project's 128 position/scale/
quaternion bone transforms. No native code at those addresses is called.

The supplied code does not build animation variants. This adapter generates
local +/-60-degree world-yaw hypotheses about the captured pawn origin and
retains the captured center pose. These are rigid yaw hypotheses, not recovered
Skeet animation reconstruction or proof of a player's real yaw. The normalized
pose parameter is retained in the selected record; it is not written to an
unverified CS2 animation-graph field.

Rage lazily caches a selected copy for each scanned lag record and attempt.
Scanning, hitchance, penetration and its native hitbox-transform hook all use
that copy. Original lag records remain intact for other consumers. Candidate
ownership keeps a snapshot alive through scan/shot submission, and shot feedback
copies the selected hitbox/bone instead of retaining engine pointers.

Confirmed hits retain the successful attempt. A miss advances once only if a
confirmed impact segment intersects the selected hitbox and existing diagnostics
find no spread, occlusion, prediction or shot-origin mismatch. Feedback is
independent of hit/miss log visibility. A generation stamp rejects duplicate or
late results after attempt, mode, round, respawn, serial or target changes.
Tracker state is synchronized across command/event/render processing.

Miss feedback waits until the shot tracker's late-hurt retention period expires
(three seconds after its latest event). A confirmed hurt cancels a provisional
miss log and prevents miss feedback. Unacknowledged commands and shots without
impact confirmation do not advance the resolver.

Component tests validate the selector and integration; in-game resolver accuracy
and the yaw-hypothesis model require gameplay testing.
