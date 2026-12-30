// The changes of the project as a line of marks, as in Fusion 360: a click goes back to that one, or forward again.

import { call } from "../bridge.js";
import { fill, h, icon } from "../dom.js";
import { has, t } from "../i18n.js";

interface Step {
  number: number;
  time: number;
  what: string;
  about: string;
}

/** The mark of a command; any other gets a pencil. */
const ICONS: Record<string, string> = {
  add_car: "car", import_model: "box", put_file: "import", remove: "trash-2", rename: "pencil", write_file: "file-code",
  add_game_car: "car", start_from_zero: "gauge", mark_parts: "box", add_brand: "tag", add_recordings: "audio-lines", set_up_car: "wand-sparkles", find_wheels: "disc-3", repair_model: "wrench", make_simpler_versions: "layers", simplify_model: "layers",
  split_part: "scissors", from_blender: "external-link", outside: "arrow-down-to-line", version_restore: "history",
  add_livery: "spray-can", paint_livery: "palette", remove_livery: "trash-2", accept_livery_car: "check", add_livery_picture: "image",
  add_layer: "plus", move_layer: "move", write_layer: "type", turn_layer: "rotate-3d", scale_layer: "scaling", mirror_layer: "copy", remove_layer: "trash-2", reorder_layer: "layers",
};
const SHOWN = 200;

export function historyBar(options: { go(number: number, at: number): Promise<void> }): { element: HTMLElement; update(): Promise<void> } {
  const marks = h("ol.steps");
  const element = h("div.history", { "aria-label": "history" }, marks);

  async function update(): Promise<void> {
    const reply = await call<{ at: number; steps: Step[] }>("history");
    if (!reply.ok || !reply.value) return;
    const { at, steps } = reply.value;
    fill(marks, ...steps.slice(-SHOWN).map((step) => {
      const text = (has(`history.${step.what}`) ? t(`history.${step.what}`) : step.what) + (step.about ? `: ${step.about}` : "");
      const label = `${text} (${new Date(step.time * 1000).toLocaleString(document.documentElement.lang)})`;
      return h("li", {}, h(`button.step${step.number > at ? ".undone" : ""}`, {
        type: "button", title: label, "aria-label": label, "aria-current": step.number === at ? "step" : undefined,
        onclick: () => void options.go(step.number === at ? step.number - 1 : step.number, at),
      }, icon(ICONS[step.what] ?? "pencil")));
    }));
    marks.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  return { element, update };
}
