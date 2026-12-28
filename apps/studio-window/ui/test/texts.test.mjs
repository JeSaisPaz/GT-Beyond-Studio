// Every language has every text, with the same {values}; every text the code asks for is there.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const src = new URL("../src/", import.meta.url).pathname;
const files = readdirSync(src, { recursive: true });
const folders = files.filter((f) => /(^|[/\\])texts$/.test(f));
const read = (folder, lang) => JSON.parse(readFileSync(join(src, folder, `${lang}.json`), "utf8"));
const values = (text) => [...text.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();

test("every language has every text", () => {
  assert.ok(folders.length >= 3);
  for (const folder of folders) {
    const english = read(folder, "en");
    for (const lang of ["es", "fr", "zh"]) {
      const other = read(folder, lang);
      assert.deepEqual(Object.keys(other).sort(), Object.keys(english).sort(), `${folder}/${lang}.json has other keys than en.json`);
      for (const [key, text] of Object.entries(english)) {
        assert.ok(other[key].trim(), `${folder}/${lang}.json: ${key} is empty`);
        assert.deepEqual(values(other[key]), values(text), `${folder}/${lang}.json: ${key}`);
      }
    }
  }
});

test("the code asks only for texts that exist", () => {
  const known = Object.assign({}, ...folders.map((folder) => read(folder, "en")));
  const missing = [];
  for (const file of files.filter((f) => f.endsWith(".ts"))) {
    const code = readFileSync(join(src, file), "utf8");
    for (const [, key] of code.matchAll(/\bt\(\s*"([^"]+)"/g)) if (!(key in known)) missing.push(`${file}: ${key}`);
    // `${area}.kind.${kind}`: at least one text begins like that.
    for (const [, start] of code.matchAll(/\bt\(\s*`([^`$]+)\$\{/g)) {
      if (!Object.keys(known).some((key) => key.startsWith(start))) missing.push(`${file}: ${start}...`);
    }
  }
  assert.deepEqual(missing, []);
});

test("every icon the code names is there", () => {
  const missing = [];
  for (const file of files.filter((f) => f.endsWith(".ts"))) {
    const code = readFileSync(join(src, file), "utf8");
    for (const [, a, b] of code.matchAll(/\bicon(?:\("([a-z0-9-]+)"|: "([a-z0-9-]+)")/g)) {
      if (!existsSync(new URL(`../icons/${a ?? b}.svg`, import.meta.url))) missing.push(`${file}: ${a ?? b}`);
    }
  }
  assert.deepEqual(missing, []);
});
