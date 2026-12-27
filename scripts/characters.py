"""Set BEVY_GAME_DIR to the destination project before running Blender.
Blender 4.3 background script. Use -- --prepare once, then export edited copies without that flag."""
import math
import sys
import os
from pathlib import Path

import bpy
from mathutils import Matrix, Vector

GAME = Path(os.environ["BEVY_GAME_DIR"]).expanduser().resolve()
if not (GAME / "Cargo.toml").is_file():
    raise ValueError("Set BEVY_GAME_DIR to the Bevy project directory")
SRC = Path(__file__).resolve().parents[1]
SRC = SRC / "resources"
FILES = {
    "psx_knight": ("PSX_Knight", "psx_knight", "psx_knight.png"),
    "Peasant1": ("lp_peasant_2", "peasant_1", "people_texture_map.png"),
    "PlagueDoctor": ("PlagueDoctor", "PlagueDoctor", "PlagueDoctor_BaseColor.png"),
    "Boss1": ("base_male_IK_001_Ivory8_Spread", "CharacterMesh", None),
}


def sample_character(scene, rig):
    rig.animation_data.use_nla = False
    for action in list(bpy.data.actions):
        rig.animation_data.action = action
        scene.frame_set(0)
        origin = rig.matrix_world.inverted()
        frames = []
        for frame in range(int(action.frame_range[1]) + 1):
            scene.frame_set(frame)
            delta = origin @ rig.matrix_world
            frames.append({p.name: delta @ p.matrix for p in rig.pose.bones})
        # The engine's bind sample isn't gameplay. Start in the first authored
        # pose while preserving frame indices and horizontal root travel.
        root = next(p.name for p in rig.pose.bones if not p.parent)
        offset = frames[0][root].translation - frames[1][root].translation
        offset.z = 0
        if action.name in ("Idle", "Run"):
            # Reuse the last pose at the seam for cyclic clips.
            frames[0] = frames[-1].copy()
        else:
            frames[0] = {n: Matrix.Translation(offset) @ m for n, m in frames[1].items()}
        yield action.name, frames


def sample_boss(scene, rig):
    # Match the original Ivory boss's branch reveal and floating idle.
    frames = []
    for frame in range(1, 151):
        scene.frame_set(frame)
        pose = {p.name: rig.matrix_world @ p.matrix for p in rig.pose.bones if not p.name.startswith("IK_")}
        for prefix, release in (("High", 67), ("Low", 74), ("Base", 69)):
            t = min(1, max(0, (frame - release + 5) / 6))
            k = .001 + .999 * t * t * (3 - 2 * t)
            for name, m in pose.items():
                if name.startswith(prefix):
                    pivot = pose[prefix + "SRC_forearm_" + name[-1]].translation
                    m.translation = pivot + (m.translation - pivot) * k
                    pose[name] = m @ Matrix.Scale(k, 4)
        frames.append(pose)
    yield "Ascend", [frames[0], *frames]
    yield "Idle", [
        {n: Matrix.Translation((0, 0, .09 * 1.704 / 16.465 * math.sin(i * math.pi / 60))) @ m
         for n, m in frames[-1].items()} for i in range(121)
    ]


def bake(rig, name, frames):
    action = bpy.data.actions.new(name)
    action.id_root = 'OBJECT'
    action.use_fake_user = True
    for p in rig.pose.bones:
        p.rotation_mode = 'QUATERNION'
        parent = p.parent
        rest = p.bone.matrix_local
        if parent:
            rest = parent.bone.matrix_local.inverted() @ rest
        inv = rest.inverted()
        keys = []
        for pose in frames:
            local = pose[p.name]
            if parent:
                local = pose[parent.name].inverted() @ local
            pos, q, scale = (inv @ local).decompose()
            if keys and q.dot(keys[-1][1]) < 0:
                q.negate()
            keys.append((pos, q, scale))
        for i, prop in enumerate(("location", "rotation_quaternion", "scale")):
            for j in range(len(keys[0][i])):
                curve = action.fcurves.new(p.path_from_id(prop), index=j, action_group=p.name)
                curve.keyframe_points.add(len(keys))
                for f, point in enumerate(curve.keyframe_points):
                    point.co = (f, keys[f][i][j])
                    point.interpolation = 'LINEAR'
                curve.update()


def material(name, texture):
    mat = bpy.data.materials.new(name + " Bevy")
    mat.use_nodes = True
    tree = mat.node_tree
    shader = tree.nodes.get("Principled BSDF")
    shader.inputs["Base Color"].default_value = (1, 1, 1, 1)
    shader.inputs["Roughness"].default_value = 1
    if texture:
        maps = {"Base Color": texture}
        if name == "psx_knight":
            maps.update(Metallic="PSX_Knight_Metallic.png", Roughness="PSX_Knight_Roughness.png")
        for i, (socket, file) in enumerate(maps.items()):
            node = tree.nodes.new("ShaderNodeTexImage")
            node.location = (-600, 400 - 330 * i)
            node.interpolation = 'Closest'
            node.image = bpy.data.images.load(str(SRC / "models/animated" / name / file))
            if i:
                node.image.colorspace_settings.name = "Non-Color"
            node.image.pack()
            tree.links.new(node.outputs[0], shader.inputs[socket])
    return mat


