// The 3D view: a studio with a grid of metres, one model, marks for the four wheels, handles to move things.
// It draws only when something changed.

import * as THREE from "three";
import { TransformControls } from "three/addons/controls/TransformControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";

import { h } from "../dom.js";
import { t } from "../i18n.js";
import { Hands } from "./camera.js";
import { Cube, type Side } from "./cube.js";
import type { Model, Part } from "./model.js";

export type { Side };
export const WHEELS = ["fl", "fr", "rl", "rr"] as const;
export type WheelName = (typeof WHEELS)[number];

export interface WheelMark {
  centre: [number, number, number];
  radius: number;
  width: number;
}

export type Grip = "translate" | "rotate" | "scale";

/** What was clicked: a part of the model, the mark of a wheel, or nothing. */
export type Picked = { part: string; again: boolean } | { wheel: WheelName } | null;

/** A place on the car, in its finished space. */
export interface Hit {
  part: string;
  material: string;
  point: [number, number, number];
  normal: [number, number, number];
  /** What of the frame of a sticker lies there; a grip can also hang beside the car, `part` is empty then. */
  frame?: "size" | "turn";
}

/** Where a sticker lies, as `studio-paint` has it: `turn` in degrees about `direction`, which points away from the car. */
export interface Frame {
  position: [number, number, number];
  direction: [number, number, number];
  size: [number, number];
  turn: number;
}

const ORANGE = 0xf08a1d;
const BLUE = 0x9bcbe0;

