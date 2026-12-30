// Where layers lie on a car, and which one a click means. The car is 2 m wide, 1.3 m high and 4 m long.
import assert from "node:assert/strict";
import { test } from "node:test";
import { Box3, Vector3 } from "three";

import { against, layerAt, movedTo, frameOf, newPlace, onTop } from "../src/areas/paint/places.ts";

const box = new Box3(new Vector3(-1, 0, -2), new Vector3(1, 1.3, 2));
const UP = [0, 1, 0];
const LEFT = [1, 0, 0];

test("a click chooses the uppermost layer there, on either side of the car", () => {
  const layers = [
    { kind: "stripes", position: [0, 1, 0], direction: UP, size: [2, 4] },
    { kind: "shape", position: [0, 1.3, 0], direction: UP, size: [0.4, 0.4] },
    { kind: "text", position: [1, 0.6, 0.5], direction: LEFT, size: [1, 0.2], mirror: true },
  ];
  assert.deepEqual(layerAt(layers, [0.1, 1.3, 0.1], UP), { layer: 1, other: false });
  assert.deepEqual(layerAt(layers, [0.1, 1.3, 0.1], UP, 0), { layer: 0, other: false });
  assert.deepEqual(layerAt(layers, [0.5, 1.3, 1.5], UP), { layer: 0, other: false });
  assert.deepEqual(layerAt(layers, [1, 0.6, 0.9], LEFT), { layer: 2, other: false });
  assert.deepEqual(layerAt(layers, [-1, 0.6, 0.9], [-1, 0, 0]), { layer: 2, other: true });
  // Beside it, and under the car.
  assert.equal(layerAt(layers, [1, 0.75, 0.5], LEFT), null);
  assert.equal(layerAt([layers[1]], [0, 1.2, 0], [0, -1, 0]), null);
  // A quarter turn: high and narrow.
  assert.deepEqual(layerAt([{ ...layers[2], turn: 90 }], [1, 1, 0.5], LEFT), { layer: 0, other: false });
});

test("a layer moves with the pointer and turns to another side of the car", () => {
  const large = frameOf({ kind: "stripes", position: [0, 1, 0], direction: UP, size: [0.5, 4] });
  const moved = movedTo(large, [0, 1.3, 1.5], [0.2, 1.28, 1.6], [0, 0.9, 0.4]);
  assert.deepEqual([moved.position, moved.direction], [[0.2, 0.98, 0.1], UP]);
  const small = frameOf({ kind: "shape", position: [0, 1.3, 0], direction: UP, size: [0.4, 0.4] });
  assert.deepEqual(movedTo(small, [0, 1.3, 0], [0, 1.2, 0.5], [0, 0.8, 0.6]).direction, [0, 0.8, 0.6]);
  const side = movedTo(small, [0.1, 1.3, 0], [1, 0.6, 0.3], LEFT);
  assert.deepEqual([side.position, side.direction], [[1, 0.6, 0.3], LEFT]);
});

test("a new layer is seen on what lies under it", () => {
  assert.deepEqual(["#ffffff", "#f0c828", "#1c3f94", "#101214"].map(against), ["#101214", "#101214", "#ffffff", "#ffffff"]);
});

test("new stripes run along the car, over roof and bonnet or along the side", () => {
  const over = newPlace("stripes", [0.1, 0.9, 1.5], [0, 0.95, 0.3], box);
  assert.deepEqual([over.direction, over.size, over.position[0], over.position[2]], [UP, [0.5, 4.04], 0, 0]);
  // From the roof down to a bonnet: 0.4 m each way.
  assert.ok(over.position[1] + 0.4 >= 1.3 && over.position[1] - 0.4 < 0.6);
  const side = newPlace("stripes", [-0.98, 0.5, 1], [-0.99, 0.1, 0], box);
  assert.deepEqual([side.direction, side.turn, side.position, side.size], [[-1, 0, 0], 90, [-0.8, 0.5, 0], [0.15, 3.5]]);
  assert.deepEqual(newPlace("text", [1, 0.5, 0], [2, 0, 0], box), { position: [1, 0.5, 0], direction: LEFT });
});

test("a layer added without a click lies on top of the car", () => {
  assert.deepEqual(onTop("stripes", box), newPlace("stripes", [0, 1.3, 0], UP, box));
  // The Studio finds the middle of the roof for the others.
  assert.deepEqual(onTop("text", box), {});
});
