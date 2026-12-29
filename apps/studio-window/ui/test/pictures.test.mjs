// "Find in the game" of the Pictures page in a document of its own, against a stand-in for the Studio's commands.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { afterEach, test } from "node:test";
import { Window } from "happy-dom";

// The sources import each other as the compiled page does, by `.js`.
register(`data:text/javascript,export async function resolve(name, context, next) {
  if (name.startsWith(".") && name.endsWith(".js")) {
    try { return await next(name.slice(0, -3) + ".ts", context); } catch {}
  }
  return next(name, context);
}`);

const window = new Window();
for (const name of ["document", "HTMLElement", "HTMLInputElement", "HTMLTextAreaElement", "Event", "CSS", "ResizeObserver", "requestAnimationFrame", "cancelAnimationFrame"]) {
  globalThis[name] = window[name];
}
globalThis.window = window;
const src = new URL("../src/", import.meta.url);
globalThis.fetch = async (path) => ({ json: async () => JSON.parse(readFileSync(new URL(`.${path}`, src), "utf8")) });
const { setLanguage, t } = await import("../src/i18n.ts");
await setLanguage("en", ["texts", "areas/pictures/texts"]);
const { pictures } = await import("../src/areas/pictures/pictures.ts");

const PAINT = { name: "p-0123456789abcdef-00ff03", palette: "p-0123456789abcdef-00ff03-64x64", key: "64x64-0123456789abcdef", width: 64, height: 64 };
const ROAD = { name: "8x8-0123456789abcdef", key: "8x8-0123456789abcdef", width: 8, height: 8 };
const LETTER = { why: "text", key: "32x32-0123456789abcdef", width: 32, height: 32 };
const row = (one) => ({ key: one.key, name: one.key, palette_key: one.palette ?? null, width: one.width, height: one.height, replaced: false });

let close;
afterEach(() => close()); // its timer would keep a failed run going

async function until(done) {
  for (let n = 0; n < 200 && !done(); n++) await new Promise((next) => setTimeout(next, 25));
}

/** The open page; `find` is what `find_picture` says, `listed` the game's pictures for a search. `ran` is every command that changes something or looks in the game. */
async function open(find, listed = () => [ROAD, PAINT]) {
  const ran = [];
  let selected = null;
  const reply = (value) => ({ ok: true, value, problems: [] });
  const app = {
    project: { revision: "1", files: [] },
    selected: () => selected,
    select: (_, id) => { selected = id; area.update(); },
    run: async (name, fields) => { ran.push([name, fields]); return {}; },
    ask: async (name, fields) => {
      if (name === "picture_list") return reply({ entries: [] });
      if (name === "game_pictures") return reply(listed(fields?.search ?? "").map(row));
      if (!name.startsWith("find_picture")) return reply([]);
      ran.push([name]);
      return name === "find_picture" ? find() : reply("");
    },
    choose: async () => "/my.png",
    say() {},
    refresh() {},
  };
  const holder = document.createElement("div");
  const panel = document.createElement("div");
  document.body.replaceChildren(holder, panel);
  const area = pictures.open(app, holder, panel);
  close = () => area.close();
  area.update();
  const settle = async () => { for (let n = 0; n < 20; n++) await new Promise((done) => setTimeout(done, 0)); };
  await settle();
  const search = async () => { area.tools().find((tool) => tool.id === "find").run(); await settle(); };
  const press = async (label) => {
    [...document.querySelectorAll("button")].find((one) => one.textContent.includes(label)).click();
    await settle();
  };
  return { ran, panel, search, press, settle, selected: () => selected, said: () => document.querySelector("dialog p")?.textContent };
}

test("a click in the game chooses the topmost picture that can be replaced, under the game's name for it", async () => {
  const at = await open(async () => ({ ok: true, value: [LETTER, PAINT, ROAD], problems: [] }));
  await at.search();
  assert.equal(at.selected(), `game/${PAINT.key}`);
  assert.equal(document.querySelector("dialog"), null);
  assert.ok(at.panel.textContent.includes(t("pictures.found.text")), "why the letter above it cannot be");
  await at.press(t("pictures.replaceChoose"));
  assert.deepEqual(at.ran.at(-1), ["game_picture_replace", { key: PAINT.name, source: "/my.png", fit: "crop" }]);
  await at.press(ROAD.name);
  assert.equal(at.selected(), `game/${ROAD.key}`, "one that lies under it");
});

test("what cannot be replaced is said, and nothing is chosen", async () => {
  const at = await open(async () => ({ ok: true, value: [LETTER], problems: [] }));
  await at.search();
  assert.equal(at.selected(), null);
  assert.equal(at.said(), t("pictures.found.text"));
  await at.press(t("cancel"));
  assert.deepEqual(at.ran, [["find_picture"]], "the search had ended by itself");
});

test("a picture that is not in the list yet is waited for, not taken for another one with its palette", async () => {
  const sign = { ...PAINT, name: "64x64-bbbbbbbbbbbbbbbb", key: "64x64-bbbbbbbbbbbbbbbb" };
  let asked = 0;
  const at = await open(async () => { asked = 0; return { ok: true, value: [sign], problems: [] }; }, () => (++asked < 2 ? [PAINT] : [PAINT, sign]));
  await at.search();
  await until(() => at.selected());
  assert.equal(at.selected(), `game/${sign.key}`);
  await at.press(t("pictures.replaceChoose"));
  assert.equal(at.ran.at(-1)[1].key, sign.name);
});

test("one that never comes is said, and the list is drawn without the search", async () => {
  const at = await open(async () => ({ ok: true, value: [{ ...ROAD, name: "8x8-cccccccccccccccc", key: "8x8-cccccccccccccccc" }], problems: [] }),
    (search) => (search ? [ROAD] : [ROAD, PAINT]));
  const box = document.querySelector(".search-box input");
  box.value = "8x8";
  box.dispatchEvent(new window.Event("input"));
  const count = () => [...document.querySelectorAll(".segs button")].at(-1).textContent;
  await until(() => count().endsWith("1"));
  await at.search();
  await until(() => at.said() !== t("pictures.findNote"));
  assert.ok(at.said().includes("8x8-cccccccccccccccc"));
  assert.equal(box.value, "");
  assert.ok(count().endsWith("2"), count());
});

test("a picture of GT Beyond itself is said to be one, and the one under it is chosen", async () => {
  const tile = { why: "mod", file: "gtts_tile", key: "128x128-0123456789abcdef", width: 128, height: 128 };
  let value = [tile];
  const at = await open(async () => ({ ok: true, value, problems: [] }));
  await at.search();
  assert.equal(at.said(), t("pictures.found.mod"));
  value = [tile, ROAD];
  await at.press(t("pictures.findAgain"));
  assert.equal(at.selected(), `game/${ROAD.key}`);
  assert.ok(at.panel.textContent.includes(t("pictures.found.mod")));
});

test("cancelling gives the next click back to the game", async () => {
  let answer;
  const at = await open(() => new Promise((done) => { answer = done; }));
  await at.search();
  assert.equal(at.said(), t("pictures.findNote"));
  await at.press(t("cancel"));
  assert.deepEqual(at.ran, [["find_picture"], ["find_picture_stop"]]);
  answer({ ok: false, problems: [{ code: "E_NO_CLICK", message: "The search was ended." }] });
  await at.settle();
  assert.equal(at.selected(), null);
});
