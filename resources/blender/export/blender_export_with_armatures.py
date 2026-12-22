import bpy
import math
import mathutils
from bpy_extras.io_utils import axis_conversion
from pathlib import Path
import os
import shutil

# =========================
# Helpers
# =========================
C_LEGACY = mathutils.Matrix((
    (1,  0,  0,  0),
    (0,  0,  1,  0),
    (0, -1,  0,  0),
    (0,  0,  0,  1)
))

def conv_mats():
    # Z-up, -Y fwd  ->  Y-up, -Z fwd  (blender space converted to our opengl convention)
    C = axis_conversion(from_forward='-Y', from_up='Z', to_forward='-Z', to_up='Y').to_4x4()
    C3 = C.to_3x3()
    # For normals
    C3_invT = C3.inverted().transposed()
    return C, C3, C3_invT, C.to_quaternion()

def world_mats(obj):
    W = obj.matrix_world.copy()
    W3 = W.to_3x3()
    W3_invT = W3.inverted().transposed()
    return W, W3, W3_invT

def inv_bind_matrix(C, armW, bone_rest_local):
    # Full rest in world: ArmW * BoneRestLocal
    Rw = armW @ bone_rest_local
    # Convert basis on the left: C @ Rw
    return (C @ Rw).inverted()

def convert_TRS_local(C3, Qc, T, Q, S):
    Tp = C3 @ T
    Qp = Qc @ Q @ Qc.inverted()
    # S is fine in most axis changes 
    return Tp, Qp, S

def invT_linear(M4):
    # inverse-transpose of linear 3x3 part of a 4x4
    M3 = M4.to_3x3()
    return M3.inverted().transposed()

def write_mat_like_old(f, M: mathutils.Matrix):
    Mt = M.transposed()               # <-- transpose for legacy row-major on disk
    for r in Mt:
        f.write(f"{r[0]:.5f} {r[1]:.5f} {r[2]:.5f} {r[3]:.5f}\n")

# =========================
# Skeleton + Anim Export
# =========================
def write_skeleton_and_anims(f, armature, mesh_obj):
    C = axis_conversion(from_forward='-Y', from_up='Z', to_forward='-Z', to_up='Y').to_4x4()
    C_inv = C.inverted()

    pose_bones = armature.pose.bones
    bones = list(pose_bones)                       # <-- use POSE order
    name_to_index = {b.name: i for i, b in enumerate(bones)}
    animation_data = armature.animation_data_create()
    original_action = animation_data.action
    original_use_nla = animation_data.use_nla

    f.write("\nSKELETON_DATA ####################################\n\n")
    f.write(f"BONECOUNT: {len(bones)}\n")

    G = armature.matrix_world.copy().inverted()
    f.write("GLOBAL_TRANSFORM:\n")
    write_mat_like_old(f, G)
    f.write("\n")

    # Temporarily convert armature DATA
    armature.data.transform(C)
    try:
        for pbone in bones:
            parent_index = -1 if pbone.parent is None else name_to_index[pbone.parent.name]
            f.write(f"BONE_NAME: {pbone.name}\nPARENT_INDEX: {parent_index}\n")
            f.write("OFFSET_MATRIX:\n")

            Off = pbone.bone.matrix_local.inverted()
            write_mat_like_old(f, Off)                 # <-- transposes on write
            f.write("\n")

        # --- Animations (identical logic to working exporter) ---
        f.write("\nANIMATION_DATA ####################################\n\n")
        scene = bpy.context.scene
        fps = scene.render.fps / scene.render.fps_base
        f.write(f"FPS: {fps}\n")

        current_frame = scene.frame_current
        try:
            # Assigning an action does not disable the NLA stack. Isolate each
            # action so unrelated NLA tracks cannot contaminate exported poses.
            animation_data.use_nla = False

            for action in list(bpy.data.actions):
                animation_data.action = action
                bpy.context.view_layer.update()
                if animation_data.action is None:
                    continue

                fs = math.floor(action.frame_range[0])
                fe = math.ceil(action.frame_range[1])
                duration = (fe - fs) / fps
                f.write(f"ANIMATION_NAME: {action.name}\n")
                f.write(f"DURATION: {duration:.5f}\n\n")

                # Object-level animation is not part of pbone.matrix. Measure the
                # armature object's travel relative to this action's first frame
                # and fold it into the top-level root bone exported below.
                scene.frame_set(fs)
                bpy.context.view_layer.update()
                action_start_world = armature.matrix_world.copy()

                for frame in range(fs, fe + 1):
                    scene.frame_set(frame)
                    bpy.context.view_layer.update()

                    object_delta = (
                        C
                        @ action_start_world.inverted_safe()
                        @ armature.matrix_world
                        @ C_inv
                    )

                    t = (frame - fs) / fps
                    f.write(f"KEYFRAME: {frame}\n")
                    f.write(f"TIMESTAMP: {t:.5f}\n")

                    for pb in bones:  # SAME ORDER as skellington
                        pbone = pose_bones[pb.name]
                        parent_matrix = pbone.parent.matrix if pbone.parent else mathutils.Matrix.Identity(4)
                        local_matrix = parent_matrix.inverted_safe() @ pbone.matrix

                        # Preserve any translation/rotation/scale authored on the
                        # armature object by folding its per-action relative
                        # transform into each top-level root bone.
                        if pbone.parent is None:
                            local_matrix = object_delta @ local_matrix

                        pos = local_matrix.translation
                        rot = local_matrix.to_quaternion()
                        scl = local_matrix.to_scale()

                        f.write(f"{pos.x:.5f} {pos.y:.5f} {pos.z:.5f}\n")
                        f.write(f"{rot.x:.5f} {rot.y:.5f} {rot.z:.5f} {rot.w:.5f}\n")
                        f.write(f"{scl.x:.5f} {scl.y:.5f} {scl.z:.5f}\n\n")
                f.write("\n")
        finally:
            animation_data.action = original_action
            animation_data.use_nla = original_use_nla
            scene.frame_set(current_frame)
            bpy.context.view_layer.update()

    finally:
        # Undo the temporary conversion so the .blend is unchanged
        armature.data.transform(C_inv)

    return name_to_index