export class View {
  readonly canvas: HTMLCanvasElement;
  readonly hands: Hands;
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly cube = new Cube();
  private readonly axleLine = new THREE.Line(
    new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(0, 0, -0.35), new THREE.Vector3(0, 0, 0.35)]),
    new THREE.LineBasicMaterial({ color: ORANGE, depthTest: false, transparent: true }),
  );
  private readonly stickerFrame = new THREE.Group();
  private readonly marks = new Map<WheelName, THREE.Group>();
  private readonly glow = new THREE.Group();
  private readonly grips: TransformControls;
  private readonly watcher: ResizeObserver;
  private frame = 0;
  private model: Model | null = null;
  private chosen: string[] = [];

  onPick: (picked: Picked) => void = () => {};
  /**
   * For tools that draw on the car. Gets the left button's press; if it answers true, it gets the moves and the release
   * too, and nothing is picked. `hit` is null beside the car.
   */
  onDraw: ((what: "down" | "move" | "up", hit: Hit | null, event: PointerEvent) => boolean) | null = null;
  /** Handles were let go; the held object's new place is in it. */
  onMoved: (held: THREE.Object3D) => void = () => {};

  constructor(private readonly holder: HTMLElement) {
    this.renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    this.canvas = this.renderer.domElement;
    this.canvas.tabIndex = 0;
    holder.append(this.canvas);

    const light = new THREE.PMREMGenerator(this.renderer);
    this.scene.environment = light.fromScene(new RoomEnvironment(), 0.03).texture;
    this.scene.environmentIntensity = 0.85;
    light.dispose();
    this.scene.background = backdrop();
    const sun = new THREE.DirectionalLight(0xffffff, 1.4);
    sun.position.set(-4, 7, 5);
    this.scene.add(sun, ...ground(), this.glow, this.axleLine, this.stickerFrame);
    this.axleLine.visible = false;
    this.axleLine.renderOrder = 10; // seen through the car

    const camera = new THREE.PerspectiveCamera(32, 1, 0.05, 200);
    this.hands = new Hands(camera, this.canvas, () => this.draw(), (event) =>
      !this.grips.dragging && this.grips.axis === null && !this.cube.at(event.offsetX, event.offsetY, this.canvas.clientWidth)
      && !this.hit(event.offsetX, event.offsetY) && this.pick(event.offsetX, event.offsetY, false) === null);
    this.hint();

    this.grips = new TransformControls(camera, this.canvas);
    this.grips.setSize(0.85);
    this.grips.setColors(0xd0544c, 0x7fb069, 0x4f8fb3, ORANGE);
    this.grips.addEventListener("change", () => this.draw());
    this.grips.addEventListener("dragging-changed", (event) => {
      if (event.value === false && this.grips.object) this.onMoved(this.grips.object);
    });
    this.scene.add(this.grips.getHelper());

    this.clicks();
    this.watcher = new ResizeObserver(() => this.resize());
    this.watcher.observe(holder);
  }

  /** Draws with the next picture of the screen. */
  draw(): void {
    this.frame ||= requestAnimationFrame(() => {
      this.frame = 0;
      this.renderer.render(this.scene, this.hands.camera);
      this.cube.draw(this.renderer, this.hands.camera);
    });
  }

  private resize(): void {
    const { clientWidth: width, clientHeight: height } = this.holder;
    if (!width || !height) return;
    this.renderer.setSize(width, height);
    this.hands.camera.aspect = width / height;
    this.hands.camera.updateProjectionMatrix();
    this.draw();
  }

  /** Names of the cube's sides. */
  names(name: (side: Side) => string): void {
    this.cube.name(name);
    this.draw();
  }

  show(model: Model | null): void {
    this.hold(null);
    this.model?.dispose();
    this.model = model;
    if (model) this.scene.add(model.root);
    this.mark([]);
    this.draw();
  }

  /** Everything there is, or a car's usual size on an empty floor. */
  box(): THREE.Box3 {
    const box = this.model?.box() ?? new THREE.Box3();
    return box.isEmpty() ? new THREE.Box3(new THREE.Vector3(-0.9, 0, -2.2), new THREE.Vector3(0.9, 1.3, 2.2)) : box;
  }

  /** Lights up `parts`. */
  mark(parts: string[]): void {
    this.chosen = parts;
    this.glow.clear();
    const paint = new THREE.MeshBasicMaterial({
      color: ORANGE, transparent: true, opacity: 0.55, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2, side: THREE.DoubleSide,
    });
    for (const name of parts) {
      for (const mesh of this.model?.parts.get(name)?.meshes ?? []) {
        const copy = new THREE.Mesh(mesh.geometry, paint);
        copy.matrixAutoUpdate = false;
        mesh.updateWorldMatrix(true, false);
        copy.matrix.copy(mesh.matrixWorld);
        this.glow.add(copy);
      }
    }
    this.draw();
  }

  /** A line where a steering wheel or needle has its axle. */
  axle(axle: { at: number[]; axis: number[] } | null): void {
    this.axleLine.visible = axle !== null;
    if (axle) {
      this.axleLine.position.fromArray(axle.at);
      this.axleLine.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), new THREE.Vector3().fromArray(axle.axis).normalize());
    }
    this.draw();
  }

  /** Draws the four wheel marks; `chosen` in orange. */
  wheels(wheels: Partial<Record<WheelName, WheelMark | undefined>>, chosen: WheelName | null): void {
    for (const name of WHEELS) {
      const held = this.grips.object === this.marks.get(name);
      const wheel = wheels[name];
      const old = this.marks.get(name);
      if (old) {
        if (held) this.hold(null);
        old.removeFromParent();
        this.marks.delete(name);
      }
      if (!wheel) continue;
      const mark = wheelMark(wheel, name.toUpperCase(), chosen === name ? ORANGE : BLUE);
      mark.userData.wheel = name;
      this.scene.add(mark);
      this.marks.set(name, mark);
      if (chosen === name && this.grip) this.hold(mark, this.grip);
    }
    this.draw();
  }

  private grip: Grip | null = null;

  /** Handles on the whole model (`"model"`) or on the mark of a wheel; `null` takes them away. */
  handles(what: "model" | WheelName | null, grip: Grip = "translate"): void {
    this.grip = what === null ? null : grip;
    const target = what === "model" ? this.model?.root : what ? this.marks.get(what) : undefined;
    this.hold(target ?? null, grip);
  }

  private hold(target: THREE.Object3D | null, grip: Grip = "translate"): void {
    if (!target) this.grips.detach();
    else {
      this.grips.setMode(grip);
      this.grips.attach(target);
    }
    this.draw();
  }

  fit(parts?: Part[]): void {
    this.hands.fit(parts?.length && this.model ? this.model.box(parts) : this.box());
  }

  home(): void {
    this.hands.home(this.box());
  }

  /** Says once how the view is turned; gone for good after the first turn. */
  private hint(): void {
    const seen = "view-hint-seen";
    if (localStorage.getItem(seen)) return;
    const line = h("p.view-hint", {}, t("view.hint"));
    this.holder.append(line);
    this.hands.onTurn = () => {
      localStorage.setItem(seen, "1");
      line.remove();
      this.hands.onTurn = () => {};
    };
  }

  private clicks(): void {
    let from: { x: number; y: number } | null = null;
    let drawing = false;
    this.canvas.addEventListener("pointermove", (event) => {
      if (drawing) this.onDraw?.("move", this.hit(event.offsetX, event.offsetY), event);
    });
    this.canvas.addEventListener("pointerdown", (event) => {
      drawing = event.button === 0 && (this.onDraw?.("down", this.hit(event.offsetX, event.offsetY), event) ?? false);
      if (drawing) return this.canvas.setPointerCapture(event.pointerId);
      from = event.button === 0 && !this.grips.dragging && this.grips.axis === null ? { x: event.offsetX, y: event.offsetY } : null;
    });
    this.canvas.addEventListener("pointerup", (event) => {
      if (drawing) {
        drawing = false;
        this.onDraw?.("up", this.hit(event.offsetX, event.offsetY), event);
        return;
      }
      if (!from || event.button !== 0 || Math.hypot(event.offsetX - from.x, event.offsetY - from.y) > 4) return;
      const side = this.cube.at(event.offsetX, event.offsetY, this.canvas.clientWidth);
      if (side) this.hands.face(side);
      else this.onPick(this.pick(event.offsetX, event.offsetY, event.ctrlKey || event.shiftKey || event.metaKey));
    });
    this.canvas.addEventListener("dblclick", () => {
      const parts = this.chosen.map((name) => this.model?.parts.get(name)).filter((part): part is Part => !!part);
      if (parts.length) this.fit(parts);
    });
  }

  private ray(x: number, y: number): THREE.Raycaster {
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2((x / this.canvas.clientWidth) * 2 - 1, 1 - (y / this.canvas.clientHeight) * 2), this.hands.camera);
    ray.params.Line.threshold = 0.02;
    return ray;
  }

  private nearest(ray: THREE.Raycaster): THREE.Intersection | undefined {
    const meshes = this.model ? [...this.model.parts.values()].flatMap((part) => part.meshes).filter((mesh) => mesh.visible) : [];
    return ray.intersectObjects(meshes, false)[0];
  }

  /** What of the car lies at a place of the canvas. */
  hit(x: number, y: number): Hit | null {
    const ray = this.ray(x, y);
    const grip = this.stickerFrame.visible ? ray.intersectObjects(this.stickerFrame.children, false).find((at) => at.object.userData.frame) : undefined;
    const frame = grip?.object.userData.frame as Hit["frame"];
    const found = this.nearest(ray);
    const part = found && this.model?.partOf(found.object);
    if (!found || !part) return grip ? { part: "", material: "", point: grip.point.toArray(), normal: [0, 0, 0], frame } : null;
    const normal = found.normal!.clone().transformDirection(found.object.matrixWorld);
    if (normal.dot(ray.ray.direction) > 0) normal.negate();
    return { part: part.name, material: this.model!.materialOf(found.object), point: found.point.toArray(), normal: normal.toArray(), frame };
  }

  /** Draws the frame of a sticker with a grip at each corner for its size and one above it for its turn. */
  frameOf(frame: Frame | null): void {
    this.stickerFrame.visible = frame !== null;
    this.stickerFrame.clear();
    if (frame) {
      // As Placement in crates/studio-paint/src/bake.rs.
      const out = new THREE.Vector3(...frame.direction).normalize();
      const right = (Math.abs(out.y) < 0.95 ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(0, 0, -1)).cross(out).normalize();
      const up = out.clone().cross(right).normalize();
      this.stickerFrame.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(right, up, out))
        .multiply(new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), THREE.MathUtils.degToRad(frame.turn)));
      this.stickerFrame.position.set(...frame.position).addScaledVector(out, 0.01);
      const [x, y] = [frame.size[0] / 2, frame.size[1] / 2];
      const paint = { color: ORANGE, depthTest: false, transparent: true };
      const above = y + Math.max(0.08, y * 0.3);
      const line = (...points: [number, number][]) => new THREE.Line(new THREE.BufferGeometry().setFromPoints(points.map(([px, py]) => new THREE.Vector2(px, py))), new THREE.LineBasicMaterial(paint));
      const size = THREE.MathUtils.clamp(Math.min(x, y) * 0.25, 0.012, 0.05);
      const grip = (px: number, py: number, what: Hit["frame"], shape: THREE.BufferGeometry) => {
        const mesh = new THREE.Mesh(shape, new THREE.MeshBasicMaterial({ ...paint, side: THREE.DoubleSide }));
        mesh.position.set(px, py, 0);
        mesh.userData.frame = what;
        return mesh;
      };
      this.stickerFrame.add(
        line([-x, -y], [x, -y], [x, y], [-x, y], [-x, -y]), line([0, y], [0, above]),
        ...[[-x, -y], [x, -y], [x, y], [-x, y]].map(([px, py]) => grip(px!, py!, "size", new THREE.PlaneGeometry(size, size))),
        grip(0, above, "turn", new THREE.CircleGeometry(size * 0.7, 20)));
      for (const child of this.stickerFrame.children) child.renderOrder = 11;
      this.stickerFrame.updateMatrixWorld(true);
    }
    this.draw();
  }

  private pick(x: number, y: number, again: boolean): Picked {
    const ray = this.ray(x, y);
    const mark = ray.intersectObjects([...this.marks.values()], true)[0];
    const hit = this.nearest(ray);
    // A mark is seen through the car, so it can also be picked through it, but a part right at the pointer wins if nearer.
    if (mark && (!hit || mark.distance < hit.distance + 0.25)) {
      let holder: THREE.Object3D | null = mark.object;
      while (holder && !holder.userData.wheel) holder = holder.parent;
      if (holder) return { wheel: holder.userData.wheel as WheelName };
    }
    const part = hit && this.model?.partOf(hit.object);
    return part ? { part: part.name, again } : null;
  }

  close(): void {
    this.watcher.disconnect();
    cancelAnimationFrame(this.frame);
    this.show(null);
    this.grips.dispose();
    this.renderer.dispose();
    this.canvas.remove();
  }
}

