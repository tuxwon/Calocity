# Rage firearm shot policy

The six hitbox controls are hard filters: head, chest, stomach, arms, legs and
feet. An empty selection produces no firearm scan, automatic shot or revolver
cocking. Taser and knife remain separate features with their own controls.
Scanning, shortlisting and final shot emission enforce the same current selection
and minimum damage. A penetration result must identify the intended hitbox;
matching only its hitgroup could accept a disabled foot as a leg hit.

Minimum damage 1–100 is an absolute threshold. Values 101–130 mean target HP
plus 1–30, consistently for normal and override damage. For example, 101 requires
101 damage against 100 HP or 41 damage against 40 HP. A normal threshold of 90
continues to require 90 even against a wounded target. The menu displays HP-plus
values explicitly. An enabled damage override replaces the normal threshold.

Hitchance uses the nearest intersected body part and the selected hitbox mask;
feet and legs remain distinct despite sharing hitgroups. Selection changes
invalidate cached center hitchance. Nospread uses zero-spread geometry instead
of unconditionally declaring 100% chance, and final emission rejects failed
hitchance. Invalid accuracy states do not generate automatic shots. Autoscope
waits for the scoped state before issuing a normal firearm shot.

When Rage is enabled, legit aim, trigger and standalone recoil correction defer
to it, preventing a second system from changing its selected target or shot
angles. Manual user attacks are retained.

The Scout's existing Autostop control also owns air movement while a
damage-eligible target is available and the weapon is ready. Its air branch is
adapted from the supplied nwcs2.dll routine at RVA 0x45BBE0: brake toward
weapon maximum speed * .34 * .99, then hold neutral input instead of alternating
with strafing. Quantized movement uses full counter-input; analog input scales
only the excess speed. An apex crossing splits the command on the native timing
grid and recalculates stamina and air acceleration. Jump/attack events remain.

The previous command's target selection schedules the next airborne command.
The brake replaces strafe input before start_command prediction, so Rage uses
the transmitted movement's predicted accuracy. Held attack does not disable it.
Takeoff itself stays with ground movement/bhop; no air approximation replaces
its ground friction. The regular stop branch is ground-only. Custom acceleration
that would reverse velocity additionally uses a timed release. This is an
adaptation to this command pipeline, not a claim of complete NW reconstruction.
See NW_AIRSTOP.md for artifact identity, recovered routines and limitations.

Shot history retains the selected record's simulation tick and fraction instead
of advancing it by a tick. Shot diagnostics save the selected hitbox and its exact
bone, including bones outside the visual skeleton's first 27 entries. Occlusion
requires an impact before the first intersection of that saved shape; current
target position and root-distance heuristics do not determine the reason.

Stop lookahead now uses a copied movement/weapon snapshot with bounded hull
traces and a coherent origin, velocity, clock and accuracy endpoint. Active
late-command shoot history uses the actual prediction tick. Sparse commands
synchronize their native button protobuf before movement prediction. See
NW_RAGE_PREDICTION.md for recovered routines and the adapter's terrain limits.

Logging pairs command identities with local weapon_fire, bullet_impact and
player_hurt events. Penetration impacts remain on their active fire and retain
the farthest endpoint. A confirmed hurt overrides miss inference, including death
events with only a controller. Miss display requires either fire or matched
impact confirmation and a one-second grace period; resolver miss feedback still
requires both. Records remain for three seconds after their latest
event, so a late hurt retracts its miss log before resolver miss feedback. Event
payloads do not contain a shot identifier, so correlation still depends on event
order and target identity. Commands without confirmed fire/impact expire silently.

`tests/rage_firing_regression.cpp` exercises production scan/selection/emission
guards, hitbox masks, damage boundaries, geometry/cache rules and legit ownership
with native services substituted. These checks do not establish in-game hit rate
or validate resolver hypotheses or native server shot processing.
