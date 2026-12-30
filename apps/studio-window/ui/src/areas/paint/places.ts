// Where layers lie on a car: their frames, which one is under the pointer, and where new ones go.

import * as THREE from "three";

import type { Layer, Triple } from "../cars/car.js";
import type { Frame } from "../../view3d/view.js";

export type Kind = Exclude<Layer["kind"], "base">;

/** Degrees between two directions from which a layer that is moved lies on another side of the car. */
const ANOTHER_SIDE = 55;
/** Metres; a smaller layer follows the curve of the body, a larger one lies flat over it. */
const LARGE = 1.2;

export const rounded = (values: number[], digits = 4): number[] => values.map((value) => Number(value.toFixed(digits)));

export function frameOf(layer: Layer): Frame {
  const out = new THREE.Vector3(...(layer.direction ?? [0, 1, 0]));
  if (out.lengthSq() === 0) out.set(0, 1, 0);
  return { position: layer.position ?? [0, 0, 0], direction: out.normalize().toArray(), size: layer.size ?? [0.5, 0.5], turn: layer.turn ?? 0 };
}

/** The axes of a layer as Placement in rust/carpaint/src/bake.rs has them: before and after its turn. */
export function axesOf(frame: Frame) {
  const out = new THREE.Vector3(...frame.direction).normalize();
  const right = (Math.abs(out.y) < 0.95 ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(0, 0, -1)).cross(out).normalize();
  const up = out.clone().cross(right).normalize();
  const turn = THREE.MathUtils.degToRad(frame.turn);
  return {
    out, right, up,
    turnedRight: right.clone().multiplyScalar(Math.cos(turn)).addScaledVector(up, Math.sin(turn)),
    turnedUp: up.clone().multiplyScalar(Math.cos(turn)).addScaledVector(right, -Math.sin(turn)),
  };
}

/** Black or white, whichever is seen better on `colour`. */
export function against(colour: string): string {
  const [red, green, blue] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16)) as Triple;
  return 0.3 * red + 0.59 * green + 0.11 * blue > 140 ? "#101214" : "#ffffff";
}

/** The same place on the other side of the car. */
export const mirrored = ([x, y, z]: Triple): Triple => [-x, y, z];

function covers(frame: Frame, point: Triple, normal: Triple): boolean {
  const { out, turnedRight, turnedUp } = axesOf(frame);
  const from = new THREE.Vector3(...point).sub(new THREE.Vector3(...frame.position));
  const depth = Math.min(0.4, Math.max(0.05, ...frame.size));
  return Math.abs(from.dot(turnedRight)) <= frame.size[0] / 2 && Math.abs(from.dot(turnedUp)) <= frame.size[1] / 2
    && Math.abs(from.dot(out)) <= depth && out.dot(new THREE.Vector3(...normal)) > 0;
}

/** The uppermost layer at a place of the car, and whether it is its copy on the other side; `first` is preferred. */
export function layerAt(layers: Layer[], point: Triple, normal: Triple, first = -1): { layer: number; other: boolean } | null {
  const order = [...layers.keys()].reverse();
  if (layers[first]) order.unshift(first);
  for (const at of order) {
    const frame = frameOf(layers[at]!);
    if (covers(frame, point, normal)) return { layer: at, other: false };
    if (layers[at]!.mirror && covers(frame, mirrored(point), mirrored(normal))) return { layer: at, other: true };
  }
  return null;
}

/** `frame`, which was taken at `from`, with the pointer now at `point`. */
export function movedTo(frame: Frame, from: Triple, point: Triple, normal: Triple): Frame {
  const out = new THREE.Vector3(...normal).normalize();
  if (out.lengthSq() === 0) return frame;
  const other = THREE.MathUtils.radToDeg(out.angleTo(new THREE.Vector3(...frame.direction))) > ANOTHER_SIDE;
  if (other) return { ...frame, position: rounded(point) as Triple, direction: rounded(out.toArray()) as Triple };
  const position = frame.position.map((value, axis) => value + point[axis]! - from[axis]!);
  return { ...frame, position: rounded(position) as Triple, direction: Math.max(...frame.size) > LARGE ? frame.direction : rounded(out.toArray()) as Triple };
}

/** Where a new layer lies that no click puts on the car; the Studio finds the middle of the roof for what is left out. */
export const onTop = (kind: Kind, box: THREE.Box3): Partial<ReturnType<typeof newPlace>> =>
  kind === "stripes" && !box.isEmpty() ? newPlace(kind, [0, box.max.y, 0], [0, 1, 0], box) : {};

/** Where a new layer lies after a click on the car, whose box is `box`. Stripes run along the whole car. */
export function newPlace(kind: Kind, point: Triple, normal: Triple, box: THREE.Box3): Pick<Layer, "position" | "direction" | "size" | "turn"> {
  const out = new THREE.Vector3(...normal);
  if (out.lengthSq() < 1e-8) out.set(0, 1, 0);
  out.normalize();
  const plain = { position: rounded(point) as Triple, direction: rounded(out.toArray()) as Triple };
  if (kind !== "stripes" || box.isEmpty()) return plain;
  const length = box.max.z - box.min.z;
  const middle = (box.max.z + box.min.z) / 2;
  // A layer reaches 0.4 m deep: this high it lies on the roof and the bonnet alike.
  if (out.y > 0.7) return { position: rounded([Math.abs(point[0]) < 0.3 ? 0 : point[0], box.max.y - 0.36, middle]) as Triple, direction: [0, 1, 0], size: [0.5, Number((length + 0.04).toFixed(2))] };
  if (Math.abs(out.x) > 0.5) {
    const side = Math.sign(out.x);
    const half = (box.max.x - box.min.x) / 2;
    // Not around the ends of the bumpers: there the edges would fray.
    return { position: rounded([side * (half - 0.2), point[1], middle]) as Triple, direction: [side, 0, 0], size: [0.15, Number((length - 0.5).toFixed(2))], turn: 90 };
  }
  return { ...plain, size: [0.5, 0.5] };
}
