import { log } from "gtts:devtools";
import { on } from "gtts:events";
import { car } from "gtts:gameplay";

let count: int = 0;

export function main(): void {
  log("ready");
  on("menu_open", (event) => {
    if (event.menuId == "endless") {
      while (true) {
        count = count + 1;
      }
    }
    if (event.menuId == "boom") {
      car(0);
    }
    log(`menu ${event.menuId}`);
  });
  log("after");
}
