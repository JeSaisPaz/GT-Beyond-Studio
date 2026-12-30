// The Test area while the cars of liveries are painted.
import assert from "node:assert/strict";
import { test } from "node:test";

import { page, refused, reply, settle } from "./page.mjs";

const { t } = await page("test");
const { test: area } = await import("../src/areas/test/test.ts");

test("a start says how far the painting is and can be stopped, which is no problem", async () => {
  const asked = [];
  const said = [];
  let end;
  let starting = { done: 1, total: 6 };
  const app = {
    refresh() {}, say() {}, run: async () => null,
    problems: (all) => said.push(...all),
    ask: (name) => {
      asked.push(name);
      if (name === "start_game") return new Promise((done) => (end = done));
      if (name === "stop_game") end(refused("E_CANCELLED"));
      return Promise.resolve(reply(name === "game_state" ? { running: false, status: null, lines: [], next: 0, starting } : { data: "/game", program: "/game/gt" }));
    },
  };
  const holder = document.createElement("div");
  document.body.replaceChildren(holder);
  const open = area.open(app, holder, document.createElement("div"));
  await settle();
  open.tools().find((one) => one.id === "start").run({});
  await settle();
  const doing = holder.querySelector(".doing");
  assert.ok(doing.textContent.includes(t("test.painting", { n: 2, total: 6 })), doing.textContent);
  assert.deepEqual([doing.querySelector("progress").value, doing.querySelector("progress").max], [1, 6]);
  starting = null;
  doing.querySelector("[data-key='test.cancel']").click();
  await settle();
  assert.ok(asked.includes("stop_game") && doing.parentElement.hidden);
  assert.deepEqual(said, []);
  open.close();
});
