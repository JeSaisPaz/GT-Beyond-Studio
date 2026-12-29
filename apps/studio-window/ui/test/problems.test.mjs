// What a problem says in another language than English.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const src = new URL("../src/", import.meta.url);
globalThis.document = { documentElement: {} };
globalThis.fetch = async (path) => ({ json: async () => JSON.parse(readFileSync(new URL(`.${path}`, src), "utf8")) });
const { problemText, setLanguage } = await import("../src/i18n.ts");

test("a game of another version is named with both versions in every language", async () => {
  for (const lang of ["es", "fr", "zh"]) {
    await setLanguage(lang, ["texts"]);
    for (const code of ["E_GAME_OLDER", "E_GAME_NEWER"]) {
      const message = "Update it. Installed: GT Beyond 0.4.0. This Studio tests with GT Beyond 0.5.0.";
      const said = problemText({ code, message });
      assert.notEqual(said, message, `${lang} ${code}`);
      assert.ok(said.indexOf("0.4.0") >= 0 && said.indexOf("0.5.0") > said.indexOf("0.4.0"), `${lang} ${code}: ${said}`);
    }
  }
});