/** Dark metal behind the car, a little lighter where the floor meets it. */
function backdrop(): THREE.Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 4;
  canvas.height = 256;
  const pen = canvas.getContext("2d")!;
  const shade = pen.createLinearGradient(0, 0, 0, 256);
  for (const [at, colour] of [[0, "#17191b"], [0.5, "#33373a"], [0.62, "#2a2d30"], [1, "#141618"]] as const) shade.addColorStop(at, colour);
  pen.fillStyle = shade;
  pen.fillRect(0, 0, 4, 256);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
}

/**
 * The floor: a line each metre, thin ones each 20 cm near the car, the two axes, and which way is forward. Painted on one
 * sheet: lines that run past the camera are cut wrongly by some drivers, and a sheet can fade out.
 */
function ground(): THREE.Object3D[] {
  const sheet = new THREE.Mesh(new THREE.PlaneGeometry(60, 60).rotateX(-Math.PI / 2), new THREE.ShaderMaterial({
    transparent: true, depthWrite: false, side: THREE.DoubleSide,
    vertexShader: "varying vec2 at; void main() { at = position.xz; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }",
    fragmentShader: `varying vec2 at;
      // How much of a line of one pixel at every multiple of \`step\` covers this pixel; none where they lie too close.
      float lines(float step) {
        vec2 size = fwidth(at) / step;
        vec2 off = abs(fract(at / step - 0.5) - 0.5) / size;
        vec2 seen = (1.0 - min(off, 1.0)) * (1.0 - smoothstep(0.15, 0.5, size));
        return max(seen.x, seen.y);
      }
      void main() {
        float far = length(at);
        float grey = max(lines(1.0) * 0.32, lines(0.2) * 0.11 * (1.0 - smoothstep(4.0, 7.0, far)));
        vec2 axis = 1.0 - min(abs(at) / (fwidth(at) * 1.2), 1.0);
        vec4 colour = vec4(vec3(0.60, 0.63, 0.65), grey);
        colour = mix(colour, vec4(0.25, 0.47, 0.60, 0.9), axis.x);
        colour = mix(colour, vec4(0.60, 0.23, 0.20, 0.9), axis.y);
        gl_FragColor = vec4(colour.rgb, colour.a * (1.0 - smoothstep(7.0, 18.0, far)));
      }`,
  }));
  sheet.renderOrder = -1;
  const arrow = new THREE.Shape([new THREE.Vector2(-0.12, 0), new THREE.Vector2(0.12, 0), new THREE.Vector2(0, 0.24)]);
  const forward = new THREE.Mesh(new THREE.ShapeGeometry(arrow), new THREE.MeshBasicMaterial({ color: 0x4f8fb3, side: THREE.DoubleSide }));
  forward.rotation.x = Math.PI / 2;
  forward.position.set(0, 0.001, 3);
  return [sheet, forward];
}

