// How the materials of a car look in the view.
import assert from "node:assert/strict";
import { test } from "node:test";
import { Color, MeshPhysicalMaterial } from "three";

import { finish, Model } from "../src/view3d/model.ts";

test("the paint of a game's car has no clear coat, as in the game", () => {
  const paint = (userData) => Object.assign(new MeshPhysicalMaterial(), { userData });
  const own = paint({}), game = paint({ light: { sharpness: 2 } });
  for (const made of [own, game]) finish(made, { kind: "paint" }, { name: "Blue", colour: "#1c3f94", metallic: 0, pearl: 0 });
  assert.deepEqual([own.clearcoat, game.clearcoat, game.roughness, game.metalness], [1, 0, 0.5, 0]);
});

test("the lamps of the game are off, an author's own lamp glows as in the game", () => {
  const lamp = (userData) => Object.assign(new MeshPhysicalMaterial(), { emissive: new Color(1, 0.5, 0), userData });
  const own = lamp({}), game = lamp({ kind: "light", light: { own: 1 } });
  for (const made of [own, game]) finish(made, { kind: "light" }, undefined);
  assert.deepEqual([own.emissive.toArray(), game.emissive.toArray()], [[1, 0.5, 0], [0, 0, 0]]);
  // What the author says goes for both.
  finish(game, { kind: "light", glow: 2 }, undefined);
  assert.equal(game.emissiveIntensity, 2);
  assert.notDeepEqual(game.emissive.toArray(), [0, 0, 0]);
});

/** A GLB of one triangle whose material is `material`. */
function triangle(material) {
  const pad = (bytes, with_) => Buffer.concat([bytes, Buffer.alloc((4 - (bytes.length % 4)) % 4, with_)]);
  const bin = Buffer.from(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]).buffer);
  const json = pad(Buffer.from(JSON.stringify({
    asset: { version: "2.0" }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0, name: "Body" }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, material: 0 }] }], materials: [material],
    accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: "VEC3", min: [0, 0, 0], max: [1, 1, 0] }],
    bufferViews: [{ buffer: 0, byteLength: bin.length }], buffers: [{ byteLength: bin.length }],
  })), " ");
  const head = Buffer.alloc(12), first = Buffer.alloc(8), second = Buffer.alloc(8);
  head.write("glTF"), head.writeUInt32LE(2, 4), head.writeUInt32LE(28 + json.length + bin.length, 8);
  first.writeUInt32LE(json.length), first.write("JSON", 4);
  second.writeUInt32LE(bin.length), second.write("BIN\0", 4);
  const all = Buffer.concat([head, first, json, second, bin]);
  return all.buffer.slice(all.byteOffset, all.byteOffset + all.length);
}

test("the colours of a loaded car are those of the pictures of it, also once it is dressed", async () => {
  const model = await Model.load(triangle({ name: "Paint", pbrMetallicRoughness: { baseColorFactor: [1, 0, 0, 1] } }));
  const shown = () => {
    let material;
    model.root.traverse((object) => (material ??= object.material));
    return material.toneMapped;
  };
  assert.equal(shown(), false);
  model.dress({ fit: { scale: 1, turn: [0, 0, 0], move: [0, 0, 0] }, parts: {}, materials: { Paint: { kind: "paint" } }, colours: [{ name: "Blue", colour: "#1c3f94", metallic: 0, pearl: 0 }] }, 0);
  assert.equal(shown(), false);
});
