// A name in any script gives an id the game and the Workshop take, and two names do not share one.
import assert from "node:assert/strict";
import { test } from "node:test";
import { idFrom } from "../src/ids.ts";

const mod = (name) => idFrom(name, "mod", "-", 64);
const car = (name) => idFrom(name, "car", "_", 32);

test("names in Latin letters stay readable", () => {
  assert.equal(mod("Été 2026"), "ete-2026");
  assert.equal(car("Café Racer 2"), "cafe_racer_2");
  assert.equal(mod(""), "");
  assert.equal(mod("   "), "");
});

test("names without Latin letters get a word and a hash", () => {
  for (const name of ["我的第一个模组", "Моя первая машина", "🚗🏁", "!!!"]) {
    assert.match(mod(name), /^mod-[0-9a-f]{6}$/, name);
    assert.match(car(name), /^car_[0-9a-f]{6}$/, name);
    assert.equal(mod(name), mod(` ${name} `));
  }
});

test("different names give different ids", () => {
  const names = ["我的第一个模组", "我的第二个模组", "我的 GT 模组", "他的 GT 车", "模组 2", "赛车 2", "Машина", "Машины", "🚗", "🏁"];
  assert.equal(new Set(names.map(mod)).size, names.length);
  assert.match(mod("我的 GT 模组"), /^gt-[0-9a-f]{6}$/);
  assert.ok(car(`我${"a".repeat(80)}`).length <= 32);
});
