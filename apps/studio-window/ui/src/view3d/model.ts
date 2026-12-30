// A car's model.glb as the view shows it: its parts and materials by the names the car's file uses.

import * as THREE from "three";
import { GLTFLoader, type GLTF } from "three/addons/loaders/GLTFLoader.js";

import type { CarFile, Finish, Material } from "../areas/cars/car.js";

export interface Part {
  /** Its node's name in the file; `node_<n>` without one. */
  name: string;
  meshes: THREE.Mesh[];
  triangles: number;
  materials: string[];
  /** The parts under the same named node of the file: tyre, rim and brake of a wheel. */
  group?: { name: string; parts: string[] };
}

interface Finished {
  original: THREE.Material;
  made: THREE.MeshPhysicalMaterial;
}

export class Model {
  /** Scaled, turned and moved as the car's file says. */
  readonly root = new THREE.Group();
  readonly parts = new Map<string, Part>();
  /** By name; `material_<n>` without one. */
  readonly materials = new Map<string, Finished>();
  private design: THREE.Texture | null = null;
  /** Pictures of the colours, by the name the car's file gives them. */
  private readonly designs = new Map<string, THREE.Texture>();
  private readonly byMesh = new Map<THREE.Object3D, Part>();

  static async load(bytes: ArrayBuffer): Promise<Model> {
    const manager = new THREE.LoadingManager();
    // The file holds everything it needs: nothing is fetched from anywhere.
    manager.setURLModifier((url) => (url.startsWith("blob:") || url.startsWith("data:") ? url : "data:,"));
    return new Model(await new GLTFLoader(manager).parseAsync(bytes, ""));
  }

  private constructor(gltf: GLTF) {
    const json = gltf.parser.json as { nodes?: { name?: string; children?: number[]; mesh?: number }[]; materials?: { name?: string }[] };
    const place = (object: THREE.Object3D | THREE.Material) => gltf.parser.associations.get(object as never) as { nodes?: number; materials?: number } | undefined;
    const names = new Map<THREE.Material, string>();
    const partNames = new Map<number, string>();
    this.root.rotation.order = "ZYX"; // about x first, then y, then z
    this.root.add(gltf.scene);
    gltf.scene.traverse((object) => {
      if (!(object instanceof THREE.Mesh)) return;
      const mesh = object as THREE.Mesh<THREE.BufferGeometry, THREE.Material>;
      let holder: THREE.Object3D | null = mesh;
      while (holder && place(holder)?.nodes === undefined) holder = holder.parent;
      const node = holder ? place(holder)!.nodes! : -1;
      const name = json.nodes?.[node]?.name || `node_${node}`;
      partNames.set(node, name);
      const part = this.parts.get(name) ?? { name, meshes: [], triangles: 0, materials: [] };
      this.parts.set(name, part);
      this.byMesh.set(mesh, part);
      part.meshes.push(mesh);
      const count = mesh.geometry.index?.count ?? mesh.geometry.attributes.position?.count ?? 0;
      part.triangles += Math.floor(count / 3);
      if (!mesh.geometry.attributes.normal) mesh.geometry.computeVertexNormals();

      const original = mesh.material;
      const known = names.get(original);
      const index = place(original)?.materials;
      const material = known ?? ((index !== undefined && json.materials?.[index]?.name) || `material_${index ?? names.size}`);
      names.set(original, material);
      if (!this.materials.has(material)) {
        const made = new THREE.MeshPhysicalMaterial();
        if (original instanceof THREE.MeshPhysicalMaterial) made.copy(original);
        else if (original instanceof THREE.MeshStandardMaterial) THREE.MeshStandardMaterial.prototype.copy.call(made, original);
        // Its colours come out as in the pictures `carrender` makes. `copy` takes this over too.
        made.toneMapped = false;
        this.materials.set(material, { original: made.clone(), made });
      }
      mesh.material = this.materials.get(material)!.made;
      if (!part.materials.includes(material)) part.materials.push(material);
    });
    this.groups(json.nodes ?? [], partNames);
  }

  /** Tells each part which others hang on the same node, where the file has such groups. */
  private groups(nodes: { name?: string; children?: number[]; mesh?: number }[], names: Map<number, string>): void {
    nodes.forEach((node, n) => {
      // A node with a shape of its own is a part, not a group; one that holds nearly everything says nothing.
      const parts = (node.children ?? []).map((child) => names.get(child)).filter((name): name is string => !!name && this.parts.has(name));
      if (node.mesh !== undefined || parts.length < 2 || parts.length > this.parts.size / 2) return;
      const group = { name: node.name ?? `node_${n}`, parts };
      for (const name of parts) this.parts.get(name)!.group = group;
    });
  }

