# VTune r022hs | 200-person playtest

**Investigate physics during late combat first.** At 185–206 s, named Rapier and Parry functions used nine times as much CPU per second as during dense melee at 100–124 s. Their rate fell by two thirds immediately after the wave. The two reported cleanup windows show little sustained CPU cost in particle functions. Brief hitches and GPU costs remain open questions.

## Reading the capture

Intel VTune Profiler 2025.6 reported 312.126 s of user-mode Hotspots sampling starting at 22:28:43 UTC on 22 December 2026. The [handoff](VTUNE_200_PERSON_HANDOFF.md) estimates 22:28:44.1 UTC. The result XML starts at 22:28:41, before the profiler's reported sampling start. I used the handoff's elapsed seconds directly with VTune's `-time-filter`. Allow roughly a second of uncertainty at boundaries, particularly the one-second spawn observation. The intended crowd size was unverified.

The optimized rwd run accumulated 274.035 CPU seconds across 49 threads, including 211.547 s classified as effective and 62.487 s as spin. VTune counts the largest worker wait as effective. That label alone cannot measure useful work.

## CPU milliseconds per second of elapsed time

Each row sums function self time from the filtered Hotspots CSV and divides by window duration. A rate of 1,000 corresponds to one logical CPU on average across all threads. Columns after Total are selected subsets. These numbers cannot tell us milliseconds per frame.

| Seconds | Observation | Total | Worker wait¹ | Rapier wait² | Physics | Particles | Buffer writes | Fence¹ |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0–70 | Tutorial and restart | 201 | 77 | 0.8 | 0.6 | 0.1 | 0 | 74 |
| 81–91 | Crowd chase | 575 | 227 | 14.2 | 8.6 | 2.1 | 5.1 | 185 |
| 91–99 | Menu and VTune check | 213 | 11 | 0 | 0 | 0 | 1.3 | 136 |
| 100–124 | Dense melee, abilities, first deaths | 782 | 294 | 17.6 | 11.0 | 5.6 | 13.4 | 215 |
| 124–163 | Remains accumulating | 1,250 | 569 | 75.6 | 46.8 | 11.0 | 19.1 | 134 |
| 185–206 | Late combat, wave ends | 1,792 | 1,038 | 76.1 | 100.3 | 7.0 | 19.1 | 141 |
| 207–214 | Lull | 1,204 | 773 | 33.8 | 34.0 | 0 | 2.5 | 189 |
| 219–220 | New opponents | 1,374 | 900 | 34.5 | 53.6 | 0 | 0 | 179 |
| 233–252 | Wizard and last wave | 1,136 | 675 | 32.4 | 33.1 | 0.6 | 4.8 | 213 |
| 259–263 | Combat and puffs | 1,132 | 638 | 38.4 | 39.1 | 1.7 | 13.1 | 202 |
| 270–284 | Before later puffs | 849 | 422 | 27.8 | 30.0 | 1.2 | 4.4 | 205 |
| 284–294 | Stationary with puffs | 889 | 484 | 27.8 | 21.2 | 1.6 | 5.3 | 195 |
| 294–306 | After later puffs | 724 | 379 | 14.9 | 14.8 | 0.3 | 4.2 | 191 |

¹ These columns use the dominant caller from full-run stacks as a shorthand for the entire leaf function in each interval. ² All five stacks for the second wait lead to Rapier. Physics counts names beginning with `rapier3d::` or `parry3d::`. Particles counts remaining names containing particle or emitter, ignoring case. Buffer writes count `wgpu_core::device::queue::Queue::write_buffer` across all callers. Generic helpers, inlining and driver work limit subsystem attribution. Zero means no measurable samples at the displayed precision.

## What the stacks explain

- **Worker waiting accounts for most of the rise.** Of 139.464 s in Rust's futex condition-variable wait, 138.667 s came through Rayon's sleep and wait-until-out-of-work path. This leaf explains about 744 of the 1,010 additional CPU ms/s from dense melee to late combat. Treating that as recoverable frame time would overstate the opportunity.
- **Rapier also waits for parallel work to finish.** The separate Rust poison-module condition-variable wait accumulated 10.774 s through Rayon's LockLatch, split between building islands and solving velocity constraints (6.995 s) and collision detection (3.778 s). Its rate was almost flat between 124–163 and 185–206 even as named physics work doubled. At 185–206, contact selection, island updates, and broad-phase endpoint updates used 9.8, 7.7, and 6.4 CPU ms/s respectively. The engine's ragdoll pose traversal added 6.7 outside the physics column.
- **Frame acquisition is a persistent cost.** Of 44.522 s in NVIDIA's `func@0x180e233d0`, 44.444 s came through Vulkan fence waiting during swapchain acquisition in [begin_frame](src/wgpu_backend/renderer.rs#L324). Its rate fell during late combat. Separately, 10.059 of 11.387 s in NtWaitForSingleObject came through an NVIDIA thread. Neither stack establishes GPU saturation.
- **Particle uploads deserve a separate measurement.** A 2.464 s stack in NVIDIA's `func@0x180e1f94e` came through buffer transitions under [particle drawing](src/wgpu_backend/pipelines/particles.rs#L156). The renderer builds instances and writes once per nonempty emitter. At 124–163 s instance building alone used 6.0 CPU ms/s. During 259–263 s total CPU was almost identical to wizard combat despite higher buffer-write activity. During 284–294 s the worker wait rose more than the total relative to the preceding window. Neither comparison isolates cleanup.

## Next measurements in priority order

1. Record frame p50/p95/p99 and [physics step](src/physics.rs#L194) durations alongside live enemies, active and sleeping bodies, contacts, islands, joints and retained ragdolls. Repeat the same wave with shorter corpse retention as a controlled experiment. The current [120-second lifetime](src/ragdoll.rs#L15), [per-joint updates](src/ragdoll.rs#L116) and [pose traversal until expiry](src/ragdoll.rs#L433) make retained bodies a plausible contributor. Track expiry separately because it also triggers BodyPoof per bone.
2. Compare default Rayon settings with a smaller pool and a serial Rapier build under matched conditions. Judge by frame tails and physics latency. Lower worker wait samples alone would be inconclusive.
3. Count emitter uploads, bytes, instances and expirations per frame. Compare matched cleanup events with and without puffs. If uploads correlate with slow frames, try one contiguous upload while preserving draw order and texture bindings.
4. Time acquire and present separately and correlate with GPU timestamps and frame pacing before changing presentation settings.

Analysis used a copy of [r022hs](file:///C:/Users/jdwis/OneDrive/Documents/VTune/Projects/Spaghetti%20Engine/r022hs/r022hs.vtune) and VTune summary, thread, hotspots and callstacks reports. Source references point to the working tree at HEAD `2108f36` with local changes. Exact correspondence to the captured binary was unverified.
