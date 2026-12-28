// The cube in the corner: it shows how the car stands, and a click on a side looks at the car from there.

import * as THREE from "three";

const SIZE = 104;
/** Sides in three's order of a box's faces: +x is the car's left. */
const SIDES = ["left", "right", "top", "bottom", "front", "back"] as const;
export type Side = (typeof SIDES)[number];

const DIRECTIONS: Record<Side, THREE.Vector3> = {
  left: new THREE.Vector3(1, 0, 0), right: new THREE.Vector3(-1, 0, 0), top: new THREE.Vector3(0, 1, 0),
  bottom: new THREE.Vector3(0, -1, 0), front: new THREE.Vector3(0, 0, 1), back: new THREE.Vector3(0, 0, -1),
};

export class Cube {
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(28, 1, 0.1, 20);
  private readonly box: THREE.Mesh<THREE.BoxGeometry, THREE.MeshBasicMaterial[]>;

  constructor() {
    this.box = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), SIDES.map(() => new THREE.MeshBasicMaterial()));
    this.box.add(new THREE.LineSegments(new THREE.EdgesGeometry(this.box.geometry), new THREE.LineBasicMaterial({ color: 0x0a0b0c })));
    this.scene.add(this.box);
  }

  /** Writes the names of the sides, in the user's language. */
  name(names: (side: Side) => string): void {
    SIDES.forEach((side, n) => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 128;
      const pen = canvas.getContext("2d")!;
      const shade = pen.createLinearGradient(0, 0, 0, 128);
      shade.addColorStop(0, "#6a6e72");
      shade.addColorStop(1, "#4b4e52");
      pen.fillStyle = shade;
      pen.fillRect(0, 0, 128, 128);
      pen.fillStyle = "#eceded";
      pen.textAlign = "center";
      pen.textBaseline = "middle";
      const text = names(side);
      let size = 34;
      do pen.font = `${size}px "GT Beyond Wide", "Noto SC", sans-serif`;
      while (pen.measureText(text).width > 112 && --size > 12);
      pen.fillText(text, 64, 66);
      const picture = new THREE.CanvasTexture(canvas);
      picture.colorSpace = THREE.SRGBColorSpace;
      picture.anisotropy = 4;
      this.box.material[n]!.map?.dispose();
      this.box.material[n]!.map = picture;
      this.box.material[n]!.needsUpdate = true;
    });
  }

  draw(renderer: THREE.WebGLRenderer, main: THREE.Camera): void {
    this.camera.quaternion.copy(main.quaternion);
    this.camera.position.set(0, 0, 3.7).applyQuaternion(main.quaternion);
    const size = renderer.getSize(new THREE.Vector2());
    renderer.autoClear = false;
    renderer.clearDepth();
    renderer.setScissorTest(true);
    renderer.setScissor(size.x - SIZE - 12, size.y - SIZE - 12, SIZE, SIZE);
    renderer.setViewport(size.x - SIZE - 12, size.y - SIZE - 12, SIZE, SIZE);
    renderer.render(this.scene, this.camera);
    renderer.setScissorTest(false);
    renderer.setViewport(0, 0, size.x, size.y);
    renderer.autoClear = true;
  }

  /** The direction to look from when `x`, `y` (pixels of the view, `width` wide) lies on the cube. */
  at(x: number, y: number, width: number): THREE.Vector3 | null {
    const inside = new THREE.Vector2(((x - (width - SIZE - 12)) / SIZE) * 2 - 1, 1 - ((y - 12) / SIZE) * 2);
    if (Math.abs(inside.x) > 1 || Math.abs(inside.y) > 1) return null;
    const ray = new THREE.Raycaster();
    this.camera.updateMatrixWorld();
    ray.setFromCamera(inside, this.camera);
    const hit = ray.intersectObject(this.box, false)[0];
    if (!hit) return null;
    // A corner or an edge looks from there; the middle of a side from the side.
    const at = hit.point.clone();
    const pick = (value: number) => (Math.abs(value) > 0.32 ? Math.sign(value) : 0);
    return new THREE.Vector3(pick(at.x), pick(at.y), pick(at.z)).normalize();
  }
}

export const direction = (side: Side): THREE.Vector3 => DIRECTIONS[side];
