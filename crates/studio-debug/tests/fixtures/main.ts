import { log } from "gtts:devtools";
import { on } from "gtts:events";
import { getInt, setInt } from "gtts:save";
import { milliseconds, random, randomSeed } from "gtts:time";
import { notify } from "gtts:ui";

type Node = { name: string; self: Node | null };

let visits: int = 0;
let lastFinish: int = -1;

function twice(n: number): number {
  return n * 2;
}

export function main(): void {
  const object: Node = { name: "car", self: null };
  object.self = object;
  let total: int = 0;
  for (let i: int = 0; i < 3; i = i + 1) {
    // the next line calls twice
    total = total + twice(i);
  }
  randomSeed(7);
  const dice: int = random(1, 6);
  const now: int = milliseconds();
  const oldVisits = getInt("visits");
  const saved: int = oldVisits.ok ? oldVisits.value + 1 : 1;
  setInt("visits", saved);
  notify(`saved ${saved}`);
  log(`total ${total} dice ${dice} time ${now} object ${object.name}`);
  on("menu_open", (event) => {
    visits = visits + 1;
    log(`menu ${event.menuId}`);
  });
  on("race_finish", (event) => {
    if (event.car == 0) {
      lastFinish = event.position;
    }
  });
}
