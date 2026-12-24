const MAX_BONES: u32 = 200u;
const SURFACE_MODEL = 0u;
const SURFACE_CUT = 1u;
const SURFACE_EYE = 2u;
const SURFACE_PALM = 3u;

@group(0) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(0) @binding(1)
var s_diffuse: sampler;

@group(1) @binding(0)
var<uniform> camera: CameraUniform;
@group(1) @binding(1) var shaft_volume: texture_3d<f32>;
@group(1) @binding(2) var shaft_sampler: sampler;

@group(2) @binding(0)
var<uniform> bone_matrices: array<mat4x4<f32>, MAX_BONES>;

@group(3) @binding(0)
var<uniform> dir_light: DirLightUniform;
@group(3) @binding(1)
var shadow_map: texture_depth_2d_array;
@group(3) @binding(2)
var ao_depth: texture_depth_2d;
@group(3) @binding(3) var point_shadows: texture_depth_cube_array;
@group(3) @binding(4) var point_comparison: sampler_comparison;

struct VertexInput {
	@location(0) position: vec3<f32>,
	@location(1) normal: vec3<f32>,
	@location(2) uv: vec2<f32>, 
	@location(3) bone_ids: vec4<i32>,
	@location(4) bone_weights: vec4<f32>
}

struct VertexOutput {
	@location(9) @interpolate(flat) palm_color: vec3<f32>,
	@location(3) bind_position: vec3<f32>,
	@location(6) @interpolate(flat) left_eye: vec4<f32>,
	@location(8) @interpolate(flat) right_eye: vec4<f32>,
	@location(7) @interpolate(flat) emissive_strength: f32,
	@location(5) @interpolate(flat) selection_pulse: f32,
	@builtin(position) clip_position: vec4<f32>,
	@location(0) uv: vec2<f32>,
	@location(1) normal: vec4<f32>,
	@location(2) world_position: vec4<f32>,
	@location(4) @interpolate(flat) surface_kind: u32,
}

struct InstanceInput {
	@location(9) emissive_strength: f32,
	@location(10) eyes: vec3<f32>,
	@location(11) selection_pulse: f32,
	@location(5) mm0: vec4<f32>,
	@location(6) mm1: vec4<f32>,
	@location(7) mm2: vec4<f32>,
	@location(8) mm3: vec4<f32>,
}

struct SkinnedVertex {
	position: vec4<f32>,
	normal: vec4<f32>,
}

fn skin_vertex(model: VertexInput) -> SkinnedVertex {
    var sum_pos = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    var sum_normal = vec3<f32>(0.0, 0.0, 0.0);

    for (var i: u32 = 0u; i < 4u; i = i + 1u) {
        let bid = model.bone_ids[i];

        if (bid < 0) {
            continue;
        }

        let bi = u32(bid);

        if (bi >= MAX_BONES) {
            return SkinnedVertex(
                vec4<f32>(model.position, 1.0),
                vec4<f32>(model.normal, 1.0),
            );
        }

        let w = model.bone_weights[i];

        if (w <= 0.0) {
            continue;
        }

        let bone_m = bone_matrices[bi];

        sum_pos = sum_pos + (bone_m * vec4<f32>(model.position, 1.0)) * w;

        sum_normal = sum_normal + (bone_m * vec4<f32>(model.normal, 0.0)).xyz * w;
    }

    let sum_len_sq = dot(sum_pos.xyz, sum_pos.xyz) + sum_pos.w * sum_pos.w;

    if (sum_len_sq <= 1e-20) {
        return SkinnedVertex(
            vec4<f32>(model.position, 1.0),
            vec4<f32>(model.normal, 1.0),
        );
    }

    return SkinnedVertex(
        sum_pos,
        vec4<f32>(normalize(sum_normal), 1.0),	
	);
}

