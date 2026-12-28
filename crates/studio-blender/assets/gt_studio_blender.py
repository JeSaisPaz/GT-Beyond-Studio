"""GT Beyond Studio: open model.glb in Blender and send changes back.

Run by the Studio:
    blender --python gt_studio_blender.py -- <path>/model.glb

The original GLB is read for its names and material data before import. A temporary copy with
small marker extras is imported so Blender's custom properties keep every original name (also
duplicate and long ones). On send back, the exported GLB gets those names and the material data
Blender does not know (extensions, emissive strength, pictures they use) from the original model.
"""

import copy
import json
import os
import struct
import sys

import bpy

MODEL_PATH = None
OLD_MODEL = None

JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
MAX_GLB_JSON = 64 * 1024 * 1024
COPY_CHUNK = 1024 * 1024


def model_path_from_argv():
    argv = sys.argv
    args = argv[argv.index("--") + 1 :] if "--" in argv else []
    if not args:
        raise RuntimeError("GT Beyond Studio: no model file was given.")
    return os.path.abspath(args[0])


def copy_stream(src, dst, remaining):
    while remaining > 0:
        chunk = src.read(min(COPY_CHUNK, remaining))
        if not chunk:
            raise RuntimeError("The model file ended before its declared length.")
        dst.write(chunk)
        remaining -= len(chunk)


def read_glb(path):
    """Read only the GLB JSON chunk (bounded), not the binary pictures and geometry."""
    with open(path, "rb") as f:
        f.seek(0, os.SEEK_END)
        size = f.tell()
        f.seek(0)
        header = f.read(12)
        if len(header) != 12:
            raise RuntimeError(f"{path} is not a GLB file.")
        magic, version, total = struct.unpack("<4sII", header)
        if magic != b"glTF" or version != 2 or total != size:
            raise RuntimeError(f"{path} is not a complete GLB file.")
        chunk_head = f.read(8)
        if len(chunk_head) != 8:
            raise RuntimeError(f"{path} has no JSON chunk.")
        json_len, chunk_type = struct.unpack("<II", chunk_head)
        if chunk_type != JSON_CHUNK or json_len == 0 or json_len > MAX_GLB_JSON:
            raise RuntimeError(f"{path} has an invalid JSON chunk.")
        data = f.read(json_len)
        old = json.loads(data.decode("utf-8"))
        rest_offset = 12 + 8 + json_len
        bin_start = None
        bin_len = 0
        offset = rest_offset
        while offset + 8 <= size:
            f.seek(offset)
            head = f.read(8)
            if len(head) != 8:
                break
            length, chunk_type = struct.unpack("<II", head)
            if chunk_type == BIN_CHUNK:
                bin_start = offset + 8
                bin_len = length
                break
            offset += 8 + length
    return {
        "path": path,
        "size": size,
        "json": old,
        "rest_offset": rest_offset,
        "bin_start": bin_start,
        "bin_len": bin_len,
    }


def choose_marker(old):
    used = set()
    for section in ("nodes", "materials", "scenes", "meshes"):
        for item in old.get(section, []):
            extras = item.get("extras")
            if isinstance(extras, dict):
                used.update(extras.keys())
    marker = "_gtstudio_origin"
    while marker in used:
        marker += "_"
    return marker


def origin_marker(kind, index, name):
    return json.dumps({"kind": kind, "index": index, "name": name}, ensure_ascii=True)