# =========================
# Mesh Export
# =========================
def write_mesh(f, mesh_obj, bone_index_of, diffuse_texture):
    C = axis_conversion(from_forward='-Y', from_up='Z', to_forward='-Z', to_up='Y').to_4x4()

    deps = bpy.context.evaluated_depsgraph_get()
    mesh_eval = mesh_obj.evaluated_get(deps)
    me_eval = mesh_eval.to_mesh()
    
    normal_matrix = (
        mesh_obj.matrix_world
        .to_3x3()
        .inverted()
        .transposed()
    )
    
    try:
        # Match working exporter: pre-apply conversion to the evaluated mesh
        me_eval.transform(C)

        uv_layer = me_eval.uv_layers.active
        col_attr = getattr(me_eval, "color_attributes", None)
        col_layer = col_attr.active if (col_attr and col_attr.active) else None

        unique, vmap, indices = [], {}, []

        # if we want to split on materials we can track poly.material_index
        for poly in me_eval.polygons:
            face_idx = []
            for li in poly.loop_indices:
                loop = me_eval.loops[li]
                v = me_eval.vertices[loop.vertex_index]

                # Positions/normals in world space
                p = mesh_obj.matrix_world @ v.co
                
                #flat shading, every corner gets the same face normal
                n = (normal_matrix @ poly.normal).normalized()

                if uv_layer:
                    uv = uv_layer.data[li].uv
                    uv_tuple = (float(uv.x), float(1.0 - uv.y))
                else:
                    uv_tuple = (0.0, 0.0)

                if col_layer and col_layer.domain == 'CORNER':
                    c = col_layer.data[li].color
                    col = (float(c[0]), float(c[1]), float(c[2]), float(c[3] if len(c) > 3 else 1.0))
                else:
                    col = (1.0, 1.0, 1.0, 1.0)

                # Bone weights as NAME+weight pairs (top 4, pad)
                weights = []
                for g in v.groups:
                    if g.group < len(mesh_obj.vertex_groups):
                        bone_name = mesh_obj.vertex_groups[g.group].name
                        weights.append((bone_name, round(g.weight, 6)))
                weights.sort(key=lambda x: x[1], reverse=True)
                weights = (weights + [("", 0.0)] * 4)[:4]

                key = (
                    round(p.x,6), round(p.y,6), round(p.z,6),
                    round(n.x,6), round(n.y,6), round(n.z,6),
                    round(uv_tuple[0],6), round(uv_tuple[1],6),
                    tuple(weights), tuple(col)
                )
                if key not in vmap:
                    vmap[key] = len(unique)
                    unique.append((p, n, uv_tuple, col, weights))
                face_idx.append(vmap[key])

            for i in range(1, len(face_idx)-1):
                indices.extend([face_idx[0], face_idx[i], face_idx[i+1]])

        f.write("\nMESH_DATA ##############################\n")
        f.write(f"TEXTURE_PROFILE: DecalCrisp\n")
        f.write(f"TEXTURE_DIFFUSE: {diffuse_texture}\n")
        f.write(f"MESH_NAME: {mesh_obj.name}\n")
        f.write(f"VERTEX_COUNT: {len(unique)}\n")
        for (p, n, uv, col, weights) in unique:
            f.write("VERT:\n")
            f.write(f"{p.x:.5f} {p.y:.5f} {p.z:.5f}\n")
            f.write(f"{n.x:.5f} {n.y:.5f} {n.z:.5f}\n")
            f.write(f"{uv[0]:.5f} {uv[1]:.5f}\n")

            if any(name and w > 0 for name, w in weights):
                f.write(" ".join(f"{name} {w:.5f}" for name, w in weights if name and w > 0) + "\n")
            else:
                f.write("None\n")
            f.write("\n")

        f.write(f"INDEX_COUNT: {len(indices)}\n")
        f.write(" ".join(str(index) for index in indices))
        f.write("\n")
    finally:
        # Free evaluated mesh
        mesh_eval.to_mesh_clear()