def prepare(name, out):
    source, mesh, texture = FILES[name]
    bpy.ops.wm.open_mainfile(filepath=str(SRC / "blender" / (source + ".blend")), load_ui=False, use_scripts=False)
    scene = bpy.context.scene
    boss = name == "Boss1"
    rig = scene.objects[mesh].find_armature()
    meshes = [o for o in scene.objects if o.name == mesh or (boss and o.name.startswith("Forearm "))]
    actions = list((sample_boss if boss else sample_character)(scene, rig))
    for o in list(bpy.data.objects):
        if o != rig and o not in meshes:
            bpy.data.objects.remove(o, do_unlink=True)
            continue
        o.animation_data_clear()
        o.hide_viewport = o.hide_render = False
        o.hide_set(False)
    rig.matrix_world = Matrix.Identity(4)
    for a in list(bpy.data.actions):
        bpy.data.actions.remove(a)
    for p in rig.pose.bones:
        for c in list(p.constraints):
            p.constraints.remove(c)
        p.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.objects.active = rig
    rig.select_set(True)
    if boss:
        bpy.ops.object.mode_set(mode="EDIT")
        bones = rig.data.edit_bones
        for b in list(bones):
            if b.name.startswith("SRC_foot"):
                b.parent = bones["SRC_calf_" + b.name[-1]]
        for b in list(bones):
            if b.name.startswith("IK_"):
                bones.remove(b)
        bpy.ops.object.mode_set(mode="OBJECT")
    else:
        # Combat and its root sampler expect forward along glTF +Z.
        forward = Matrix.Rotation(math.pi, 4, 'Z')
        rig.data.transform(forward)
        for obj in meshes:
            obj.data.transform(forward)
        for _, frames in actions:
            for pose in frames:
                for bone in pose:
                    pose[bone] = forward @ pose[bone]
    mat = material(name, texture)
    for obj in meshes:
        obj.data.materials.clear()
        obj.data.materials.append(mat)
        obj.parent = rig
        obj.matrix_parent_inverse = Matrix.Identity(4)
        obj.matrix_basis = Matrix.Identity(4)
        obj.modifiers.clear()
        obj.modifiers.new("Skin", "ARMATURE").object = rig
        if name == "Peasant1":
            for group in list(obj.vertex_groups):
                if group.name in rig.data.bones:
                    continue
                dest = {"Head": "Neck_01", "Pelvis": "Root"}.get(group.name,
                       group.name.replace("Ball_", "Foot_").replace("_03_", "_02_"))
                for v in obj.data.vertices:
                    for w in v.groups:
                        if w.group == group.index and w.weight > 0:
                            obj.vertex_groups[dest].add([v.index], w.weight, 'ADD')
    for label, frames in actions:
        bake(rig, label, frames)
    rig.animation_data_create().action = bpy.data.actions['Idle']
    scene.frame_start, scene.frame_end = 0, int(rig.animation_data.action.frame_range[1])
    scene.frame_set(0)
    if boss:
        wrapper = bpy.data.objects.new("Ivory world scale", None)
        scene.collection.objects.link(wrapper)
        wrapper.scale = (35 * 16.465 / 1.704,) * 3
        wrapper.location.y = .068 * wrapper.scale.y
        rig.parent = wrapper
    bpy.data.orphans_purge(do_recursive=True)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(out), compress=True)


args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
for name in FILES:
    if any(x in FILES for x in args) and name not in args:
        continue
    path = GAME / "blender" / (name + ".blend")
    if "--prepare" in args:
        if path.exists() and "--replace-copies" not in args:
            raise FileExistsError(f"Refusing to overwrite editable copy {path}")
        path.parent.mkdir(exist_ok=True)
        prepare(name, path)
    bpy.ops.wm.open_mainfile(filepath=str(path), load_ui=False, use_scripts=False)
    dest = GAME / ("target/native" if "--install" not in args else "assets/models")
    dest.mkdir(exist_ok=True, parents=True)
    result = bpy.ops.export_scene.gltf(filepath=str(dest / (name + ".glb")), export_format="GLB", export_vertex_color='NONE',
        export_animation_mode='ACTIONS', export_anim_single_armature=True, export_force_sampling=True, export_frame_range=False,
        export_optimize_animation_size=False, export_yup=True, export_reset_pose_bones=True)
    assert 'FINISHED' in result