  partOf(mesh: THREE.Object3D): Part | undefined {
    return this.byMesh.get(mesh);
  }

  materialOf(mesh: THREE.Object3D): string {
    const made = (mesh as THREE.Mesh).material;
    return [...this.materials].find(([, held]) => held.made === made)?.[0] ?? "";
  }

  /**
   * A paint design on everything that is paint, over the paint's own layout (TEXCOORD_0); null for the plain colour. Seen
   * after the next `dress`.
   */
  wear(design: THREE.Texture | null): void {
    if (this.design !== design) this.design?.dispose();
    this.design = design;
    if (!design) return;
    design.colorSpace = THREE.SRGBColorSpace;
    design.flipY = false; // as glTF has it
    design.anisotropy = 8;
  }

  /** Reads the pictures of a colour with `read`; true when there are new ones to show. */
  async readDesign(car: CarFile, colour: number, read: (file: string) => Promise<ArrayBuffer>): Promise<boolean> {
    const missing = [...new Set(Object.values(car.colours[colour]?.design ?? {}))].filter((file) => !this.designs.has(file));
    await Promise.all(missing.map(async (file) => {
      const picture = new THREE.Texture(await createImageBitmap(new Blob([await read(file)]), { colorSpaceConversion: "none", premultiplyAlpha: "none" }));
      picture.colorSpace = THREE.SRGBColorSpace;
      picture.flipY = false;
      picture.wrapS = picture.wrapT = THREE.RepeatWrapping;
      picture.anisotropy = 8;
      picture.needsUpdate = true;
      this.designs.set(file, picture);
    }));
    return missing.length > 0;
  }

  get triangles(): number {
    return [...this.parts.values()].reduce((sum, part) => sum + part.triangles, 0);
  }

  /** Lays the model out and colours it as `car` says; `colour` is the place of the paint to show. */
  dress(car: CarFile, colour: number): void {
    const { scale, turn, move } = car.fit;
    this.root.scale.setScalar(scale);
    this.root.rotation.set(...(turn.map(THREE.MathUtils.degToRad) as [number, number, number]), "ZYX");
    this.root.position.set(...move);
    this.root.updateMatrixWorld(true);
    const paint = car.colours[colour];
    for (const [name, { original, made }] of this.materials) {
      made.copy(original as THREE.MeshPhysicalMaterial);
      finish(made, car.materials[name] ?? {}, paint);
      if (car.materials[name]?.kind === "paint") {
        const design = this.design ?? this.designs.get(paint?.design?.[name] ?? "");
        if (design) made.map = design;
        overPaint(made, !design && !original.transparent && original.alphaTest === 0, original.alphaTest > 0);
      }
      made.needsUpdate = true;
    }
    for (const part of this.parts.values()) {
      const hidden = car.parts[part.name] === "hidden";
      for (const mesh of part.meshes) {
        mesh.visible = !hidden;
        mesh.matrixAutoUpdate = true;
      }
    }
  }

  /** Turns a part about an axle in the car's space, away from how the model stands; `dress` puts it back. */
  turn(name: string, pivot: number[], axis: number[], degrees: number): void {
    const place = new THREE.Vector3(...(pivot as [number, number, number]));
    const about = new THREE.Vector3(...(axis as [number, number, number])).normalize();
    const move = new THREE.Matrix4().makeTranslation(place)
      .multiply(new THREE.Matrix4().makeRotationAxis(about, THREE.MathUtils.degToRad(degrees)))
      .multiply(new THREE.Matrix4().makeTranslation(place.negate()));
    for (const mesh of this.parts.get(name)?.meshes ?? []) {
      mesh.updateMatrix();
      const above = mesh.parent!.matrixWorld;
      mesh.matrixAutoUpdate = false;
      mesh.matrix.premultiply(above).premultiply(move).premultiply(above.clone().invert());
      mesh.updateMatrixWorld(true);
    }
  }

  /** The box around `parts` in the car's space, or around everything. */
  box(parts?: Iterable<Part>): THREE.Box3 {
    const box = new THREE.Box3();
    this.root.updateMatrixWorld(true);
    for (const part of parts ?? this.parts.values()) for (const mesh of part.meshes) if (mesh.visible || parts) box.expandByObject(mesh, true);
    return box;
  }

