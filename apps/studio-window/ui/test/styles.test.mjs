import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

const src = new URL("../src/", import.meta.url).pathname;

/** The classes a style sheet gives a whole look of its own: `.name { … }`. */
const looks = (file) => new Set([...readFileSync(join(src, file), "utf8").replace(/\/\*[\s\S]*?\*\//g, "")
  .matchAll(/(?:^|[{},])\s*(?:[a-z]+)?\.([\w-]+)\s*(?=[,{])/g)].map((match) => match[1]));

// All areas share one page: a name used twice gives one area the look of the other.
test("no two style sheets give the same class a look", () => {
  const sheets = ["style.css", ...readdirSync(join(src, "areas"), { recursive: true }).filter((f) => f.endsWith(".css")).map((f) => join("areas", f))];
  const owner = new Map();
  for (const sheet of sheets) {
    for (const name of looks(sheet)) {
      assert.equal(owner.get(name) ?? sheet, sheet, `.${name} is styled in ${owner.get(name)} and ${sheet}`);
      owner.set(name, sheet);
    }
  }
});
