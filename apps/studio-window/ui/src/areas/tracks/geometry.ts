// What the Studio's `track_view` sends and what is reckoned from a course: no page and no 3D here.

export type Point = [number, number, number];
/** A metre of the course, and the road's left edge, middle and right edge there. */
export type Cross = [number, Point, Point, Point];

export interface Shape {
  material: number | null;
  points: Float32Array;
  triangles: Uint32Array;
}

export interface Placing {
  object: number;
  mesh: number;
  /** Three rows of four: a point p of the mesh lies at `rows * (p, 1)`. */
  matrix: Float32Array;
}

export interface Geometry {
  objects: string[];
  materials: { name: string; colour: [number, number, number] }[];
  meshes: Shape[];
  placed: Placing[];
}

/** `GTTG` of `studio-import`'s track.rs, without pictures; views into `buffer`, nothing is copied. */
export function parseGeometry(buffer: ArrayBuffer): Geometry {
  const words = new DataView(buffer);
  if (buffer.byteLength < 12 || words.getUint32(0, true) !== 0x47545447 || words.getUint32(4, true) !== 1) throw new Error("not a track's shapes");
  const length = words.getUint32(8, true);
  const header = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 12, length))) as {
    objects: string[]; materials: Geometry["materials"]; placed: number;
    meshes: { material: number | null; points: number; normals: boolean; uvs: boolean; triangles: number }[];
  };
  let at = 12 + length;
  const meshes = header.meshes.map((sizes) => {
    const points = new Float32Array(buffer, at, 3 * sizes.points);
    at += 12 * sizes.points * (sizes.normals ? 2 : 1) + (sizes.uvs ? 8 * sizes.points : 0);
    const triangles = new Uint32Array(buffer, at, 3 * sizes.triangles);
    at += 12 * sizes.triangles;
    return { material: sizes.material, points, triangles };
  });
  const placed = Array.from({ length: header.placed }, (_, n) => {
    const start = at + 56 * n;
    return { object: words.getUint32(start, true), mesh: words.getUint32(start + 4, true), matrix: new Float32Array(buffer, start + 8, 12) };
  });
  return { objects: header.objects, materials: header.materials, meshes, placed };
}

/** What a wheel finds there, as colours of the view. */
export const COLOURS: Record<string, number> = {
  road: 0x74787e, road_dirt: 0xa9825a, road_snow: 0xdfe8ee, kerb: 0xd0544c, grass: 0x6f9a4f, gravel: 0xc7b58a, pit: 0x8a7fb0,
  wall: 0xb9bdc2, start: 0xf3f3f3, finish: 0xf3f3f3, lamp: 0xffd45a, scenery: 0x5d6b73,
};

/** Speed as colour: slow is red, fast is green. */
export function speedColour(speed: number, least: number, most: number): number {
  const share = most > least ? Math.min(1, Math.max(0, (speed - least) / (most - least))) : 1;
  const red = Math.round(share < 0.5 ? 230 : 230 * 2 * (1 - share));
  const green = Math.round(share < 0.5 ? 200 * 2 * share + 40 : 220);
  return (red << 16) | (green << 8) | 60;
}

const flat = (a: Point, b: Point): number => Math.hypot(a[0] - b[0], a[2] - b[2]);

/** The place of the course nearest to `p`, seen from above. */
export function nearest(across: Cross[], p: Point): number {
  let best = 0;
  for (let i = 1; i < across.length; i++) if (flat(across[i]![2], p) < flat(across[best]![2], p)) best = i;
  return best;
}

/** How far across the road `p` lies at `cross`: 0 the left edge, 1 the right. */
export function sideAt(cross: Cross, p: Point): number {
  const [, left, , right] = cross;
  const x = right[0] - left[0];
  const z = right[2] - left[2];
  const long = x * x + z * z;
  if (long === 0) return 0.5;
  return Math.min(1, Math.max(0, ((p[0] - left[0]) * x + (p[2] - left[2]) * z) / long));
}

/** `fixed` with the point at `at` put at `side`; one held within 5 m of it is replaced. */
export function hold(fixed: { at: number; side: number }[], at: number, side: number): { at: number; side: number }[] {
  return [...fixed.filter((point) => Math.abs(point.at - at) > 5), { at, side: Math.round(side * 1000) / 1000 }].sort((a, b) => a.at - b.at);
}
