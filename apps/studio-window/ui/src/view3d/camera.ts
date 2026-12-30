// The camera's hands, as in Fusion 360: the middle button moves the view, with Shift it turns it, the wheel comes nearer
// to what is under the pointer. The right button turns too, and so does the left one on empty ground.

import * as THREE from "three";

const HOME = new THREE.Vector3(-0.62, 0.38, 0.75).normalize(); // from the front left, a little above
const TURN = 0.0055;
const TIME = 260;

export class Hands {
  /** What the camera looks at and turns around. */
  readonly target = new THREE.Vector3(0, 0.5, 0);
  private flight = 0;
  /** How far the wheel takes the eye: a car needs less than a race track. */
  farthest = 200;
  /** The user turned the view by hand. */
  onTurn: () => void = () => {};

  constructor(readonly camera: THREE.PerspectiveCamera, private readonly element: HTMLElement, private readonly changed: () => void,
    /** Whether nothing that a click would take lies under the pointer. */
    private readonly empty: (event: PointerEvent) => boolean) {
    let button = -1;
    let turning = false;
    element.addEventListener("pointerdown", (event) => {
      if (event.button !== 1 && event.button !== 2 && !(event.button === 0 && this.empty(event))) return;
      event.preventDefault();
      button = event.button;
      turning = event.button !== 1 || event.shiftKey;
      element.setPointerCapture(event.pointerId);
    });
    element.addEventListener("pointermove", (event) => {
      if (button < 0) return;
      cancelAnimationFrame(this.flight);
      if (turning) this.onTurn();
      if (turning) this.turn(-event.movementX * TURN, -event.movementY * TURN);
      else this.pan(event.movementX, event.movementY);
    });
    const release = (event: PointerEvent) => {
      if (event.button === button || event.type === "pointercancel") button = -1;
    };
    element.addEventListener("pointerup", release);
    element.addEventListener("pointercancel", release);
    element.addEventListener("contextmenu", (event) => event.preventDefault());
    element.addEventListener("wheel", (event) => {
      event.preventDefault();
      // A wheel's step in lines or pixels, a trackpad's in small pixels.
      const steps = event.deltaMode === 0 ? event.deltaY / 100 : event.deltaY / 3;
      this.zoom(Math.pow(1.15, THREE.MathUtils.clamp(steps, -4, 4)), event);
    }, { passive: false });
    this.look(HOME, 6);
  }

  private look(direction: THREE.Vector3, distance: number): void {
    this.camera.position.copy(this.target).addScaledVector(direction, distance);
    this.camera.lookAt(this.target);
    this.fitDepth(distance);
    this.changed();
  }

  /** Looks straight ahead from the driver's eyes. */
  from(eye: number[]): void {
    cancelAnimationFrame(this.flight);
    this.target.fromArray(eye).z += 0.6;
    this.look(new THREE.Vector3(0, 0, -1), 0.6);
  }

  /** Near and far planes that suit the distance: a small part and a whole truck both keep their depth. */
  private fitDepth(distance: number): void {
    this.camera.near = Math.max(distance / 200, 0.002);
    this.camera.far = distance * 40 + 60;
    this.camera.updateProjectionMatrix();
  }

  turn(sideways: number, up: number): void {
    const away = this.camera.position.clone().sub(this.target);
    const at = new THREE.Spherical().setFromVector3(away);
    at.theta += sideways;
    at.phi = THREE.MathUtils.clamp(at.phi + up, 0.01, Math.PI - 0.01);
    this.look(new THREE.Vector3().setFromSpherical(at).normalize(), at.radius);
  }

  pan(x: number, y: number): void {
    const distance = this.camera.position.distanceTo(this.target);
    const metres = (2 * distance * Math.tan(THREE.MathUtils.degToRad(this.camera.fov / 2))) / this.element.clientHeight;
    const right = new THREE.Vector3().setFromMatrixColumn(this.camera.matrix, 0).multiplyScalar(-x * metres);
    const up = new THREE.Vector3().setFromMatrixColumn(this.camera.matrix, 1).multiplyScalar(y * metres);
    this.target.add(right).add(up);
    this.camera.position.add(right).add(up);
    this.changed();
  }

  /** Nearer (`by` under 1) or further, towards the point under `at`. */
  zoom(by: number, at?: MouseEvent): void {
    cancelAnimationFrame(this.flight);
    const away = this.camera.position.clone().sub(this.target);
    const distance = away.length();
    const next = THREE.MathUtils.clamp(distance * by, 0.05, this.farthest);
    if (at) {
      const box = this.element.getBoundingClientRect();
      const point = new THREE.Vector3(((at.clientX - box.left) / box.width) * 2 - 1, 1 - ((at.clientY - box.top) / box.height) * 2, 0.5).unproject(this.camera);
      const ray = point.sub(this.camera.position).normalize();
      const facing = away.clone().normalize().negate();
      const hit = this.camera.position.clone().addScaledVector(ray, distance / Math.max(ray.dot(facing), 0.1));
      this.target.lerp(hit, 1 - next / distance);
    }
    this.look(away.normalize(), next);
  }

  /** Flies to where `box` fills the view, looking along `direction` or as now. */
  fit(box: THREE.Box3, direction?: THREE.Vector3): void {
    const ball = box.getBoundingSphere(new THREE.Sphere());
    const half = THREE.MathUtils.degToRad(this.camera.fov / 2);
    const narrow = Math.min(half, Math.atan(Math.tan(half) * this.camera.aspect));
    const distance = Math.max((ball.radius || 1) / Math.sin(narrow), 0.1) * 0.94;
    this.fly(ball.center, direction ?? this.camera.position.clone().sub(this.target).normalize(), distance);
  }

  home(box: THREE.Box3): void {
    this.fit(box, HOME);
  }

  face(direction: THREE.Vector3): void {
    this.fly(this.target.clone(), direction, this.camera.position.distanceTo(this.target));
  }

  private fly(target: THREE.Vector3, direction: THREE.Vector3, distance: number): void {
    cancelAnimationFrame(this.flight);
    const from = new THREE.Spherical().setFromVector3(this.camera.position.clone().sub(this.target));
    const to = new THREE.Spherical().setFromVector3(direction.clone().multiplyScalar(distance));
    to.phi = THREE.MathUtils.clamp(to.phi, 0.01, Math.PI - 0.01);
    // From straight above any side is as good: keep the one there was.
    if (Math.abs(direction.y) > 0.999) to.theta = Math.round(from.theta / (Math.PI / 2)) * (Math.PI / 2);
    to.theta = from.theta + THREE.MathUtils.euclideanModulo(to.theta - from.theta + Math.PI, 2 * Math.PI) - Math.PI;
    const start = this.target.clone();
    const began = performance.now();
    const time = matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : TIME;
    const step = (now: number) => {
      const part = time === 0 ? 1 : THREE.MathUtils.smoothstep((now - began) / time, 0, 1);
      const at = new THREE.Spherical(
        THREE.MathUtils.lerp(from.radius, to.radius, part), THREE.MathUtils.lerp(from.phi, to.phi, part), THREE.MathUtils.lerp(from.theta, to.theta, part));
      this.target.lerpVectors(start, target, part);
      this.look(new THREE.Vector3().setFromSpherical(at).normalize(), at.radius);
      if (part < 1) this.flight = requestAnimationFrame(step);
    };
    step(began);
  }
}