def write_import_copy(model, marker):
    """A temporary GLB with marker extras on every node and material, streamed in chunks."""
    patched = copy.deepcopy(model["json"])
    for kind, section in (("node", "nodes"), ("material", "materials")):
        for index, item in enumerate(patched.get(section, [])):
            extras = item.get("extras")
            if not isinstance(extras, dict):
                extras = {}
                item["extras"] = extras
            original = model["json"][section][index]
            extras[marker] = origin_marker(kind, index, original.get("name"))
    data = json.dumps(patched, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    while len(data) % 4:
        data += b" "
    directory = os.path.dirname(model["path"])
    name = os.path.basename(model["path"])
    import_path = os.path.join(directory, f".{name}.{os.getpid()}.import.glb")
    rest_len = model["size"] - model["rest_offset"]
    total = 12 + 8 + len(data) + rest_len
    with open(model["path"], "rb") as src, open(import_path, "wb") as dst:
        dst.write(b"glTF" + struct.pack("<II", 2, total))
        dst.write(struct.pack("<I", len(data)) + b"JSON" + data)
        src.seek(model["rest_offset"])
        copy_stream(src, dst, rest_len)
    return import_path


def read_glb_chunks(path):
    """JSON and BIN location of a GLB, without reading its binary chunk."""
    with open(path, "rb") as f:
        f.seek(0, os.SEEK_END)
        size = f.tell()
        f.seek(0)
        header = f.read(12)
        if len(header) != 12:
            raise RuntimeError("Blender wrote an invalid GLB file.")
        magic, version, total = struct.unpack("<4sII", header)
        if magic != b"glTF" or version != 2 or total != size:
            raise RuntimeError("Blender wrote an incomplete GLB file.")
        head = f.read(8)
        if len(head) != 8:
            raise RuntimeError("Blender wrote an invalid GLB file.")
        json_len, chunk_type = struct.unpack("<II", head)
        if chunk_type != JSON_CHUNK or json_len == 0 or json_len > MAX_GLB_JSON:
            raise RuntimeError("Blender wrote an invalid GLB JSON chunk.")
        data = f.read(json_len)
        document = json.loads(data.decode("utf-8"))
        rest_offset = 12 + 8 + json_len
        bin_start = None
        bin_len = 0
        if rest_offset + 8 <= size:
            f.seek(rest_offset)
            head = f.read(8)
            if len(head) == 8:
                length, chunk_type = struct.unpack("<II", head)
                if chunk_type == BIN_CHUNK:
                    bin_start = rest_offset + 8
                    bin_len = length
    return document, bin_start, bin_len


def collect_extension_names(value):
    names = set()
    if isinstance(value, dict):
        extensions = value.get("extensions")
        if isinstance(extensions, dict):
            names.update(extensions.keys())
        for child in value.values():
            names.update(collect_extension_names(child))
    elif isinstance(value, list):
        for child in value:
            names.update(collect_extension_names(child))
    return names


class MaterialRestore:
    def __init__(self, old, new_json, new_bin_len):
        self.old = old
        self.new_json = new_json
        self.new_bin_len = new_bin_len
        self.old_bin_start = old["bin_start"] or 0
        self.appends = []
        self.image_map = {}
        self.texture_map = {}
        self.sampler_map = {}
        self.needed_extensions = set()

    def add_used(self, names):
        self.needed_extensions.update(names)
        used = self.new_json.get("extensionsUsed")
        if not isinstance(used, list):
            used = []
            self.new_json["extensionsUsed"] = used
        for name in sorted(names):
            if name not in used:
                used.append(name)

    def restore_value(self, value):
        if isinstance(value, dict):
            out = {key: self.restore_value(child) for key, child in value.items()}
            if (
                isinstance(out.get("index"), int)
                and 0 <= out["index"] < len(self.old["json"].get("textures", []))
                and set(out.keys()) <= {"index", "texCoord", "extensions", "scale", "strength"}
            ):
                out["index"] = self.ensure_texture(out["index"])
            return out
        if isinstance(value, list):
            return [self.restore_value(child) for child in value]
        return copy.deepcopy(value)

    def ensure_texture(self, old_index):
        if old_index in self.texture_map:
            return self.texture_map[old_index]
        old_textures = self.old["json"].get("textures", [])
        if not (0 <= old_index < len(old_textures)):
            raise RuntimeError("The original model refers to a missing texture.")
        texture = copy.deepcopy(old_textures[old_index])
        if isinstance(texture.get("source"), int):
            texture["source"] = self.ensure_image(texture["source"])
        if isinstance(texture.get("sampler"), int):
            texture["sampler"] = self.ensure_sampler(texture["sampler"])
        textures = self.new_json.get("textures")
        if not isinstance(textures, list):
            textures = []
            self.new_json["textures"] = textures
        textures.append(texture)
        new_index = len(textures) - 1
        self.texture_map[old_index] = new_index
        return new_index

    def ensure_sampler(self, old_index):
        if old_index in self.sampler_map:
            return self.sampler_map[old_index]
        old_samplers = self.old["json"].get("samplers", [])
        if not (0 <= old_index < len(old_samplers)):
            raise RuntimeError("The original model refers to a missing sampler.")
        sampler = copy.deepcopy(old_samplers[old_index])
        samplers = self.new_json.get("samplers")
        if not isinstance(samplers, list):
            samplers = []
            self.new_json["samplers"] = samplers
        for i, existing in enumerate(samplers):
            if existing == sampler:
                self.sampler_map[old_index] = i
                return i
        samplers.append(sampler)
        new_index = len(samplers) - 1
        self.sampler_map[old_index] = new_index
        return new_index

    def ensure_image(self, old_index):
        if old_index in self.image_map:
            return self.image_map[old_index]
        old_images = self.old["json"].get("images", [])
        if not (0 <= old_index < len(old_images)):
            raise RuntimeError("The original model refers to a missing picture.")
        old_image = old_images[old_index]
        images = self.new_json.get("images")
        if not isinstance(images, list):
            images = []
            self.new_json["images"] = images
        image = copy.deepcopy(old_image)
        if isinstance(old_image.get("bufferView"), int):
            old_views = self.old["json"].get("bufferViews", [])
            if not (0 <= old_image["bufferView"] < len(old_views)):
                raise RuntimeError("The original model has a damaged picture.")
            old_view = old_views[old_image["bufferView"]]
            offset = old_view.get("byteOffset", 0)
            length = old_view.get("byteLength")
            if not isinstance(offset, int) or not isinstance(length, int) or offset < 0 or length < 0:
                raise RuntimeError("The original model has a damaged picture.")
            if self.old["bin_start"] is None or offset + length > self.old["bin_len"]:
                raise RuntimeError("The original model has a damaged picture.")
            pad = (-length) % 4
            start = self.new_bin_len
            self.appends.append((self.old_bin_start + offset, length, pad))
            self.new_bin_len += length + pad
            views = self.new_json.get("bufferViews")
            if not isinstance(views, list):
                views = []
                self.new_json["bufferViews"] = views
            views.append({"buffer": 0, "byteOffset": start, "byteLength": length})
            image.pop("uri", None)
            image["bufferView"] = len(views) - 1
        images.append(image)
        new_index = len(images) - 1
        self.image_map[old_index] = new_index
        return new_index

    def restore_material(self, old_material, new_material):
        old_ext = old_material.get("extensions")
        if not isinstance(old_ext, dict) or not old_ext:
            return
        new_ext = new_material.get("extensions")
        if not isinstance(new_ext, dict):
            new_ext = {}
            new_material["extensions"] = new_ext
        for key, old_value in old_ext.items():
            if key == "KHR_materials_emissive_strength":
                # Blender normalises emissiveFactor and strength together; keep the original pair.
                if "emissiveFactor" in old_material:
                    new_material["emissiveFactor"] = copy.deepcopy(old_material["emissiveFactor"])
                else:
                    new_material.pop("emissiveFactor", None)
                restored = self.restore_value(old_value)
                new_ext[key] = restored
                self.add_used({key} | collect_extension_names(restored))
            elif key not in new_ext:
                restored = self.restore_value(old_value)
                new_ext[key] = restored
                self.add_used({key} | collect_extension_names(restored))
        if not new_ext:
            new_material.pop("extensions", None)


def restore_origin(item, marker, kind, old_list):
    extras = item.get("extras")
    if not isinstance(extras, dict) or marker not in extras:
        return None
    raw = extras.pop(marker)
    if not extras:
        item.pop("extras", None)
    try:
        info = json.loads(raw)
    except (TypeError, ValueError):
        return None
    if info.get("kind") != kind:
        return None
    name = info.get("name")
    if name is None:
        item.pop("name", None)
    else:
        item["name"] = name
    index = info.get("index")
    if isinstance(index, int) and 0 <= index < len(old_list):
        return old_list[index]
    return None


def restore_export(exported_json, old, marker, exported_bin_len):
    old_nodes = old["json"].get("nodes", [])
    old_materials = old["json"].get("materials", [])
    for node in exported_json.get("nodes", []):
        restore_origin(node, marker, "node", old_nodes)
    context = MaterialRestore(old, exported_json, exported_bin_len)
    for material in exported_json.get("materials", []):
        old_material = restore_origin(material, marker, "material", old_materials)
        if old_material is not None:
            context.restore_material(old_material, material)
    # Blender adds KHR_texture_transform and KHR_materials_variants to extensionsRequired even
    # when the original model only used them optionally; keep the original list.
    old_required = old["json"].get("extensionsRequired")
    if isinstance(old_required, list):
        used = exported_json.get("extensionsUsed", [])
        required = [name for name in old_required if name in used]
        if required:
            exported_json["extensionsRequired"] = required
        else:
            exported_json.pop("extensionsRequired", None)
    else:
        exported_json.pop("extensionsRequired", None)
    buffers = exported_json.get("buffers")
    if isinstance(buffers, list) and buffers and "uri" not in buffers[0]:
        buffers[0]["byteLength"] = context.new_bin_len
    return context


def rebuild_glb(original, exported_path, exported_bin_start, exported_bin_len, document, context, output_path):
    data = json.dumps(document, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    while len(data) % 4:
        data += b" "
    binary_len = context.new_bin_len
    if exported_bin_start is None:
        binary_len = 0
        if context.appends:
            raise RuntimeError("Blender wrote a GLB without its binary chunk.")
    total = 12 + 8 + len(data) + (8 + binary_len if exported_bin_start is not None else 0)
    with open(exported_path, "rb") as exported, open(original, "rb") as old, open(output_path, "wb") as dst:
        dst.write(b"glTF" + struct.pack("<II", 2, total))
        dst.write(struct.pack("<I", len(data)) + b"JSON" + data)
        if exported_bin_start is not None:
            dst.write(struct.pack("<I", binary_len) + b"BIN\0")
            exported.seek(exported_bin_start)
            copy_stream(exported, dst, exported_bin_len)
            for old_offset, length, pad in context.appends:
                old.seek(old_offset)
                copy_stream(old, dst, length)
                if pad:
                    dst.write(b"\0" * pad)
        dst.flush()


def clear_start_scene():
    """Remove Blender's start objects and data so imported names stay exact (no .001)."""
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj, do_unlink=True)
    for collection in list(bpy.data.collections):
        bpy.data.collections.remove(collection)
    for blocks in (
        bpy.data.meshes,
        bpy.data.curves,
        bpy.data.materials,
        bpy.data.images,
        bpy.data.textures,
        bpy.data.cameras,
        bpy.data.lights,
        bpy.data.armatures,
        bpy.data.actions,
        bpy.data.node_groups,
    ):
        for block in list(blocks):
            try:
                blocks.remove(block)
            except (RuntimeError, ReferenceError):
                pass
    for scene in bpy.data.scenes:
        for child in list(scene.collection.children):
            scene.collection.children.unlink(child)


def set_metres():
    for scene in bpy.data.scenes:
        scene.unit_settings.system = "METRIC"
        scene.unit_settings.scale_length = 1.0
        scene.unit_settings.length_unit = "METERS"


def import_model(path):
    result = bpy.ops.import_scene.gltf(filepath=path)
    if "FINISHED" not in result:
        raise RuntimeError(f"Blender could not import {path}.")


def export_model(original):
    """Export to a temporary GLB, put original names and material data back, then replace."""
    old = OLD_MODEL
    if old is None:
        old = read_glb(original)
    original = os.path.abspath(original)
    directory = os.path.dirname(original)
    name = os.path.basename(original)
    exported = os.path.join(directory, f".{name}.{os.getpid()}.export.glb")
    patched = os.path.join(directory, f".{name}.{os.getpid()}.patched.glb")
    for leftover in (exported, patched):
        if os.path.exists(leftover):
            os.remove(leftover)
    try:
        result = bpy.ops.export_scene.gltf(
            filepath=exported,
            export_format="GLB",
            check_existing=False,
            export_materials="EXPORT",
            export_yup=True,
            export_extras=True,
        )
        if "FINISHED" not in result or not os.path.isfile(exported):
            raise RuntimeError("Blender could not write the model file.")
        if os.path.getsize(exported) < 20:
            raise RuntimeError("Blender wrote an empty model file.")
        document, bin_start, bin_len = read_glb_chunks(exported)
        marker = old.get("marker") or choose_marker(old["json"])
        context = restore_export(document, old, marker, bin_len)
        rebuild_glb(original, exported, bin_start, bin_len, document, context, patched)
        os.replace(patched, original)
    finally:
        for leftover in (exported, patched):
            if os.path.exists(leftover):
                try:
                    os.remove(leftover)
                except OSError:
                    pass


class GTSTUDIO_OT_send_back(bpy.types.Operator):
    bl_idname = "gtstudio.send_back"
    bl_label = "Send back to GT Beyond Studio"
    bl_description = "Save the model into the GT Beyond Studio project"
    bl_options = {"REGISTER"}

    def execute(self, context):
        try:
            export_model(MODEL_PATH)
        except Exception as error:  # Blender shows the sentence to the author
            self.report({"ERROR"}, str(error))
            return {"CANCELLED"}
        self.report({"INFO"}, "Saved back to GT Beyond Studio")
        return {"FINISHED"}


class GTSTUDIO_PT_send_back(bpy.types.Panel):
    bl_label = "GT Beyond Studio"
    bl_idname = "GTSTUDIO_PT_send_back"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "GT Beyond Studio"

    def draw(self, context):
        self.layout.operator(GTSTUDIO_OT_send_back.bl_idname, icon="EXPORT")


def draw_file_menu(self, context):
    self.layout.separator()
    self.layout.operator(
        GTSTUDIO_OT_send_back.bl_idname,
        text="Send back to GT Beyond Studio",
        icon="EXPORT",
    )


def register():
    bpy.utils.register_class(GTSTUDIO_OT_send_back)
    bpy.utils.register_class(GTSTUDIO_PT_send_back)
    try:
        bpy.types.TOPBAR_MT_file.append(draw_file_menu)
    except (AttributeError, RuntimeError):
        pass


def main():
    global MODEL_PATH, OLD_MODEL
    MODEL_PATH = model_path_from_argv()
    OLD_MODEL = read_glb(MODEL_PATH)
    marker = choose_marker(OLD_MODEL["json"])
    OLD_MODEL["marker"] = marker
    import_path = write_import_copy(OLD_MODEL, marker)
    try:
        clear_start_scene()
        import_model(import_path)
    finally:
        try:
            os.remove(import_path)
        except OSError:
            pass
    set_metres()
    register()


if __name__ == "__main__":
    main()
