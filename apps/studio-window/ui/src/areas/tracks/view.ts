// A race track in 3D: the model's shapes in the colours of what they are, each shape once however often it stands, and
// over it what the chosen step shows. It draws only when something changed, so a large track stays quick to look at.

import * as THREE from "three";
import { Line2 } from "three/addons/lines/Line2.js";
import { LineGeometry } from "three/addons/lines/LineGeometry.js";
import { LineMaterial } from "three/addons/lines/LineMaterial.js";

import { Hands } from "../../view3d/camera.js";
import { COLOURS, speedColour, type Cross, type Geometry, type Point } from "./geometry.js";

export interface Overlay {
  /** Metre, x, y, z, speed. */
  line?: [number, number, number, number, number][];
  brake?: Point[];
  start?: [Point, Point] | null;
  finish?: [Point, Point] | null;
  walls?: { points: Point[]; closed: boolean }[];
  across?: Cross[];
  grid?: [Point, Point][];
  cameras?: { at: Point; chosen: boolean }[];
  lamps?: { at: Point; chosen: boolean; own: boolean }[];
  faults?: { place: Point; stops: boolean; chosen: boolean }[];
  held?: Point[];
}

/** What lies under the pointer. */
export type Picked = { object: string } | { camera: number } | { lamp: number } | { fault: number } | null;

const UP = new THREE.Vector3(0, 1, 0);

export class TrackView {
  private readonly renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(45, 1, 1, 20000);
  readonly hands: Hands;
  readonly canvas: HTMLCanvasElement;
  private readonly ground = new THREE.Group();
  private readonly over = new THREE.Group();
  private readonly watcher: ResizeObserver;
  private frame = 0;
  private drawn: Geometry | null = null;
  private colours: string[] = [];
  private readonly ray = new THREE.Raycaster();

  onPick: (picked: Picked, point: Point | null) => void = () => {};
  /** The left button's press on the ground: true takes the pointer until it is let go. */
  onDrag: ((what: "down" | "move" | "up", point: Point) => boolean) | null = null;

  constructor(private readonly holder: HTMLElement) {
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    this.canvas = this.renderer.domElement;
    this.canvas.tabIndex = 0;
    holder.append(this.canvas);
    this.scene.background = new THREE.Color(0x1d2226);
    const sun = new THREE.DirectionalLight(0xffffff, 1.6);
    sun.position.set(0.4, 0.8, 0.3);
    this.scene.add(new THREE.HemisphereLight(0xdde8ff, 0x404040, 1.6), sun, this.ground, this.over);
    let dragging = false;
    // Before the hands of the camera, so that a drag of the line does not turn the view.
    this.canvas.addEventListener("pointerdown", (event) => {
      if (event.button !== 0 || !this.onDrag) return;
      const point = this.floor(event);
      if (!point || !this.onDrag("down", point)) return;
      dragging = true;
      event.stopImmediatePropagation();
      this.canvas.setPointerCapture(event.pointerId);
    });
    this.canvas.addEventListener("pointermove", (event) => {
      const point = dragging ? this.floor(event) : null;
      if (point) this.onDrag?.("move", point);
    });
    let pressed: [number, number] | null = null;
    this.canvas.addEventListener("pointerdown", (event) => (pressed = event.button === 0 && !dragging ? [event.clientX, event.clientY] : null));
    this.canvas.addEventListener("pointerup", (event) => {
      if (dragging) {
        dragging = false;
        const point = this.floor(event);
        if (point) this.onDrag?.("up", point);
      } else if (pressed && Math.hypot(event.clientX - pressed[0], event.clientY - pressed[1]) < 4) this.click(event);
      pressed = null;
    });
    this.hands = new Hands(this.camera, this.canvas, () => this.draw(), () => true);
    this.hands.farthest = 8000;
    this.watcher = new ResizeObserver(() => this.resize());
    this.watcher.observe(holder);
  }

  draw(): void {
    this.frame ||= requestAnimationFrame(() => {
      this.frame = 0;
      // Marks keep their size on the screen: a whole track is a thousand times a lamp.
      for (const child of this.over.children) {
        const size = child.userData.size as number | undefined;
        if (size) child.scale.setScalar((size * this.camera.position.distanceTo(child.position)) / 250);
      }
      this.renderer.render(this.scene, this.camera);
    });
  }

