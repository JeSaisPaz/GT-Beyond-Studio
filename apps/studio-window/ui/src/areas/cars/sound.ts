// The engine sound of a car: that of the game's car, one of the game's changed, or the author's own recordings.

import { chooseFiles } from "../../app.js";
import { h, icon } from "../../dom.js";
import { button, buttons, chooseField, group, numberField, slideField } from "../../fields.js";
import { t } from "../../i18n.js";
import type { Engine, Loop } from "./car.js";
import { asLike, carPicker } from "./data.js";
import type { Panel } from "./panels.js";

const TYPES = ["wav", "ogg"];

let playing: HTMLAudioElement | null = null;

async function play(p: Panel, file: string): Promise<void> {
  const same = playing?.dataset.file === file && !playing.paused;
  playing?.pause();
  if (same) return;
  const url = URL.createObjectURL(new Blob([await p.app.bytes(file)], { type: file.endsWith(".ogg") ? "audio/ogg" : "audio/wav" }));
  playing = new Audio(url);
  playing.dataset.file = file;
  playing.addEventListener("ended", () => URL.revokeObjectURL(url), { once: true });
  await playing.play();
}

/** The gear whose recordings show; 0 is all of them. */
let gear = 0;

export function soundPanel(p: Panel): HTMLElement[] {
  const { engine } = p.car;
  const kind = !engine ? "like" : engine.like !== undefined ? "game" : "own";
  const set = (next: Engine | null) => void p.app.set(p.file, ["engine"], next);
  const change = (key: keyof Engine) => (value: unknown) => void p.app.set(p.file, ["engine", key], value);
  const add = async (what: string, inGear?: number) => {
    const sources = await chooseFiles(t("cars.recordings"), TYPES);
    if (sources.length) await p.app.run("add_recordings", { car: p.id, sources, what, ...(inGear ? { gear: inGear } : {}) });
  };
  const top = group(t("cars.sound"),
    chooseField({
      key: "engine", label: t("cars.engine"), value: kind,
      choices: [["like", asLike(p.car.car.like)], ["game", t("cars.engineGame")], ["own", t("cars.engineOwn")]],
      // Own recordings begin with the recordings: an engine without any is no engine.
      change: (to) => (to === "like" ? set(null) : to === "game" ? set({ like: p.car.car.like }) : void add("on").then(() => p.app.refresh())),
    }),
    kind === "like" && h("p.note", {}, t("cars.soundNote")));
  if (!engine || kind === "like") return [top];

  const volume = slideField({ key: "engine.volume", label: t("cars.volume"), value: engine.volume ?? 1, most: 2, change: change("volume") });
  if (kind === "game") {
    top.append(
      carPicker({ app: p.app, key: "engine.like", label: t("cars.engineOf"), value: engine.like, absent: t("cars.like"), change: (value) => change("like")(value) }),
      slideField({ key: "engine.pitch", label: t("cars.pitch"), value: engine.pitch ?? 1, least: 0.25, most: 4, change: change("pitch") }),
      volume,
      slideField({ key: "engine.exhaust", label: t("cars.exhaust"), value: engine.exhaust ?? 1, most: 2, change: change("exhaust") }),
      slideField({ key: "engine.turbo", label: t("cars.turbo"), value: Number(engine.turbo ?? 1), most: 4, change: change("turbo") }),
      numberField({ key: "engine.shiftRpm", label: t("cars.shiftRpm"), value: engine.shiftRpm, absent: "0", unit: "rpm", step: 100, change: (value) => change("shiftRpm")(value && Math.round(value)) }),
      h("p.note", {}, t("cars.shiftRpmNote")));
    return [top];
  }

  top.append(volume);
  const place = gear ? ["gears", String(gear)] : [];
  const held = gear ? engine.gears?.[gear] : engine;
  const loops = (what: "on" | "off") => {
    const all = held?.[what] ?? [];
    const save = (next: Loop[]) => {
      const key: (string | number)[] = ["engine", ...place, what];
      // The last recording of a gear takes the gear along; without any at all the car sounds as `like` again.
      if (next.length === 0 && what === "on") return void p.app.set(p.file, gear ? ["engine", ...place] : ["engine"], null);
      void p.app.set(p.file, key, next.length ? next.sort((a, b) => a.rpm - b.rpm) : null);
    };
    return group(t(`cars.gas.${what}`),
      ...all.map((loop, n) => h("div.loop", {},
        playButton(p, loop.file),
        h("span", { title: loop.file }, loop.file.split("/").pop()!),
        numberField({ key: `loop.${what}.${n}`, label: "", unit: "rpm", value: loop.rpm, step: 100, change: (value) => value && save(all.map((old, at) => (at === n ? { ...old, rpm: Math.round(value) } : old))) }),
        button("", () => save(all.filter((_, at) => at !== n)), { icon: "trash-2", title: t("cars.removeRecording") }))),
      all.length === 0 && h("p.note", {}, t(`cars.gas.${what}Note`)),
      buttons(button(t("cars.addRecordings"), () => void add(what, gear), { icon: "plus", key: `add.${what}` })));
  };
  const once = (key: "shift" | "turbo" | "blowOff", what: string) => {
    const file = engine[key] as string | undefined;
    return h("div.loop", {},
      file ? playButton(p, file) : null,
      h("span", { title: file }, `${t(`cars.once.${what}`)}${file ? `: ${file.split("/").pop()}` : ""}`),
      file ? button("", () => change(key)(null), { icon: "trash-2", title: t("cars.removeRecording") }) : button("", () => void add(what), { icon: "plus", title: t("cars.addRecordings") }));
  };
  return [top,
    group(t("cars.recordings"), chooseField({
      key: "gear", label: t("cars.gear"), value: String(gear),
      choices: [["0", t("cars.everyGear")], ...Array.from({ length: 8 }, (_, n): [string, string] => [String(n + 1), t("cars.gearN", { n: n + 1 }) + (engine.gears?.[n + 1] ? " •" : "")])],
      change: (value) => {
        gear = Number(value);
        p.app.refresh();
        p.redraw();
      },
    })),
    loops("on"), loops("off"),
    group(t("cars.once"), once("shift", "shift"), once("turbo", "turbo"), once("blowOff", "blow_off"))];
}

const playButton = (p: Panel, file: string): HTMLElement =>
  h("button.small", { type: "button", title: t("cars.listen"), "aria-label": t("cars.listen"), onclick: () => void play(p, file).catch(() => p.app.problems([{ code: "E_SOUND", message: t("cars.noSound", { file }), severity: "warning" }])) }, icon("play"));
