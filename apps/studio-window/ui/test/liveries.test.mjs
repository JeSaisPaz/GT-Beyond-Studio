// The panel of a livery, and its layers put on the car without a mouse.
import assert from "node:assert/strict";
import { test } from "node:test";
import { Box3, Vector3 } from "three";

import { page, settle } from "./page.mjs";

const { window, t } = await page("cars", "paint", "liveries");
const { broken, changedNote } = await import("../src/areas/liveries/liveries.ts");
const { modOf, paintNotes } = await import("../src/areas/liveries/notes.ts");
const { layerTools } = await import("../src/areas/paint/tools.ts");

test("trim and stickers are named over one colour, for the cars they are true of", () => {
  const notes = (own, over) => paintNotes(own, over).map((key) => t(key));
  const trim = "The game sells this car in one colour, so trim may be painted too.";
  const stickers = "Numbers and sponsors of the game stay. Cover them with your own layers.";
  assert.ok(notes(false, { what: "trim" }).includes(trim));
  assert.ok(notes(false, { what: "stickers" }).includes(stickers));
  assert.deepEqual(notes(false, null), [t("liveries.oneColourNote")]);
  for (const what of ["trim", "stickers"]) assert.deepEqual(notes(true, { what }), [t("liveries.ownNote")]);
});

test("a car of another mod is known by its id, and one that mod changed can be kept", () => {
  assert.deepEqual([modOf("fox-pack:fox"), modOf("integra_r_98")], ["fox-pack", null]);
  assert.ok(paintNotes(false, { what: "pictures" }).map((key) => t(key)).includes("What the car’s author painted goes under this colour."));
  let kept = 0;
  const note = document.createElement("div");
  note.append(...changedNote("Fox pack", () => kept++));
  assert.ok(note.textContent.includes("“Fox pack” has changed this car"), note.textContent);
  note.querySelector("button").click();
  assert.equal(kept, 1);
});

test("the last livery for a mod's cars asks whether the mod is still needed", async () => {
  const ran = [];
  let answer = { still_needs: { mod: "fox-pack", name: "Fox pack", others: ["hud"] } };
  const app = { run: async () => answer, set: async (...what) => void ran.push(what) };
  const press = async (key) => {
    const panel = broken(app, { id: "night", livery: null, problems: [] });
    panel.querySelector("button").click();
    await settle();
    const dialog = document.querySelector("dialog.still-needs");
    if (key) assert.ok(dialog.textContent.includes("Your mod still needs “Fox pack”"), dialog.textContent);
    dialog?.querySelector(`[data-key="${key}"]`).click();
    return Boolean(dialog);
  };
  await press("livery.need-still");
  assert.deepEqual([ran, document.querySelector("dialog")], [[], null]);
  await press("livery.need-no-more");
  assert.deepEqual([ran, document.querySelector("dialog")], [[["mod.toml", ["depends"], ["hud"]]], null]);
  answer = {};
  assert.equal(await press(null), false, "nothing to ask");
});

test("a livery with a mistake in its file says which and can be removed", () => {
  const ran = [];
  const app = { run: async (...what) => void ran.push(what) };
  const panel = broken(app, { id: "night_425f0c", livery: null, problems: [{ code: "E_LIVERY", message: "Line 5 is wrong." }] });
  assert.ok(panel.textContent.includes("liveries/night_425f0c.toml") && panel.textContent.includes("Line 5 is wrong."));
  panel.querySelector("button").click();
  assert.deepEqual(ran, [["remove_livery", { livery: "night_425f0c" }]]);
});

/** The tools over a livery of one car, and its properties as the area shows them. */
function editor() {
  const layers = [];
  const ran = [];
  const panel = document.createElement("div");
  document.body.replaceChildren(panel);
  const app = {
    refresh() {}, say() {}, problems() {},
    ask: async () => ({ ok: true, value: { problems: [] }, problems: [] }),
    run: async (name, fields) => {
      ran.push([name, fields]);
      const { livery, ...layer } = fields;
      layers.push(layer);
      return { layer: layers.length - 1 };
    },
  };
  const model = { box: () => new Box3(new Vector3(-1, 0, -2), new Vector3(1, 1.3, 2)) };
  const canvas = document.createElement("canvas");
  document.body.append(canvas);
  Object.defineProperty(canvas, "offsetParent", { value: document.body });
  const view = { canvas, frameOf() {}, draw() {}, home() {} };
  const subject = () => ({
    name: { livery: "night" }, file: "liveries/night.toml", list: ["layer"], layers, pictures: [], types: ["png"], colour: 0, model,
    car: { materials: { Paint: { kind: "paint" } }, colours: [{ name: "Night", colour: "#102040" }] },
  });
  const update = () => panel.replaceChildren(...tools.panel({ name: "Paint", colour: "#102040" }));
  const tools = layerTools(app, view, { subject, update, bring: async () => null });
  update();
  const press = async (id, byKey) => {
    tools.buttons().find((one) => one.id === id).run({ detail: byKey ? 0 : 1 });
    await settle();
  };
  return { ran, tools, press, on: (id) => tools.buttons().find((one) => one.id === id).on };
}

test("a tool pressed with a key puts the layer on top of the car and goes on with its fields", async () => {
  const at = editor();
  await at.press("text", true);
  assert.equal(at.ran.length, 1);
  const [name, fields] = at.ran[0];
  assert.deepEqual([name, fields.livery, fields.kind], ["add_layer", "night", "text"]);
  assert.equal(document.activeElement.dataset.key, "layer.0.text");
  await at.press("stripes", true);
  assert.ok(document.activeElement.dataset.key.startsWith("layer.1."), document.activeElement.dataset.key);
  assert.ok(!at.on("stripes"));
  at.tools.close();
});

test("a tool pressed with the mouse waits for the car, and Escape gives it up", async () => {
  const at = editor();
  await at.press("shape", false);
  assert.ok(at.on("shape") && at.ran.length === 0);
  document.dispatchEvent(new window.KeyboardEvent("keydown", { key: "a" }));
  assert.ok(at.on("shape"));
  document.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Escape" }));
  assert.ok(!at.on("shape") && at.ran.length === 0);
  at.tools.close();
});
