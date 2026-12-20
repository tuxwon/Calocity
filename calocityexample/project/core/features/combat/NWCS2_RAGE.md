# Rage changes from nwcs2.dll analysis

The subsequent prediction adapter is documented in `NW_RAGE_PREDICTION.md`.

The previous Reverie gun-path port was removed. The earlier Rage/lag-record
interfaces and resolver were restored from the original local archive and
successful changes recorded before the Reverie task. The menu, cosmetics,
movement fixes and earlier double-tap implementation remain separate.

## Evidence

Target: `C:\Users\Admin\Desktop\REPurposes\nwcs2.dll`, 15,042,048 bytes.
SHA-256: `6b0479eb5ec7bd1f6a146602bc4795f152c79c9de0add90c9dea3267be0df21d`.
Preferred image base: `0x180000000`. Addresses below are RVAs.

REA identified the native PE. Its native analysis providers were not configured;
the installed IDA Pro/Hex-Rays 9.4 was used directly in unattended static mode.
The DLL was not loaded into the game. Analysis also compared two recovered
components against original machine-code routines in a private analysis image,
using synthetic buffers. The PE entry point, TLS and import initialization were
not run. The component tests did not attach to or modify a game process.
Selected pseudocode and call/reference metadata are retained under
`bin/nwcs2-analysis/`. Decompiled types and inferred field meanings require care:
these are analysis artifacts, not original source or proof of runtime behavior.

| RVA | Observed behavior |
| --- | --- |
| `0x4460E0` | Builds per-radius caches of 64 two-dimensional offsets and dispatches record/point scans. |
| `0x4429B0` | Generates scan work for records and candidate shoot positions. |
| `0x442E40` | Compares candidates across three modes and two selection stages using minimum-damage, kill and body probabilities, expected damage, record and geometry criteria. Thresholds include 0.15/0.07 probability differences, 0.05 body-probability tolerance and two expected-damage points. Context +104 is adjusted health; +108 is minimum damage. |
| `0x46DD40` | Intersects target shapes and chooses among hit groups, rather than assuming an aimed point identifies the part actually hit. |
| `0x46D9A0` | Iterates 24-byte bullet contacts. A contact's segment index is the uint16 at +0x12: the high half of the handle at +0x10. Tests the target identity, segment type byte at +0x33 and actual hitbox group at +0x38. |
| `0x446AD0` | Subtracts interpolation time and interpolates between adjacent stored shoot positions, with an origin/view fallback. |
| `0x475F60` | Chooses one history entry, stores its paired player/render time and aim, and updates that entry's firing state. |
| `0x47D770` | Updates weapon accuracy state and reads related weapon fields before further prediction/shot work. |

## Adaptation

This is a targeted reconstruction of useful behavior in the existing codebase,
not a complete transplant of the DLL's classes, thread scheduler or prediction
system. `nw_rage.hpp` contains the contact layout, comparison helper and new
finite-segment geometry. The comparison adapts the DLL's default damage
preference to our damage/hitchance values; it does not reproduce every optional
selection mode or every inferred internal field.

- Bullet contacts now use their high-half segment index, bounded by the actual
  contact/segment counts after simulation. Native hitbox identity/group is used
  when available. Solid cover and invalid contacts cannot produce a valid shot.
  Owned overflow buffers are released when the trace ends.
- Capsule intersections use double intermediates. Small capsules at long range
  retain their radius. Scans use the captured record's full bone array and bone
  scale. The skeleton bone count comes from +0x1D4, instead of pointer bytes.
- Hitchance always checks geometry and actual weapon range, including zero
  spread. For Rage records it considers nearer body parts, so an arm hit cannot
  count as a head hit. Engine-generated spread samples remain cached here;
  the DLL's large angle table and its probability approximation are not copied.
- Hitbox transforms and conservative bounds are prepared once per hitchance
  evaluation rather than per spread ray. Center results are reused only while
  inaccuracy and spread are unchanged.
- Every selected record remains eligible for evaluation. A direct hit alone no
  longer stops the history search. Centers suppress edge points only after
  meeting hitchance, and an aimed point must match the traced hit group. The
  bounded shortlist retains a head center, body center and edge candidate before
  filling by score, so many failing centers cannot exclude every exposed edge.
- Passing hitchance outranks failed candidates. Usable lethal shots lead, then
  material probability/damage differences and stable center/recent-record ties.
- Shoot origins are interpolated at the same sample time whose player stamp is
  submitted. The predicted controller clock replaces stale frame-ring timing.
  Gun submission updates the selected last history entry and leaves the others
  intact. Failed history submission does not register a shot.
- Inaccuracy and spread come from one refreshed weapon state, which is restored
  after querying. The existing resolver's selected bones supply scanning,
  hitchance and the native hitbox-transform hook; its selector and feedback
  remain unchanged.

The DLL uses a custom trace callback and target insertion path. This adaptation
uses the existing engine trace and resolver hook instead; it does not copy the
DLL's player-exclusion mask without its corresponding target insertion.
Its command reexecution, anti-aim and double-tap internals are not changed here.

## Validation limits

Separate research under `bin/nwcs2-analysis/recovered/` contains the recovered
selection/probability routines; these files are not linked into the product.
Selection matched 25,000 synthetic comparisons against RVA 0x442E40. Probability
matched 6,000 comparisons against RVA 0x443730 with vertical capsules and zero
range falloff. The JSON reports describe this limited coverage; neither result
establishes complete Rage equivalence. The production adaptation continues using
the existing engine spread sampling and prediction interfaces.

Production code is exercised with engine-call substitutes for long-distance
capsules, weapon range, zero-spread rejection, nearer hitgroup blockers, trace
decoding and invalid/blocked contacts, interpolation timing, restored accuracy,
target selection and firing cooldowns. Resolver tests independently check the
supplied selector, cached records and feedback. These checks and a Release build
do not establish live-server hit rate, native trace execution or equivalence
with the reference DLL. Gameplay accuracy still requires testing.
