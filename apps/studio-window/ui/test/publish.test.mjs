// The Publish page in a document of its own, against a stand-in for the Studio's commands.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { test } from "node:test";
import { Window } from "happy-dom";

// The sources import each other as the compiled page does, by `.js`.
register(`data:text/javascript,export async function resolve(name, context, next) {
  if (name.startsWith(".") && name.endsWith(".js")) {
    try { return await next(name.slice(0, -3) + ".ts", context); } catch {}
  }
  return next(name, context);
}`);

const window = new Window();
for (const name of ["document", "HTMLElement", "HTMLInputElement", "HTMLTextAreaElement", "Event", "CSS"]) globalThis[name] = window[name];
globalThis.window = window;

const src = new URL("../src/", import.meta.url);
globalThis.fetch = async (path) => ({ json: async () => JSON.parse(readFileSync(new URL(`.${path}`, src), "utf8")) });
const { setLanguage, t } = await import("../src/i18n.ts");
await setLanguage("en", ["texts", "areas/publish/texts"]);
const { publish } = await import("../src/areas/publish/publish.ts");

const settle = () => new Promise((done) => setTimeout(done, 0));
const page = () => ({ bio: "", accent: null, videos: ["aaaaaaaaaaa", "bbbbbbbbbbb"], repository: null, shots: ["page/a.png", "page/b.png"] });

/** The open area with what `answers` says; `ran` is every command that changes something or talks to the Workshop. */
async function open(answers = {}) {
  const ran = [];
  const said = [];
  const info = {
    login: "ann", id: "cup", name: "Cup", version: "1.0.0", description: "", from: "", license: "", picture: false,
    author: "Ann", page: "page" in answers ? answers.page : page(),
  };
  const versions = answers.versions ?? [];
  const reply = (value) => ({ ok: true, value, problems: [] });
  const app = {
    project: { revision: "1", files: [{ file: "page.toml", size: 1, modified: 1 }] },
    select() {},
    set: async () => ({}),
    run: (name, fields) => {
      ran.push([name, fields]);
      return answers.run?.(name, fields) ?? Promise.resolve({});
    },
    ask: async (name) => {
      if (name === "publish_info") return reply(structuredClone(info));
      if (name === "publish_check") return reply(answers.publish_check ?? { ready: true, missing: [], changes: [] });
      if (name === "publish_state") return reply({ login: "ann", versions });
      ran.push([name]);
      return reply(answers[name] ?? {});
    },
    bytes: async () => new ArrayBuffer(0),
    choose: async () => null,
    problems: (all) => said.push(...all),
    say() {},
    refresh() {},
  };
  const holder = document.createElement("div");
  const panel = document.createElement("div");
  document.body.replaceChildren(holder, panel);
  publish.open(app, holder, panel).update();
  for (let n = 0; n < 5; n++) await settle();
  const find = (key) => document.querySelector(`[data-key="${key}"]`);
  const type = (key, value) => {
    const field = find(key);
    field.value = value;
    field.dispatchEvent(new window.Event("change", { bubbles: true }));
  };
  return { ran, said, find, type, panel };
}

test("a second click on a picture's cross takes off no second picture", async () => {
  const at = await open({ run: () => new Promise(() => {}) });
  at.find("remove_shot.0").click();
  assert.ok(at.find("remove_shot.0").disabled && at.find("remove_shot.1").disabled);
  at.find("remove_shot.0").click();
  assert.deepEqual(at.ran, [["remove_shot", { index: 0 }]]);
});

test("two video links changed one after the other are both kept", async () => {
  const at = await open({ run: () => new Promise(() => {}) });
  const first = at.find("videos");
  const second = at.find("videos.1");
  for (const [field, value] of [[first, "ccccccccccc"], [second, "ddddddddddd"]]) {
    field.value = value;
    field.dispatchEvent(new window.Event("change", { bubbles: true }));
  }
  assert.deepEqual(at.ran.at(-1), ["set_page", { videos: ["ccccccccccc", "ddddddddddd"] }]);
});

test("the owner's reason stands only beside a page he refused or took off", async () => {
  const version = (page_state) => [{ version: "1.0.0", review_state: "approved", review_reason: null, pulled: false, github_error: null, page_state, page_reason: "Too loud." }];
  for (const [state, shown] of [["rejected", true], ["hidden", true], ["pending", false], ["live", false]]) {
    const at = await open({ versions: version(state) });
    assert.equal(at.panel.textContent.includes("Too loud."), shown, state);
    assert.equal(at.panel.textContent.includes(t("publish.pageAgain")), state === "rejected", state);
  }
});

test("a page that cannot be read has no fields and is not sent", async () => {
  const at = await open({ page: null });
  assert.ok(document.body.textContent.includes(t("publish.pageUnreadable")));
  assert.equal(at.find("bio"), null);
  assert.equal(at.find("add_shot"), null);
  assert.ok(at.find("update-page").disabled);
});

test("the page is sent once what was typed is kept, and not at all when it was refused", async () => {
  let kept;
  const at = await open({ run: () => new Promise((done) => (kept = done)), update_page: { page: "rejected" } });
  at.type("bio", "new words");
  at.find("update-page").click();
  await settle();
  assert.deepEqual(at.ran.map(([name]) => name), ["set_page"]);
  kept(null);
  for (let n = 0; n < 5; n++) await settle();
  assert.deepEqual(at.ran.map(([name]) => name), ["set_page"]);

  // Said once; the next click sends the page as it is, and a page refused earlier is no success.
  at.find("update-page").click();
  for (let n = 0; n < 5; n++) await settle();
  assert.ok(at.ran.some(([name]) => name === "update_page"));
  assert.deepEqual(at.said.filter((p) => p.message).map((p) => [p.message, p.severity]), [[`${t("publish.pageState.rejected")} ${t("publish.pageAgain")}`, "warning"]]);
});

test("a note in the check is not shown as a fault", async () => {
  const missing = [{ code: "W_CAR_EXTENSION", message: "Left off.", severity: "good" }, { code: "E_NO_ORIGIN", message: "Say where." }];
  await open({ publish_check: { ready: false, missing, changes: [] } });
  assert.deepEqual([...document.querySelectorAll(".missing li")].map((li) => li.className), ["good", "error"]);
});