/** Two rings, the axle and a name; seen through the car. */
function wheelMark(wheel: WheelMark, name: string, colour: number): THREE.Group {
  const group = new THREE.Group();
  const points: number[] = [];
  const ring = (x: number) => {
    for (let n = 0; n < 48; n++) for (const at of [n, n + 1]) {
      const angle = (at / 48) * 2 * Math.PI;
      points.push(x, Math.cos(angle) * wheel.radius, Math.sin(angle) * wheel.radius);
    }
  };
  const half = wheel.width / 2;
  ring(-half);
  ring(half);
  points.push(-half - 0.06, 0, 0, half + 0.06, 0, 0, 0, -0.05, 0, 0, 0.05, 0, 0, 0, -0.05, 0, 0, 0.05);
  const lines = new THREE.LineSegments(
    new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(points, 3)),
    new THREE.LineBasicMaterial({ color: colour, depthTest: false }));
  lines.renderOrder = 10;

  const canvas = document.createElement("canvas");
  canvas.width = 96;
  canvas.height = 48;
  const pen = canvas.getContext("2d")!;
  pen.fillStyle = "#f4f4f5";
  pen.beginPath();
  pen.roundRect(4, 4, 88, 40, 8);
  pen.fill();
  pen.fillStyle = "#101112";
  pen.font = '600 28px "GT Beyond Wide", sans-serif';
  pen.textAlign = "center";
  pen.textBaseline = "middle";
  pen.fillText(name, 48, 25);
  const label = new THREE.Sprite(new THREE.SpriteMaterial({ map: new THREE.CanvasTexture(canvas), depthTest: false, sizeAttenuation: false, toneMapped: false }));
  label.scale.set(0.036, 0.018, 1);
  label.position.set(0, wheel.radius + 0.1, 0);
  label.renderOrder = 11;
  group.add(lines, label);
  group.position.set(...wheel.centre);
  return group;
}
