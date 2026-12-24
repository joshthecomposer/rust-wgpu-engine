# Fog, rolling mist, and airborne dust

## What moves together

The active day or night preset supplies horizontal wind. The engine normalizes Wind X and Wind Z, then multiplies by Wind speed. A zero direction or unchecked Animate fog gives zero wind. Speeds below are world meters per simulation second.

| Effect | Wind behavior | Character interaction |
| --- | --- | --- |
| Atmospheric fog | The broad noise pattern moves at wind speed times Fog wind fraction. The height profile stays fixed. | No displacement |
| Continuous ground mist | Shares the atmospheric noise and drift. Its base is a fixed world elevation. | No displacement |
| Rolling banks | Follow terrain. Each puff moves at 70–130% of fog drift plus turbulence and local repulsion. | Player and enemy controllers repel puff centers |
| AmbientDust | At every speed, each particle adds the wind velocity scaled by Wind response to its own motion. | No displacement |
| Vegetation | Uses the environmental wind independently of Fog wind fraction. | Separate system |

Wind response defaults to zero for emitters that omit it. The shipped AmbientDust preset uses 1.0. Local jitter, vertical motion, camera motion and perspective can change the apparent speed on screen.

At wind speed 60 and Fog wind fraction 1, the dust and broad fog pattern share 60 m/s of drift. Individual banks still vary. The editor's **Drift** readout describes the saved preset, excluding the temporary gust.

## First weapon pickup

Picking up the first weapon starts the reveal. The calm presets point from Boss1 toward the sword. At pickup, wind locks to the direction from Boss1 toward the player for the entire reveal. A world loaded with a weapon already equipped skips the reveal.

Tune `encounter_intro` in [game_config.json](../config/game_config.json). At pickup, Boss1 rises 225 units as wind speed increases from 4 to 60. The giant moves faster early in the ascent and settles at full height as wind peaks. Both use the 16-second duration set by `giant_rise_duration`. Wind and FMOD wind ambience hold at peak while the arm extends. General ambience continues throughout.

In third person, the camera tremor reaches full strength in 3 seconds (`shake_ramp_duration`) and gives a short jolt at peak height. The default `shake_intensity` is 0.240. Set it to 0 to disable shake. `shake_frequency_hz` controls the base rumble frequency (default 8.179 Hz). The HUD, aim calculations and audio listener stay steady.

Boss1 begins reaching at full height. At full hand extension 4.1 seconds later, the first wave spawns and the round cue plays. Wind, wind audio and camera shake then follow the same 10-second fade. The hand holds for 2.4 seconds and returns to idle over 3.5 seconds. Later waves keep the normal countdown in [round_data.json](../config/round_data.json).

## Controls and shipped values

Open **Entity Editor → Fog**, select Day or Night, and use **Save day and night fog** to persist both presets in [game_config.json](../config/game_config.json). Day uses `day_fog` and night uses `fog`. Values below are rounded. **Strong motion** changes several controls at once, including shared wind speed. **Restore previous fog** restores the preset captured before that preview.

| Control | Editor range | Day | Night | Effect |
| --- | --- | --- | --- | --- |
| Animate fog | Toggle | On | On | Enables shared wind and rolling simulation |
| Wind speed | 0–60 | 4 | 4 | Environmental speed |
| Wind X, Z | −1–1 each | 1, 0.971 | 1, 0.971 | Horizontal heading |
| Fog wind fraction | 0–1 | 0.02 | 1 | Multiplier for noise and bank motion |
| Noise strength | 0–1 | 0.85 | 0.55 | Density variation |
| Noise contrast | 0.1–6 | 1.5 | 2.34 | Separation between clear and dense regions |
| Noise scale | 0.01–0.5 | 0.12 | 0.16 | Spatial frequency. Lower values give broader patches |
| Detail strength | 0–1 | 0.35 | 0.499 | Contribution of the finer noise layer |
| Turbulence | 0–1 | 0.30 | 0.31 | Crosswind detail, thickness variation and puff eddies |
| Rolling bank density | 0–0.2 | 0.055 | 0.115 | Strength of terrain-following banks |
| Mist density | 0–0.2 | 0.009 | 0.043 | Strength of continuous ground mist |
| Mist elevation | −20–30 m | 0 | −0.485 | World elevation for continuous mist, offset above terrain for banks |
| Mist height | 0.1–10 m | 1.5 | 2.045 | Nominal vertical fade thickness for both mist layers |
| Fog color | RGB | 0.54, 0.64, 0.82 | 0.043, 0.058, 0.105 | Shared ambient scattering color |
| Density | 0–0.15 | 0.0073 | 0.0112 | Atmospheric extinction at base height |
| Base height | −20–30 m | −7.767 | −6.796 | Reference elevation of atmospheric fog |
| Height falloff | 0–1 | 0.195 | 0.13 | Rate at which atmospheric density decreases with altitude |
| Start distance | 0–100 m | 1 | 1 | Clear distance from camera before fog integration starts |
| Scattering strength | 0–3 | 0.65 | 0.48 | Directional glow intensity |
| Scattering power | 0.1–100 | 18 | 10 | Higher values narrow the glow |
| Point light scattering | 0–5 | 1 | 1 | Local light contribution |
| Ambient fog shadows | 0–1 | 0.55 | 0.35 | Ambient darkening in directional shadows |
| Light shaft strength | 0–3 | 0.35 | 0.35 | Directional shaft intensity |
| Light shaft anisotropy | 0–0.9 | 0.55 | 0.55 | Forward concentration of scattered light |

