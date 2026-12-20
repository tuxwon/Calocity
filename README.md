# Calocity

Calocity is a Rust port of the Velocity CS2 internal cheat. It builds one
64-bit Windows DLL and runs inside the game process.

This is the first release. It builds and runs, but many feature modules are not
finished yet. See [Status](#status) before you use it.

## Build

You need:

- Windows 10 or 11, 64-bit
- Rust stable with the MSVC toolchain

Build from the `calocity` folder:

```sh
cargo build --release
```

The DLL is at:

```
calocity/target/release/calocity.dll
```

## Inject

1. Start Counter-Strike 2.
2. Inject `calocity.dll` with a standard DLL injector.
3. Press `INSERT` to open the menu.

The menu key can be changed in the **Misc** tab.

## Manual map

Manual mapping is supported. The mapper must copy the image with its PE
headers, apply base relocations, resolve imports (including API-set and
forwarded exports), keep the import table readable, and call the DLL entry
point with `DLL_PROCESS_ATTACH`. The DLL finds its own image base through a
base relocation, so it does not need a loader module entry. The `vertdll.dll`
import redirect runs during startup in both injection modes.

The log is written to:

```
%TEMP%\calocity\calocity.log
```

## What works

- D3D11 renderer: draw lists, three layers, font atlas, rounded shapes, blur
  and SVG textures.
- Menu with 7 tabs and live settings: Rage, Legit, Anti-Aim, Players, Skins,
  Misc, World.
- Watermark and keybind list.
- Ragebot: FOV, hitchance, minimum damage, hitbox selection, visible-only aim.
- Legitbot: smooth aim, FOV, recoil control, triggerbot.
- Anti-aim: pitch, yaw base, jitter, spin, manual left/right.
- ESP: bounding box, health bar, name, weapon, skeleton, info flags.
- HUD: crosshair, scope overlay, velocity counter.
- Bullet impacts, hit marker, hit and miss logs.
- Camera FOV and aspect ratio.
- Movement: bunnyhop, auto strafe, slow walk, edge jump/stop/bug, jump bug,
  fast ladder, moonwalk.
- Skin changer catalog and skin editor UI.

## Status

Not finished yet:

- Chams and glow.
- Full skin, glove, knife and agent writes to game items.
- Backtrack, double tap, quick peek, duck peek, zeusbot, knifebot, auto buy.
- Scene visuals, smoke removal, projectile trajectory, dlight, scoreboard
  weapons.
- Subtick strafer and test strafer.

Do not use this build expecting these features to work.

## Layout

```
src/
  addresses.rs      module and global addresses
  memory.rs         read/write and signature scanning
  signatures/       generated signature table
  hooking.rs        MinHook wrapper
  hooks.rs          game detours
  systems/          entities, local player, tracing, prediction, bones, view
  rendering/        D3D11 renderer, theme, widgets, menu
  features/         combat, esp, misc, world, changer, movement
  settings.rs       live settings tree
native/             font and SVG bridges
tools/              signature table generator
assets/fonts/       embedded font faces
```

## Notes

- The C++ reference in `project/` is read-only. Calocity never modifies it.
- Settings are runtime atomics, so menu and game threads share them safely.
- Entity and local-player updates are rate-limited to avoid frame stalls.

## Licence

Use at your own risk. This project is for research and education only.