def export_game_data(filepath, diffuse_texture):
    _, _, _, _ = conv_mats()
    cur = bpy.context.scene.frame_current
    try:
        with open(filepath, "w") as f:
            f.write("# WiseModel 0.0.1\n")

            armatures = [o for o in bpy.context.selected_objects if o.type == 'ARMATURE']
            meshes = [o for o in bpy.context.selected_objects if o.type == 'MESH']

            # Headless exports and saved Blender files may have no active
            # selection. Fall back only when the scene is unambiguous.
            if not armatures:
                candidates = [o for o in bpy.data.objects if o.type == 'ARMATURE']
                if len(candidates) == 1:
                    armatures = candidates
            if not meshes:
                candidates = [o for o in bpy.data.objects if o.type == 'MESH']
                if len(candidates) == 1:
                    meshes = candidates

            if not armatures or not meshes:
                print("Select one armature and one mesh.")
                return {'CANCELLED'}

            arm  = armatures[0]
            mesh = meshes[0]

            bone_index_of = write_skeleton_and_anims(f, arm, mesh)

            # freeze pose for mesh export
            bpy.context.scene.frame_set(0)
            write_mesh(f, mesh, bone_index_of, diffuse_texture)

        print(f"Exported data to {filepath}")
    finally:
        bpy.context.scene.frame_set(cur)
        
def move_texture_file(diffuse_texture_path, parent_dir):
    source = Path(diffuse_texture_path).resolve()
    destination = (Path(parent_dir) / source.name).resolve()

    if source == destination:
        return

    shutil.copy2(source, destination)
        
# ===================================================
# Output vars, CHANGE STUFF HERE
# ===================================================
# where is the texture file located currently
diffuse_texture_path = Path(
    r"E:\Software_Dev\rust\rust-wgpu-engine\resources\models\animated\y_robot\people_texture_map.png"
)
# where should we put the mesh/armature
output_mesh_path = Path(
    r"E:\Software_Dev\rust\rust-wgpu-engine\resources\models\animated\y_robot\y_robot_bc.txt"
)
# what should we name the texture file (it will go where the mesh goes)
diffuse_texture_filename = "people_texture_map.png"
# ===================================================
# ===================================================

output_parent_dir = output_mesh_path.parent
os.makedirs(output_parent_dir, exist_ok=True)
move_texture_file(diffuse_texture_path, output_parent_dir)
export_game_data(output_mesh_path, diffuse_texture_filename)