  private resize(): void {
    const { clientWidth: width, clientHeight: height } = this.holder;
    if (!width || !height) return;
    this.renderer.setSize(width, height);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.draw();
  }

  /** `means`: of each object name what it is. The shapes are made once; later only their colours change. */
  show(geometry: Geometry | null, means: Map<string, string>): void {
    if (geometry !== this.drawn) {
      this.drawn = geometry;
      this.colours = [];
      for (const mesh of this.ground.children as THREE.InstancedMesh[]) {
        mesh.geometry.dispose();
        mesh.dispose();
      }
      this.ground.clear();
      if (!geometry) return this.draw();
      const material = new THREE.MeshLambertMaterial({ flatShading: true, side: THREE.DoubleSide });
      const stands = geometry.meshes.map(() => [] as number[]);
      geometry.placed.forEach((placed, n) => stands[placed.mesh]!.push(n));
      geometry.meshes.forEach((shape, m) => {
        const own = stands[m]!;
        if (!own.length) return;
        const buffer = new THREE.BufferGeometry();
        buffer.setAttribute("position", new THREE.BufferAttribute(shape.points, 3));
        buffer.setIndex(new THREE.BufferAttribute(shape.triangles, 1));
        const mesh = new THREE.InstancedMesh(buffer, material, own.length);
        const matrix = new THREE.Matrix4();
        own.forEach((n, i) => {
          const [a, b, c, d, e, f, g, h, j, k, l, p] = geometry.placed[n]!.matrix as unknown as number[];
          mesh.setMatrixAt(i, matrix.set(a!, b!, c!, d!, e!, f!, g!, h!, j!, k!, l!, p!, 0, 0, 0, 1));
        });
        mesh.userData.stands = own;
        this.ground.add(mesh);
      });
    }
    if (!geometry) return;
    const now = geometry.objects.map((name) => means.get(name) ?? "scenery");
    if (now.join() === this.colours.join()) return;
    this.colours = now;
    const colour = new THREE.Color();
    for (const mesh of this.ground.children as THREE.InstancedMesh[]) {
      (mesh.userData.stands as number[]).forEach((n, i) => mesh.setColorAt(i, colour.setHex(COLOURS[now[geometry.placed[n]!.object]!] ?? COLOURS.scenery!)));
      mesh.instanceColor!.needsUpdate = true;
    }
    this.draw();
  }

  /** What holds the road and what stands along it: scenery reaches far beyond, a landscape around it all. */
  private track(): THREE.Box3 {
    const box = new THREE.Box3();
    const one = new THREE.Box3();
    const matrix = new THREE.Matrix4();
    const geometry = this.drawn;
    for (const mesh of this.ground.children as THREE.InstancedMesh[]) {
      mesh.geometry.computeBoundingBox();
      (mesh.userData.stands as number[]).forEach((n, i) => {
        if (this.colours[geometry!.placed[n]!.object] === "scenery") return;
        mesh.getMatrixAt(i, matrix);
        box.union(one.copy(mesh.geometry.boundingBox!).applyMatrix4(matrix));
      });
    }
    // Without a road yet, everything.
    return box.isEmpty() ? box.setFromObject(this.ground) : box;
  }

  /** Looks at the whole track from above and a little from the south. */
  home(): void {
    const box = this.track();
    if (!box.isEmpty()) this.hands.fit(box, new THREE.Vector3(0, 0.9, 0.45).normalize());
  }

  flyTo(place: Point, size = 30): void {
    const at = new THREE.Vector3(...place);
    this.hands.fit(new THREE.Box3(at.clone().addScalar(-size), at.clone().addScalar(size)), new THREE.Vector3(0.3, 0.8, 0.5).normalize());
  }

