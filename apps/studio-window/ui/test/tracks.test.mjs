// A track's shapes as the Studio sends them, the line's points, and what the panels say and do.
import assert from "node:assert/strict";
import { test } from "node:test";

import { page } from "./page.mjs";

const { t } = await page("tracks");
const { hold, nearest, parseGeometry, sideAt, speedColour } = await import("../src/areas/tracks/geometry.ts");
const { amount, faultList, faultText, roadPanel, startPanel } = await import("../src/areas/tracks/panels.ts");

/** `GTTG` as `studio-import` writes it: one mesh of a triangle, standing 2 m to the right. */
function shapes(normals) {
  const header = { objects: ["road"], materials: [], meshes: [{ material: null, points: 3, normals, uvs: normals, triangles: 1 }], placed: 1, pictures: [] };
  let text = JSON.stringify(header);
  text += " ".repeat((4 - (text.length % 4)) % 4);
  const extra = normals ? 36 + 24 : 0;
  const bytes = new ArrayBuffer(12 + text.length + 36 + extra + 12 + 56);
  const view = new DataView(bytes);
  new Uint8Array(bytes).set(new TextEncoder().encode("GTTG"));
  view.setUint32(4, 1, true);
  view.setUint32(8, text.length, true);
  new Uint8Array(bytes, 12).set(new TextEncoder().encode(text));
  let at = 12 + text.length;
  new Float32Array(bytes, at, 9).set([0, 0, 0, 1, 0, 0, 0, 0, -1]);
  at += 36 + extra;
  new Uint32Array(bytes, at, 3).set([0, 1, 2]);
  new Float32Array(bytes, at + 20, 12).set([1, 0, 0, 2, 0, 1, 0, 0, 0, 0, 1, 0]);
  return bytes;
}

test("the shapes are read where they lie, with or without what only the build needs", () => {
  for (const normals of [false, true]) {
    const geometry = parseGeometry(shapes(normals));
    assert.deepEqual([geometry.objects, [...geometry.meshes[0].triangles]], [["road"], [0, 1, 2]]);
    assert.equal(geometry.meshes[0].points[3], 1);
    assert.equal(geometry.placed[0].matrix[3], 2);
  }
  assert.throws(() => parseGeometry(new ArrayBuffer(16)));
});

const cross = (at, x) => [at, [x, 0, -5], [x, 0, 0], [x, 0, 5]];

test("a dragged point of the line is held where it is let go, and replaces one beside it", () => {
  const across = [cross(0, 0), cross(10, 10), cross(20, 20)];
  assert.equal(nearest(across, [11, 3, 4]), 1);
  assert.equal(sideAt(across[1], [10, 0, -5]), 0);
  assert.equal(sideAt(across[1], [10, 0, 99]), 1);
  assert.deepEqual(hold([{ at: 100, side: 0.5 }, { at: 12, side: 0 }], 10, 0.25), [{ at: 10, side: 0.25 }, { at: 100, side: 0.5 }]);
  assert.notEqual(speedColour(10, 10, 60), speedColour(60, 10, 60));
});

const checks = (over = {}) => ({
  settings: { name: "Ring", country: "", ground: "tarmac", open: false, reverse: false, turned: false, walls: 3, fixed: [], cameras: [], lamps: [], times: [] },
  objects: [{ name: "asphalt", means: "scenery", said: false, triangles: 2 }],
  faults: [], course: null, start: null, finish: null, walls: [], lamps: [], cost: [], ...over,
});

test("a click on a fault goes to its place, and the object can be said by hand", () => {
  const flown = [];
  const ran = [];
  const ui = { chosen: { fault: -1, camera: -1, lamp: -1, object: "" }, fly: (place) => flown.push(place), redraw() {}, change: async (...what) => void ran.push(what) };
  const faults = [{ kind: "hole", size: 1.5, stops: false, place: [1, 2, 3], text: "?" }, { kind: "course", size: 0, stops: true, place: null, text: "The road ends here." }];
  const list = faultList(ui, checks({ faults }));
  assert.equal(faultText(faults[0]), t("tracks.fault.hole", { size: "1.5" }));
  assert.ok(list.textContent.includes("1.5 m²") && list.textContent.includes("The road ends here."), list.textContent);
  list.querySelector("[data-key='track.fault.0']").click();
  list.querySelector("[data-key='track.fault.1']").click();
  assert.deepEqual(flown, [[1, 2, 3]]);
  assert.equal(ui.chosen.fault, 1);

  const panel = document.createElement("div");
  panel.append(...roadPanel(ui, checks()));
  const select = panel.querySelector("[data-key='track.object.asphalt']");
  select.value = "road";
  select.dispatchEvent(new window.Event("change"));
  assert.deepEqual(ran.at(-1), ["mark_track_object", { object: "asphalt", means: "road" }]);
});

test("the other way, from A to B and the surface are one command each; a circuit alone offers backwards", () => {
  const ran = [];
  const ui = { change: async (...what) => void ran.push(what) };
  const panel = document.createElement("div");
  panel.append(...startPanel(ui, checks()));
  panel.querySelector("[data-key='track.turn']").click();
  assert.deepEqual(ran, [["set_track", { turned: true }]]);
  assert.ok(panel.querySelector("[data-key='track.reverse']"));
  const open = document.createElement("div");
  open.append(...startPanel(ui, checks({ settings: { ...checks().settings, open: true } })));
  assert.equal(open.querySelector("[data-key='track.reverse']"), null);
  assert.equal(amount("card_bytes", 3 * 1048576), "3 MB");
});