**Particle Editor → AmbientDust → Wind response** controls the dust multiplier from 0 to 1. The source preset is in [emitter_data.json](../config/emitter_data.json). Dust spawns at 36 particles per second with an 8–15 second lifetime. The prewarmed 32 × 8 × 32 m box follows the camera horizontally, centered at Y = 4. Particles wrap at the X/Z edges and fade near the edges and camera. At high speeds they can cross the box repeatedly within one lifetime.

## Rolling bank simulation

- The [CPU simulation](../src/particles/mist.rs) maintains 850 puffs on a 128 × 128 m square centered on the camera's horizontal position snapped to whole meters. A fixed random seed and randomized starting ages populate the field immediately. Puffs wrap at the border and respawn at random positions after 10–25 seconds.
- Starting radii range from 1.5 to 4 m. Each radius grows linearly to 150% of its starting value. Density fades smoothly in over the first 20% of life and out over the last 20%.
- Each puff contributes a circular density footprint. At normalized radius r, the weight is `max(0, 1 − r²)³`. Peak contribution is 150/255 before the lifetime fade. Contributions add and saturate at 1. The second channel stores terrain height from the static height map, clamped at its edges.
- Neighboring puffs share a pair of moving sine and cosine waves. Turbulence scales their lateral motion. The finer volumetric noise moves at three times the spatial frequency with a perpendicular wind component. There is no fluid solver.
- Only entities with player or enemy controllers and transforms participate. Their centers must be inside the simulation square and less than 4 m above or below world Y = 0. The force uses horizontal distance, regardless of body size, facing, speed or animation. Stationary actors also repel mist.
- A puff responds within its current radius plus 1 m. For horizontal offset d from an actor and interaction radius R, the contribution is `d × max(0, 1 − |d|²/R²)²`. The sum is capped at length 2 and scaled by 2.5. Impulse velocity approaches this target with exponential decay at 1.6 per second. After leaving the field, the impulse halves in about 0.43 seconds. This is a velocity decay time, not a guaranteed time for a gap to refill.
- Pausing stops the bank simulation and fog noise travel. Ordinary emitters update separately. Turning Animate fog off freezes bank aging and repulsion as well as wind. Setting just Fog wind fraction to zero leaves aging and repulsion active. Zero rolling density skips simulation and hides the banks. Re-enabling resumes the retained field.

## Rendering and limits

The [volumetric shader](../resources/shaders/volumetrics.wgsl) expands each footprint above the sampled terrain. Density is strongest at and below the local base. It fades upward over a thickness that varies with noise and accumulated density. Continuous mist uses the same height controls without the terrain offset. Atmospheric density declines exponentially with height.

The renderer integrates these layers together over 96 depth intervals, starting at Start distance and ending at the nearer of the camera far plane and 52.5 m. Rolling density fades over the last quarter of this span. With a 1 m start and a 52.5 m end, that fade begins at 39.625 m. Beyond the grid only analytic atmospheric fog adds further extinction. A start distance at or beyond the grid end removes both local mist layers.

The volume receives directional scattering, shadowed shafts, ambient shadowing and point light scattering. Point lights with available shadow maps can cast fog shadows. Surface shading samples accumulated fog only up to the surface depth. The rolling puffs have no individual rendered quads or hard billboard edges. Ordinary dust still uses the existing particle shader and has no dedicated soft intersection fade.

### What the system does not simulate

- Walls, buildings, props and ceilings do not block puff travel. Terrain height comes from one static surface per X/Z coordinate. Bridges, caves, stacked floors and moving platforms have no separate height layers.
- Lighting changes visibility and color. It cannot clear a hole in the mist. There are no weapon, limb, projectile, explosion or magical repulsion fields.
- Mist has no rigid bodies, pressure, buoyancy, vertical particle velocity, conserved mass, or persistent wake history. It does not affect AI sight, movement, damage or combat.
- There are no placed bank emitters, biome or weather rules, water-specific mist layers, or independent wind directions per fog layer. The simulation follows the camera and does not persist across world recreation.
- Puff count, radii, lifetimes, force strength, decay, map resolution and integration range are code settings. The editor does not expose them. The engine does not guarantee a particular frame rate or visual density.

## Isolating the effects

1. To inspect rolling banks alone, set Density and Mist density to zero. Leave Rolling bank density above zero. Lower Start distance to see nearby wakes.
2. To see the older atmosphere and continuous mist alone, set Rolling bank density to zero. Dust remains independent.
3. To compare drift, set Fog wind fraction and AmbientDust Wind response to 1, use a nonzero direction and enable Animate fog. Compare wind speeds 0, 4 and 60. Dust should float locally at zero and follow the full wind vector at both calm and peak speeds.
4. For a clearer view of displacement, leave Animate fog on, lower Fog wind fraction and walk through a dense bank. Fast wind can carry a puff past an actor before much repulsion builds up.