@vertex
fn vs_main(model: VertexInput, instance: InstanceInput ) -> VertexOutput {
	var out: VertexOutput;

	let model_matrix = mat4x4<f32>(
		instance.mm0,
		instance.mm1,
		instance.mm2,
		instance.mm3,
	);

	if (model.bone_ids.w == -4) {
		let hand = bone_matrices[u32(model.bone_ids.x)];
		let center = vec4<f32>(model.position, 1.0);
		var radius = model.bone_weights.w;
		if (model.bone_ids.x != model.bone_ids.y) {
			// Reveal a duplicate only after it has grown and cleared the primary palm.
			let primary = bone_matrices[u32(model.bone_ids.y)];
			let separation = distance((hand * center).xyz, (primary * center).xyz);
			radius *= palm_reveal(length(hand[0].xyz), separation);
		}
		let palm = model_matrix * hand;
		out.world_position = palm * vec4<f32>(model.position + model.normal * radius, 1.0);
		out.normal = palm * vec4<f32>(model.normal, 0.0);
		out.clip_position = camera.view_proj * out.world_position;
		out.palm_color = model.bone_weights.rgb;
		out.surface_kind = SURFACE_PALM;
		return out;
	}
	if (model.bone_ids.w == -3) {
		let head = model_matrix * bone_matrices[u32(instance.eyes.x)];
		let center = model.position + vec3<f32>(0.0, instance.eyes.y, 0.0);
		out.world_position = head * vec4<f32>(center + model.normal * instance.eyes.z, 1.0);
		out.normal = head * vec4<f32>(model.normal, 0.0);
		out.clip_position = camera.view_proj * out.world_position;
		out.surface_kind = SURFACE_EYE;
		return out;
	}
	let skinned = skin_vertex(model);

	let world_pos = model_matrix * skinned.position;

	let world_normal = normalize((model_matrix * vec4<f32>(skinned.normal.xyz, 0.0)).xyz);

	out.world_position = world_pos;
	out.normal = vec4<f32>(world_normal, 0.0);
	out.clip_position = camera.view_proj * world_pos;
	out.uv = model.uv;
	out.bind_position = model.position;
	if (instance.eyes.y > 0.0) {
		let head = model_matrix * bone_matrices[u32(instance.eyes.x)];
		let radius = instance.eyes.z * length(head[0].xyz);
		out.left_eye = vec4<f32>((head * vec4<f32>(-0.32, instance.eyes.y, -0.96, 1.0)).xyz, radius);
		out.right_eye = vec4<f32>((head * vec4<f32>(0.32, instance.eyes.y, -0.96, 1.0)).xyz, radius);
	}
	out.emissive_strength = instance.emissive_strength;
	out.selection_pulse = instance.selection_pulse;
	// mesh_slice reserves -2 in the last unused bone slot for cut faces.
	out.surface_kind = select(SURFACE_MODEL, SURFACE_CUT, model.bone_ids.w == -2);
	return out;
}

struct FragmentOut {
	@location(0) color: vec4<f32>,
	@location(1) bright: vec4<f32>,
}

@fragment
fn fs_depth(in: VertexOutput) {
	if (in.surface_kind == SURFACE_MODEL && textureSampleLevel(t_diffuse, s_diffuse, in.uv, 0.0).a < 0.5) {
		discard;
	}
}

