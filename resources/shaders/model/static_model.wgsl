@group(0) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(0) @binding(1)
var s_diffuse: sampler;

@group(1) @binding(0)
var<uniform> camera: CameraUniform;
@group(1) @binding(1) var shaft_volume: texture_3d<f32>;
@group(1) @binding(2) var shaft_sampler: sampler;

@group(2) @binding(0)
var<uniform> dir_light: DirLightUniform;
@group(2) @binding(1)
var shadow_map: texture_depth_2d_array;
@group(2) @binding(2)
var ao_depth: texture_depth_2d;
@group(2) @binding(3) var point_shadows: texture_depth_cube_array;
@group(2) @binding(4) var point_comparison: sampler_comparison;

struct VertexInput {
	@location(0) position: vec3<f32>,
	@location(1) normal: vec3<f32>,
	@location(2) uv: vec2<f32>, 
	@location(3) bone_ids: vec4<i32>,
	@location(4) bone_weights: vec4<f32>
}

struct VertexOutput {
	@location(5) @interpolate(flat) selection_pulse: f32,
	@builtin(position) clip_position: vec4<f32>,
	@location(0) uv: vec2<f32>,
	@location(1) normal: vec4<f32>,
	@location(2) world_position: vec4<f32>,
	@location(4) @interpolate(flat) emissive_strength: f32,
}

struct InstanceInput {
	@location(11) selection_pulse: f32,
	@location(5) mm0: vec4<f32>,
	@location(6) mm1: vec4<f32>,
	@location(7) mm2: vec4<f32>,
	@location(8) mm3: vec4<f32>,
	@location(9) emissive_strength: f32,
	@location(10) bend: vec3<f32>,
}

@vertex
fn vs_main(
	model: VertexInput,
	instance: InstanceInput,
) -> VertexOutput {
	var out: VertexOutput;

	let model_matrix = mat4x4<f32>(
		instance.mm0,
		instance.mm1,
		instance.mm2,
		instance.mm3
	);

	let world_pos = bent_position(model_matrix, model.position, instance.bend);
	var world_normal = (model_matrix * vec4<f32>(model.normal, 0.0)).xyz;
	if any(instance.bend.xy != vec2<f32>(0.0)) {
		// Transform the normal by the inverse transpose of the local bend.
		let axis = instance.mm1.xyz;
		let slope = 2.0 * max(model.position.y - instance.bend.z, 0.0) * instance.bend.xy;
		let denom = dot(axis, axis) + dot(axis.xz, slope);
		if abs(denom) > 0.000001 {
			world_normal -= axis * (dot(world_normal.xz, slope) / denom);
		}
	}
	world_normal = normalize(world_normal);

	out.world_position = world_pos;
	out.normal = vec4<f32>(world_normal, 0.0);
	out.clip_position = camera.view_proj * world_pos;
	out.uv = model.uv;
	out.selection_pulse = instance.selection_pulse;
	out.emissive_strength = instance.emissive_strength;

	return out;
}

struct FragmentOut {
	@location(0) color: vec4<f32>,
	@location(1) bright: vec4<f32>,
}

@fragment
fn fs_depth(in: VertexOutput) {
	if (textureSampleLevel(t_diffuse, s_diffuse, in.uv, 0.0).a < 0.5) {
		discard;
	}
}

fn shade_model(in: VertexOutput) -> vec4<f32> {
	let tex_sample = textureSampleLevel(t_diffuse, s_diffuse, in.uv, 0.0);
	if (tex_sample.a < 0.5) {
		discard;
	}

	let norm = normalize(in.normal.xyz);
	let bias = max(camera.cascade_bias.w * (1.0 - dot(dir_light.direction.xyz, norm)), 0.0005);
	let s = shadow_visibility(in.world_position.xyz, 1.0 / in.clip_position.w, bias, true);
	let visibility = ambient_visibility(in.clip_position, norm);
	let lit = shade_surface(in.world_position.xyz, norm, in.uv, tex_sample.rgb, visibility, s, in.selection_pulse);
	// Use bright parts of the diffuse map as the emission mask. Emission
	// bypasses shadows and AO but still feeds fog and HDR bloom.
	let emission = in.emissive_strength * tex_sample.rgb * tex_sample.rgb;
	return vec4<f32>(lit + emission, tex_sample.a);

}

fn extract_bright(color: vec3<f32>, threshold: f32, knee: f32) -> vec3<f32> {
	let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));

	let soft = luma - threshold + knee;
	let clamped_soft = clamp(soft, 0.0, 2.0 * knee);
	let curve = (clamped_soft * clamped_soft) / (4.0 * knee + 1e-5);

	let contribution = max(curve, luma - threshold);

	let scale = contribution / max(luma, 1e-5);
	return color * scale;
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOut {
	let lit = shade_model(in);

	var out: FragmentOut;

	let fog = world_fog(in.world_position.xyz);
	out.color = apply_fog(lit, fog);

	out.bright = vec4<f32>(extract_bright(lit.rgb, 1.0, 0.5) * fog.transmittance, lit.a);
	return out;
}