  /** What the material looks like in the file itself, for the panel. */
  original(name: string): { colour: string; rough: number; metal: number; clear: boolean } | null {
    const found = this.materials.get(name)?.original as THREE.MeshPhysicalMaterial | undefined;
    return found ? { colour: `#${found.color.getHexString()}`, rough: found.roughness, metal: found.metalness, clear: found.transparent || found.transmission > 0 } : null;
  }

  dispose(): void {
    this.design?.dispose();
    for (const design of this.designs.values()) design.dispose();
    this.root.removeFromParent();
    this.root.traverse((object) => object instanceof THREE.Mesh && (object as THREE.Mesh).geometry.dispose());
    for (const { made, original } of this.materials.values()) {
      for (const value of Object.values(original)) if (value instanceof THREE.Texture) value.dispose();
      made.dispose();
    }
  }
}

/** As the game draws paint: its picture lies over the colour by its alpha instead of tinting it, and has the holes. */
function overPaint(made: THREE.MeshPhysicalMaterial, solid: boolean, holes: boolean): void {
  made.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader.replace("#include <map_fragment>", `#ifdef USE_MAP
      vec4 over = texture2D(map, vMapUv);
      diffuseColor.rgb = mix(diffuseColor.rgb, over.rgb, ${solid ? "1.0" : "over.a"});
      ${holes ? "diffuseColor.a = over.a;" : ""}
    #endif`);
  };
  made.customProgramCacheKey = () => `paint ${solid} ${holes}`;
}

/** How each kind of material starts out, before the author's own numbers. */
const KINDS: Record<Finish, (made: THREE.MeshPhysicalMaterial) => void> = {
  // The clear coat alone mirrors: with the paint under it doing so too, all of it is white at a flat angle.
  paint: (m) => Object.assign(m, { roughness: 0.35, metalness: 0.1, clearcoat: 1, clearcoatRoughness: 0.03, specularIntensity: 0 }),
  metal: (m) => Object.assign(m, { roughness: 0.35, metalness: 1 }),
  chrome: (m) => Object.assign(m, { roughness: 0.04, metalness: 1 }),
  glass: (m) => Object.assign(m, { roughness: 0.02, metalness: 0, transparent: true, opacity: 0.3, depthWrite: false }),
  rubber: (m) => Object.assign(m, { roughness: 0.9, metalness: 0 }),
  plastic: (m) => Object.assign(m, { roughness: 0.55, metalness: 0 }),
  light: (m) => Object.assign(m, { roughness: 0.15, metalness: 0 }),
};

export function finish(made: THREE.MeshPhysicalMaterial, wish: Material, paint: CarFile["colours"][number] | undefined): void {
  // Glass by refraction draws the whole scene once more; the game draws it as a thin sheet, and so does this view.
  if (made.transmission > 0) {
    made.transmission = 0;
    KINDS.glass(made);
  }
  if (wish.kind) {
    // Only glass is drawn half through; what else is see-through is cut out at the middle, as in the game.
    if (made.transparent && wish.kind !== "glass" && wish.kind !== "paint") made.alphaTest = 0.5;
    made.transparent = made.transparent && wish.kind === "glass";
    made.opacity = 1;
    KINDS[wish.kind](made);
  }
  if (wish.kind === "paint" && paint) {
    made.color.set(paint.colour.slice(0, 7));
    made.metalness = 0.1 + 0.7 * paint.metallic;
    // The game draws its own cars, and copies of them, without the clear coat that whitens other paint at a flat angle.
    const light = made.userData.light as { sharpness?: number } | undefined;
    if (light) Object.assign(made, { clearcoat: 0, specularIntensity: 1, roughness: 1 / Math.max(light.sharpness ?? 1, 1), metalness: paint.metallic });
    if (paint.pearl > 0 && paint.pearl_colour) {
      made.sheen = paint.pearl;
      made.sheenColor.set(paint.pearl_colour.slice(0, 7));
      made.sheenRoughness = 0.4;
    }
  } else if (wish.colour) {
    made.color.set(wish.colour.slice(0, 7));
    if (wish.colour.length === 9) {
      made.opacity = parseInt(wish.colour.slice(7), 16) / 255;
      made.transparent = made.opacity < 1;
    }
  }
  if (wish.rough !== undefined) made.roughness = wish.rough;
  if (wish.metal !== undefined) made.metalness = wish.metal;
  // The game's own lamps are off, as in its pictures of cars, unless the author says how much they glow. The reader of its
  // cars marks them.
  if (wish.kind === "light" && made.userData.light) made.emissive.set(0);
  if (wish.glow !== undefined) {
    made.emissive.copy(made.color);
    made.emissiveIntensity = wish.glow;
  }
}