fn shade_model(in: VertexOutput) -> vec4<f32> {
	// Match the unlit DamageBlood particles in config/emitter_data.json.
	if (in.surface_kind == SURFACE_CUT) {
		return vec4<f32>(0.16, 0.01, 0.008, 1.0);
	}

	let tex_sample = textureSampleLevel(t_diffuse, s_diffuse, in.uv, 0.0);
	if (tex_sample.a < 0.5) {
		discard;
	}

	let norm = normalize(in.normal.xyz);
	let bias = max(camera.cascade_bias.w * (1.0 - dot(dir_light.direction.xyz, norm)), 0.0005);
	let s = shadow_visibility(in.world_position.xyz, 1.0 / in.clip_position.w, bias, true);
	let visibility = ambient_visibility(in.clip_position, norm);
	let lit = shade_surface(in.world_position.xyz, norm, in.uv, tex_sample.rgb, visibility, s, in.selection_pulse);
	return vec4<f32>(lit + tex_sample.rgb * in.emissive_strength, tex_sample.a);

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

fn eye_disk(ray: vec3<f32>, eye: vec4<f32>) -> vec4<f32> {
	let delta = eye.xyz - camera.eye_start.xyz;
	let dist = max(length(delta), 0.001);
	let color = dir_light.eye_color.rgb;
	let brightness = dir_light.eye_params.x;
	let radius = eye.w / dist;
	if (dir_light.eye_color.w == 0.0) {
		return emissive_disk(ray, delta / dist, radius, color, brightness, 0.25 * brightness, 0.65);
	}
	if (radius <= 0.0) {
		return vec4<f32>(0.0);
	}
	// Smooth spill on the face, with no opaque core or hard boundary.
	let offset = length(ray - delta / dist) / radius;
	let strength = select(1.0, 0.35, dir_light.eye_color.w == 1.0);
	let spill = brightness * strength * exp(-1.2 * offset * offset);
	return vec4<f32>(color * spill, 0.0);
}

// Evaluate spill on the skin in world space so a palm cannot paint an
// unrelated surface simply because it overlaps that surface on screen.
fn palm_spill(position: vec3<f32>) -> vec3<f32> {
	let radius = dir_light.palm_params.z;
	var spill = vec3<f32>(0.0);
	if (radius <= 0.0 || dir_light.palm_params.x <= 0.0) {
		return spill;
	}
	for (var i = 0u; i < 8u; i++) {
		let center = dir_light.palm_centers[i];
		let color = dir_light.palm_colors[i];
		let delta = position - center.xyz;
		let d2 = dot(delta, delta) / (radius * radius);
		if (d2 < 9.0) {
			let reveal = palm_reveal(center.w, color.w);
			spill += color.rgb * reveal * exp(-0.55 * d2) * (1.0 - smoothstep(6.0, 9.0, d2));
		}
	}
	return spill * (0.36 * dir_light.palm_params.x);
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOut {
	// Disk antialiasing uses fwidth. Evaluate both eyes in uniform control
	// flow, before the surface-specific returns and alpha discard in shade_model.
	let ray = normalize(in.world_position.xyz - camera.eye_start.xyz);
	let left = eye_disk(ray, in.left_eye);
	let right = eye_disk(ray, in.right_eye);
	let fog = world_fog(in.world_position.xyz);
	if (in.surface_kind == SURFACE_EYE || in.surface_kind == SURFACE_PALM) {
		let facing = saturate(dot(normalize(in.normal.xyz), -ray));
		let palm = in.surface_kind == SURFACE_PALM;
		let color = select(dir_light.eye_color.rgb, in.palm_color, palm);
		let params = select(dir_light.eye_params.xy, dir_light.palm_params.xy, palm);
		let intensity = params.x * (0.22 + 0.78 * facing) * fog.transmittance;
		// The visible sphere is white. Only its bloom and spill carry the hue.
		let glow = select(color, vec3<f32>(1.0), palm) * intensity;
		return FragmentOut(vec4<f32>(fog.inscattering + glow, 1.0), vec4<f32>(color * intensity * params.y, 1.0));
	}
	let lit = shade_model(in);
	var scene = apply_fog(lit, fog).rgb;
	var bright = extract_bright(lit.rgb, 1.0, 0.5) * fog.transmittance;
	if (in.surface_kind == SURFACE_MODEL) {
		bright += vec3<f32>(in.emissive_strength * 1.5 * fog.transmittance);
	}

	if (in.left_eye.w > 0.0) {
		// Keep the projected disks on the face, behind any intervening geometry.
		let face = (1.0 - smoothstep(-0.65, -0.45, in.bind_position.z))
			* (1.0 - smoothstep(0.45, 0.75, abs(in.bind_position.y - 16.465)));
		let coverage = face * max(left.a, right.a);
		let emission = face * (left.rgb + right.rgb) * fog.transmittance;
		scene = mix(scene, fog.inscattering, coverage) + emission;
		bright = bright * (1.0 - coverage) + emission * dir_light.eye_params.y;
		let spill = palm_spill(in.world_position.xyz) * fog.transmittance;
		scene += spill;
		bright += spill * dir_light.palm_params.y;
	}
	return FragmentOut(vec4<f32>(scene, lit.a), vec4<f32>(bright, lit.a));
}
