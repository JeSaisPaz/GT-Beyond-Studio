// Before the page goes away: what was typed and is in no file yet.

import type { OpenArea } from "../app.js";
import { h } from "../dom.js";
import { button, buttons } from "../fields.js";
import { t } from "../i18n.js";

export const unsavedIn = (areas: OpenArea[]): string[] => areas.flatMap((area) => area.unsaved?.() ?? []);

let asking = false;

/** Whether the page may go: at once when all is saved, else as the user says. */
export async function mayLeave(areas: OpenArea[]): Promise<boolean> {
  const names = unsavedIn(areas);
  // An update that is under way was asked about before.
  if (names.length === 0 || document.body.inert) return true;
  if (asking) return false;
  asking = true;
  const answer = await ask(names);
  asking = false;
  if (answer !== "save") return answer === "discard";
  for (const area of areas) if (!((await area.save?.()) ?? true)) return false;
  return true;
}

function ask(names: string[]): Promise<string> {
  const dialog = h("dialog.leave", {}, h("form", { method: "dialog" },
    h("p", {}, t("leave.unsaved", { names: names.join(", ") })),
    buttons(
      h("button.main", { type: "submit", value: "save", "data-key": "save" }, t("leave.save")),
      h("button.small", { type: "submit", value: "discard", "data-key": "discard" }, t("leave.discard")),
      button(t("cancel"), () => dialog.close(), { key: "cancel" }))));
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => dialog.addEventListener("close", () => {
    dialog.remove();
    resolve(dialog.returnValue);
  }, { once: true }));
}
