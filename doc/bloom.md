# Bloom roadmap

Keep spell cores and weapon trails distinct against dark backgrounds while
letting their light fall off gradually over a wider area. The renderer keeps
the separate HDR bright target so particles and ribbons can opt into bloom.
The final composite adds bloom before tone mapping.

## Phase 1 — Bloom quality (implemented)

Edit the `bloom` object in [game_config.json](../config/game_config.json)
and restart the game. Older configs can omit the object or any of its fields.

| Setting | Default | Effect |
| --- | --- | --- |
| `intensity` | 0.3 | Multiplies the final glow. Zero removes its visible contribution but still runs the passes. |
| `scatter` | 0.65 | Sets the relative weight of each successively wider blur. Zero favors the tightest radius, and one weights all six reference levels equally. |
| `firefly_suppression` | true | Reduces isolated HDR spikes during the first downsample. Try disabling it if tiny sparks lose too much brightness. |

Tune scatter for the desired reach, then intensity for brightness. For a
broader halo try 0.8 scatter. For a tighter glow try 0.45. These are starting
points for visual evaluation.

### Filtering and reconstruction

- [Downsampling](../resources/shaders/post/bloom.wgsl) uses 13 samples
  with inner offsets of one source texel and outer offsets of two. The linear
  weights sum to one. Optional first-pass inverse-luminance weighting
  normalizes five local averages so a uniform field stays uniform.
- [Reconstruction](../src/wgpu_backend/pipelines/bloom.rs) uses a nine-tap
  tent filter. Each upsample blends the accumulated coarse levels into the
  finer level in proportion to their weights. At 1080p the weights are
  proportional to `scatter^i` for levels zero through five. Normalization
  keeps uniform brightness independent of scatter and level count.
- Six reference levels span half through 1/64 resolution at 1080p. To keep
  the perceived radius approximately stable, the renderer shifts weights by
  `log2(render_height / 1080)` levels and interpolates between neighbors.
  At 2160p it uses seven levels. The chain caps at eight, and radii smaller
  than the half-resolution level share that level at low resolutions.

The previous filter multiplied uniform inputs by 1.375 on each downsample
and added four levels together. With the old intensity of 0.1, a uniform
bright region contributed about 0.944 times its extracted color. The new
default contributes 0.3 times that color. Expect less haze over large bright
areas. For a closer comparison of uniform brightness, try intensity 0.94.

## Phase 2 — Artistic control (planned)

- Add live ImGui controls and persist edits to the game config.
- Add debug views for HDR scene color, extracted brightness, individual
  levels, reconstructed bloom and the composite.
- Give emitters separate emission and bloom strength controls. Align particle
  and ribbon behavior while preserving existing opt-outs.
- Add independently adjustable environmental bloom for sky highlights,
  sunlight and lit surfaces. Check contrast in dark areas.

## Phase 3 — Optimization (planned)

- Measure GPU time for extraction, downsampling, reconstruction and composite
  at representative render sizes before changing the pipeline.
- Evaluate `Rg11b10Ufloat` for the chain. Retain `Rgba16Float` on devices
  without the required rendering, filtering and blending support.
- Compare the full-resolution bright target with extraction during the first
  downsample. Preserve per-effect control and fog handling.
- Evaluate compute downsampling if profiling identifies a bottleneck.

## References

- [Elden Ring frame breakdown](https://mamoniem.com/behind-the-pretty-frames-elden-ring/)
  documents seven glow scales in a 1080p capture. The weights and defaults
  above are specific to this engine.
- [LearnOpenGL on physically based bloom](https://learnopengl.com/Guest-Articles/2022/Phys.-Based-Bloom)
  describes the downsample footprint and progressive reconstruction.
- [Unreal Engine bloom](https://dev.epicgames.com/documentation/unreal-engine/bloom-in-unreal-engine)
  describes independent control over blur scales.