  /** The whole track from the side and above, without marks, as a PNG in base64: the menus' picture when the author
   * gives none. */
  picture(width = 640, height = 360): string | null {
    const box = this.track();
    if (box.isEmpty()) return null;
    const camera = new THREE.PerspectiveCamera(30, width / height, 1, 50000);
    const way = new THREE.Vector3(0.25, 0.6, 0.75).normalize();
    const middle = box.getCenter(new THREE.Vector3());
    // As near as every corner of the box is still in the picture.
    const right = new THREE.Vector3().crossVectors(UP, way).normalize();
    const up = new THREE.Vector3().crossVectors(way, right);
    const tall = Math.tan(THREE.MathUtils.degToRad(camera.fov) / 2);
    let away = 0;
    for (let i = 0; i < 8; i++) {
      const corner = new THREE.Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z).sub(middle);
      away = Math.max(away, corner.dot(way) + Math.max(Math.abs(corner.dot(right)) / (tall * camera.aspect), Math.abs(corner.dot(up)) / tall));
    }
    camera.position.copy(middle).addScaledVector(way, away * 1.05);
    camera.lookAt(middle);
    const size = this.renderer.getSize(new THREE.Vector2());
    const ratio = this.renderer.getPixelRatio();
    this.over.visible = false;
    this.renderer.setPixelRatio(1);
    this.renderer.setSize(width, height, false);
    this.renderer.render(this.scene, camera);
    // Read before the browser shows the frame: after it the canvas is empty.
    const png = this.canvas.toDataURL("image/png");
    this.renderer.setPixelRatio(ratio);
    this.renderer.setSize(size.x, size.y, false);
    this.over.visible = true;
    this.draw();
    return png.slice(png.indexOf(",") + 1);
  }

  /** Stands where a camera of the replays stands and looks where it looks. */
  lookFrom(at: Point, target: Point, fov: number): void {
    this.hands.target.set(...target);
    this.camera.position.set(...at);
    // Degrees across the picture, as the game has them.
    this.camera.fov = THREE.MathUtils.radToDeg(2 * Math.atan(Math.tan(THREE.MathUtils.degToRad(fov) / 2) / this.camera.aspect));
    this.camera.near = 1;
    this.camera.far = 20000;
    this.camera.lookAt(this.hands.target);
    this.camera.updateProjectionMatrix();
    this.draw();
  }

  /** Back from a camera's eye to the usual lens. */
  usualLens(): void {
    this.camera.fov = 45;
    this.camera.updateProjectionMatrix();
    this.draw();
  }

  /** Where the eye is now. */
  eye(): Point {
    return this.camera.position.toArray() as Point;
  }

  overlay(over: Overlay): void {
    for (const child of this.over.children as THREE.Mesh[]) {
      child.geometry.dispose();
      (child.material as THREE.Material).dispose();
    }
    this.over.clear();
    const lifted = (p: Point, up = 0.3) => new THREE.Vector3(p[0], p[1] + up, p[2]);
    const path = (points: THREE.Vector3[], colour: number | number[], closed = false) => {
      if (points.length < 2) return;
      const all = closed ? [...points, points[0]!] : points;
      const geometry = new THREE.BufferGeometry().setFromPoints(all);
      const material = new THREE.LineBasicMaterial({ depthTest: false, transparent: true });
      if (Array.isArray(colour)) {
        const c = new THREE.Color();
        const shades = closed ? [...colour, colour[0]!] : colour;
        geometry.setAttribute("color", new THREE.Float32BufferAttribute(shades.flatMap((one) => c.setHex(one).toArray()), 3));
        material.vertexColors = true;
      } else material.color.setHex(colour);
      const line = new THREE.Line(geometry, material);
      line.renderOrder = 5;
      this.over.add(line);
    };
    const mark = (at: THREE.Vector3, colour: number, size: number, shape: THREE.BufferGeometry, data: object = {}) => {
      const mesh = new THREE.Mesh(shape, new THREE.MeshBasicMaterial({ color: colour, depthTest: false, transparent: true }));
      mesh.position.copy(at);
      mesh.renderOrder = 6;
      mesh.userData = { ...data, size };
      this.over.add(mesh);
    };
    const ball = () => new THREE.SphereGeometry(1, 10, 8);
    const closed = over.across !== undefined && over.across.length > 0 && over.across[0]![0] === 0;
    if (over.across) {
      path(over.across.map((c) => lifted(c[1], 0.15)), 0x9bcbe0, closed);
      path(over.across.map((c) => lifted(c[3], 0.15)), 0x9bcbe0, closed);
      // Arrows along the way, one about every 100 m; none over the racing line, which they would hide.
      for (let i = 2; !over.line && i + 1 < over.across.length; i += 10) {
        const [, , from] = over.across[i]!;
        const [, , to] = over.across[i + 1]!;
        const way = lifted(to, 0).sub(lifted(from, 0)).normalize();
        const arrow = new THREE.ConeGeometry(1, 3, 8);
        arrow.applyQuaternion(new THREE.Quaternion().setFromUnitVectors(UP, way));
        mark(lifted(from, 1), 0xf3f3f3, 1.5, arrow);
      }
    }
    for (const wall of over.walls ?? []) path(wall.points.map((p) => lifted(p, 1)), 0xf08a1d, wall.closed);
    if (over.start) path(over.start.map((p) => lifted(p, 1)), 0xffffff);
    if (over.finish) path(over.finish.map((p) => lifted(p, 1)), 0xffd45a);
    for (const [at] of over.grid ?? []) mark(lifted(at, 1), 0xffffff, 1.4, ball());
    if (over.line?.length) {
      const speeds = over.line.map((p) => p[4]);
      const [least, most] = [Math.min(...speeds), Math.max(...speeds)];
      const all = closed ? [...over.line, over.line[0]!] : over.line;
      const colour = new THREE.Color();
      const geometry = new LineGeometry();
      geometry.setPositions(all.flatMap((p) => lifted([p[1], p[2], p[3]], 0.5).toArray()));
      geometry.setColors(all.flatMap((p) => colour.setHex(speedColour(p[4], least, most)).toArray()));
      // As wide on the screen at any distance: a WebGL line is one pixel.
      const line = new Line2(geometry, new LineMaterial({ linewidth: 4, vertexColors: true, depthTest: false, transparent: true }));
      line.renderOrder = 5;
      this.over.add(line);
    }
    for (const at of over.brake ?? []) mark(lifted(at, 1), 0xff3b30, 1.8, ball());
    for (const at of over.held ?? []) mark(lifted(at, 1), 0x9bcbe0, 2.2, ball());
    over.cameras?.forEach((camera, n) => mark(lifted(camera.at, 0), camera.chosen ? 0xf08a1d : 0x9bcbe0, camera.chosen ? 3.5 : 2.5, new THREE.BoxGeometry(1, 1, 1), { camera: n }));
    over.lamps?.forEach((lamp, n) => mark(lifted(lamp.at, 0), lamp.chosen ? 0xf08a1d : 0xffd45a, lamp.chosen ? 2.5 : 1.8, ball(), lamp.own ? { lamp: n } : {}));
    over.faults?.forEach((fault, n) => mark(lifted(fault.place, 2), fault.stops ? 0xff3b30 : 0xf0c01d, fault.chosen ? 4 : 2.5, new THREE.OctahedronGeometry(1), { fault: n }));
    this.draw();
  }

  private aim(event: PointerEvent): void {
    const box = this.canvas.getBoundingClientRect();
    this.camera.updateMatrixWorld();
    this.ray.setFromCamera(new THREE.Vector2(((event.clientX - box.left) / box.width) * 2 - 1, 1 - ((event.clientY - box.top) / box.height) * 2), this.camera);
  }

  /** The place of the ground under the pointer. */
  private floor(event: PointerEvent): Point | null {
    this.aim(event);
    const hit = this.ray.intersectObjects(this.ground.children, false)[0];
    return hit ? (hit.point.toArray() as Point) : null;
  }

  private click(event: PointerEvent): void {
    this.aim(event);
    const marked = this.ray.intersectObjects(this.over.children.filter((child) => child instanceof THREE.Mesh), false)
      .map((hit) => hit.object.userData as { camera?: number; lamp?: number; fault?: number })
      .find((data) => data.camera !== undefined || data.lamp !== undefined || data.fault !== undefined);
    if (marked) return this.onPick(marked as Picked, null);
    const hit = this.ray.intersectObjects(this.ground.children, false)[0];
    if (!hit || !this.drawn) return this.onPick(null, null);
    const n = (hit.object.userData.stands as number[])[hit.instanceId!]!;
    this.onPick({ object: this.drawn.objects[this.drawn.placed[n]!.object]! }, hit.point.toArray() as Point);
  }

  close(): void {
    cancelAnimationFrame(this.frame);
    this.watcher.disconnect();
    this.show(null, new Map());
    this.overlay({});
    this.renderer.dispose();
    this.canvas.remove();
  }
}
