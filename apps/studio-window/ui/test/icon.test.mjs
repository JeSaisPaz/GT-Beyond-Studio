// Windows takes 24 px for the task bar and 16 px for the title bar; a size that is missing is scaled and blurs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("the program's icon has every size Windows shows", () => {
  const ico = readFileSync(new URL("../../icons/icon.ico", import.meta.url));
  const sizes = Array.from({ length: ico.readUInt16LE(4) }, (_, i) => ico[6 + 16 * i] || 256);
  assert.deepEqual(sizes.sort((a, b) => a - b), [16, 24, 32, 48, 64, 256]);
});
