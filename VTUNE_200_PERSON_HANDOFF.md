Agent prompt: Read the handoff and VTune result, compare the timed intervals and explain the hotspots and possible next steps.

VTune handoff: 200-person playtest (r022hs)

Result: [r022hs](file:///C:/Users/jdwis/OneDrive/Documents/VTune/Projects/Spaghetti%20Engine/r022hs/r022hs.vtune)
Open the result in Intel VTune Profiler. Preserve the result directory and matching executable, symbols and source revision.

Build: cargo run --profile rwd --bin learn-wgpu-rs
rwd inherits release with debug=true; build reported optimized + debuginfo. User-mode Hotspots; collection completed successfully.
Estimated collection start: 22:28:44.1 UTC, 22 Dec 2026 (+/- 1 s from rounded VTune timer). Check alignment in VTune.

Timeline (seconds after estimated start): 0-70 tutorial and restart; 81-91 large crowd chasing; 91-99 menu/VTune check.
100-124: dense chase and melee/abilities; Q/R particles; enemies begin dying. Intended crowd was 200; count not independently verified.
124-163: reported ragdolls, heads, bodies and weapons accumulating; player runs over remains while fleeing survivors.
185-206: chase and attacks amid remains; group nearly dead at ~201 and reported all dead at ~206. 207-214: post-wave lull.
219-220: new opponents. 233-252: last wave and wizard's bloom projectiles amid remains; player attacks wizard.
259-263: user reports cleanup/poof particles during wizard combat; puffs visible. ~284-294: more puffs while player stands still.
306: done signal. ~309: system menu opened. ~312: collection stopped.
These are mixed workloads and approximate observations, not causal attribution. Hotspots samples CPU, not GPU or frame time.
