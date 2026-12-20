# Calocity

Calocity is a Rust port of the Velocity CS2 internal cheat. It builds one
64-bit Windows DLL and runs inside the game process. The game logic is written
in Rust and mirrors the C++ reference in `calocityexample/project/`.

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

## Features

- **Renderer**: D3D11 draw lists with three layers, font atlas, blur, rounded
  shapes, SVG icons and an ImGui menu plus a built-in fallback menu.
- **HUD**: watermark, keybind list, bomb timer, spectator list, crosshair,
  scope overlay, velocity counter.
- **Ragebot**: FOV, hitchance, minimum damage, hitbox selection, backtrack,
  double tap, quick peek, duck peek, zeusbot, knifebot, auto buy.
- **Legitbot**: smooth aim, FOV, recoil control, triggerbot.
- **Anti-aim**: pitch, yaw base, modifiers (jitter, spin), manual left/right,
  hide shots, avoid backstab, direction indicator.
- **ESP**: bounding box, health bar, name, weapon, skeleton, info flags,
  player and item chams, glow, ground-item labels.
- **Skin changer**: skins, gloves, knives and agents.
- **Movement**: bunnyhop, auto strafe, subtick strafer, test strafer, slow
  walk, edge jump, edge stop, edge bug, jump bug, fast ladder, moonwalk.
- **World**: skybox, fog, scene lighting, smoke removal, dynamic light,
  weather and removals.
- **Misc**: camera FOV, aspect ratio, thirdperson, viewmodel offset, reveal
  radar, name changer and clantag, killfeed preservation, event logs.

## Status

Still missing or incomplete:

- Saving and loading settings to disk (the C++ `config` system has no Rust
  equivalent yet).
- Projectile trajectory overlay.
- Some ragebot sub-features are simplified compared to the C++ source.

## Layout

```
src/
  addresses.rs      module and global addresses
  memory.rs         read/write and signature scanning
  signatures/       generated signature table
  hooking.rs        MinHook wrapper
  hooks.rs          game detours
  systems/          entities, local player, tracing, prediction, bones, view
  rendering/        D3D11 renderer, theme, widgets, menus
  features/         combat, esp, misc, world, changer, movement
  settings.rs       live settings tree
tools/              signature table generator
assets/fonts/       embedded font faces
calocityexample/    C++ reference sources (read-only)
```

## Notes

- The C++ reference in `calocityexample/project/` is read-only. Calocity
  never modifies it.
- Settings are runtime atomics, so menu and game threads share them safely.
- Entity and local-player updates are rate-limited to avoid frame stalls.

## Licence

Use at your own risk. This project is for research and education only.
