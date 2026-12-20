# Double tap

Enable **Rage > double tap** together with ragebot. The default is off; the
setting uses the existing config and keybind system. The server's late-command,
message and substitute limits determine the repeat budget. Missing convars,
limits of one or less, and negative adaptive late-command limits disable this
port. No server convars are changed.

This port holds back commands whose inputs already match a repeated command,
then releases the repeated prefix with the next real command. It only charges
while grounded, walking, using a firearm and successfully predicting commands.
Changed aim/movement, button edges, meaningful subticks, firing history,
weapon selection and jump/use inputs are sent immediately. Existing command
messages, their shot history and camera angles are retained. The reference's
more permissive reconstruction and speculative airborne/landing checks are
not ported; those cases use normal command submission.

The `is_predicting_*` protobuf booleans are FX prediction options, not firing
events; they do not block charging and are retained. Repeated CreateMove edits
of the same command compare against the preceding distinct command. A later
edit that introduces a shot or changed input immediately makes that command real.

Only the newest-command query from the native movement-packet builder is
filtered. Its serializer includes the repeated prefix on release, including
commands the server has already substituted. The builder's first-command
bookkeeping is then updated to match the serialized range. An expanded range
that fails serialization falls back to the original range. Prediction and
input-generation queries still see the original command sequence. Late local
prediction uses zero frame time, both native late flags and the existing tick
base, following the supplied Reverie prediction source.

The detour is on client interface slot 18's wrapper, whose tail target is checked
against the native getter signature before installation. The getter itself
remains available to the existing lazy command-manager signature scans.

The native RunCommand hook also records weapon timers by command number. At
network-update stage 7, the real server acknowledgement selects the matching
prediction snapshot. Following the reference, exact corrections to the current
tick or cycle-minus-three select a timer rule; ordinary echoes do not enable
one. After a predicted shot changes both shots-fired and last-shot time, the
confirmed rule adjusts the next attack tick. Pawn or weapon changes clear the
rule and snapshots. Returning to the original timer clears an active rule under
the reference's comparison conditions.

With a confirmed rule, ragebot checks the native weapon world clock, attack
tick/fraction and owner next-attack time instead of its fixed two-tick firing
guard. A command already used for a rage shot cannot submit another shot on a
repeated CreateMove edit. Reload and ammunition checks still apply.

All four added hooks and the packet query/store, acknowledgement and weapon-clock
patterns must resolve before the feature can activate. The packet range and
acknowledgement offsets are decoded from native stores and checked for adjacent
fields; the acknowledgement excludes starved substitute commands. No DLL
address from the reference is used at runtime. Local pawn/controller/weapon
changes, death, map changes and sequence gaps discard the repeat state.

Diagnostics report `[double tap] repeat budget ...; network hook ...` and the
first repeatable command. Packet deferral and serialized repeat release have
separate activation messages. If charging never starts, a throttled message
reports the blocking condition, command numbers and FX options. Weapon diagnostics
report native prediction capture, confirmed timer rules and applied corrections.
While no rule is confirmed, a throttled acknowledgement sample shows whether a
matching prediction was captured and compares received/predicted timers. A zero
budget disables charging and timer handling. Component tests cover selection,
prediction and timer reconciliation; actual server acceptance, two-shot timing
and interactions with live prediction still require an in-game test.

## Static evidence

Target: `C:\Users\Admin\Desktop\REPurposes\nwcs2.dll` (15,042,048 bytes).
SHA-256: `6b0479eb5ec7bd1f6a146602bc4795f152c79c9de0add90c9dea3267be0df21d`.
Preferred image base: `0x180000000`. All reference addresses below are RVAs.

REA opened the native PE, but its Ghidra and IDA providers were not configured.
The observations below came from PE parsing, RIP-relative reference searches
and Visual Studio `dumpbin /disasm` on file bytes. They are static observations,
not recovered source, decompiler output or observations of the DLL running.
The reference DLL was not loaded or executed.

| Reference RVA | Observation |
| --- | --- |
| `0x6F6468` | Config string `ragebot.double_tap`. |
| `0x435150` | Reads `sv_late_commands_allowed`, `cl_usercmd_max_per_movemsg`, `cq_max_starved_substitute_commands`; positive-limit path takes the effective minimum, then subtracts one. Missing-convar path returns zero. |
| `0x434F90`, `0x434FF0` | Scan a 150-entry, 32-byte-stride command ring for trailing repeats and the preceding real command; validate the stored sequence before using a slot. |
| `0x4352F0` | Checks weapon/input state and remaining budget, compares movement, runs prospective movement checks and sets the current repeat decision. |
| `0x435DF0` | Finds the preceding real command, reconstructs a repeat through `0x268AD0`, then updates the repeat marker and saved angles. |
| `0x26A170` | Serialization interception trims trailing repeats and reinserts an earlier repeated prefix before a real command. Its stack/return-address shims are not copied into this project. |
| `0x268AD0` | Rebuilds view, buttons, movement fields and client tick from a preceding command; this port instead requires equivalent input and leaves generated commands intact. |
| `0x1CB880` | Wraps native RunCommand; calls post-prediction helper `0x43D1C0` after the original. |
| `0x43D1C0` | Compares shots-fired and last-shot time to the preceding tagged snapshot; saves the original attack timer, applies the learned correction and records the current command's prediction. |
| `0x43B910`, `0x43BBF0` | At stage 7, compare the acknowledged prediction with received weapon state to learn current-tick or cycle-minus-three timing. |
| `0x26A790` | Current-tick mode writes controller tick base; cycle mode caps primary cooldown at tick base plus rounded cycle ticks minus three, including revolver secondary cooldown. |
| `0x43BB90` | Reads the real acknowledged command, excluding starved substitutes; the offset is resolved from native engine stores. |

The reference also contains the strings `dp-budget`, `dp-repeat` and `dp-land`
along these paths. No behavior was inferred solely from the UI label.

The installed game binaries were separately inspected to locate compatible
integration points. These are their current file RVAs, not reference DLL RVAs:

| Module | RVA | Verified operation |
| --- | --- | --- |
| `client.dll` | `0x93D700` | Gets controller command manager, returns its sequence at `+0x5910`. |
| `client.dll` | `0xB659B0` | Client interface slot 18 tail-calls that sequence getter. |
| `engine2.dll` | `0x630E8` | Movement-packet builder calls client interface slot 18; return site is `0x630EE`. |
| `engine2.dll` | `0x62F60` | Native movement-packet builder. |
| `engine2.dll` | `0x60710` | Serializes a supplied command range through client interface slot 23 and writes the movement message's last command. |
| `engine2.dll` | `0x63396` | Stores the packet's first/last sequence at client `+0x2CCFA0`/`+0x2CCFA4`; offsets are decoded from these instructions. |
| `client.dll` | `0xA6DBC0` | Native RunCommand; movement services' owner pointer is at `+0x38`, command number at command `+8`. |
| `client.dll` | `0xAA2D30` | Native weapon world clock, returning tick/fraction for the weapon's world group. This firing-clock integration also follows the supplied Reverie WeaponReady source. |
| `engine2.dll` | `0x695BD` | Real acknowledgement and acknowledgement-with-substitutes stores; decoded offsets are `+0x2C3578` and `+0x2C357C`. |

Each of the eight new patterns matched exactly once in its specified installed
module. End-to-end equivalence with the reference has not been established.
