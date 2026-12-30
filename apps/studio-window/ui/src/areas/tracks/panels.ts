// The properties of each step of a track.

import type { App } from "../../app.js";
import { h } from "../../dom.js";
import { button, buttons, checkField, chooseField, colourField, fact, group, numberField, slideField, textField, tripleField } from "../../fields.js";
import { has, number, t } from "../../i18n.js";
import { COLOURS, type Cross, type Point } from "./geometry.js";

export interface Fault {
  kind: string;
  size: number;
  stops: boolean;
  place: Point | null;
  text: string;
}

export interface Camera {
  at: Point;
  target?: Point;
  fov: number;
  from: number;
  to: number;
}

export interface Lamp {
  at: Point;
  colour: Point;
  strength: number;
  reach: number;
}

export interface Time {
  name: string;
  names: Record<string, string>;
  sky: string;
  night: boolean;
  turn: number;
  exposure: number;
  lamps: boolean;
}

/** The answer of `track_checks`. */
export interface Checks {
  settings: {
    name: string; country: string; ground: string; open: boolean; reverse: boolean; turned: boolean; walls: number;
    fixed: { at: number; side: number }[]; cameras: Camera[]; lamps: Lamp[]; times: Time[];
  };
  objects: { name: string; means: string; said: boolean; triangles: number }[];
  faults: Fault[];
  course: {
    length: number; open: boolean; across: Cross[]; line: [number, number, number, number, number][];
    brake: Point[]; grid: [Point, Point][]; cameras: Camera[];
  } | null;
  start: [Point, Point] | null;
  finish: [Point, Point] | null;
  walls: { points: Point[]; closed: boolean }[];
  lamps: Point[];
  cost: { name: string; value: number; advised: number; allowed: number }[];
}

/** What a panel may use of the area. */
export interface Panel {
  app: App;
  /** Runs a command of the shown track. */
  change(command: string, fields: object): Promise<unknown>;
  chosen: { fault: number; camera: number; lamp: number; object: string };
  /** What the last build said; the panel is drawn anew after it. */
  built: string;
  redraw(): void;
  fly(place: Point): void;
  lookFrom(camera: number): void;
  eye(): Point;
  placeLamp(): void;
  importModel(): Promise<void>;
}

const MEANS = ["road", "road_dirt", "road_snow", "kerb", "grass", "gravel", "wall", "start", "finish", "pit", "lamp", "scenery"];

/** A fault in words: the Studio's own sentence where it says more than the kind does. */
export function faultText(fault: Fault): string {
  // A cost above what is allowed says more than one above what is advised.
  const key = [fault.stops ? `tracks.fault.${fault.kind}.stops` : "", `tracks.fault.${fault.kind}`].find(has);
  return key ? t(key, { size: number(fault.size, 2), detail: fault.text }) : fault.text;
}

export function faultList(ui: Panel, checks: Checks): HTMLElement {
  if (!checks.faults.length) return h("p.note", {}, t("tracks.sound"));
  return h("div.picks", {}, ...checks.faults.map((fault, n) =>
    h("button.pick.track-fault", {
      type: "button", "data-key": `track.fault.${n}`, "aria-current": n === ui.chosen.fault ? "true" : undefined,
      onclick: () => {
        ui.chosen.fault = n;
        if (fault.place) ui.fly(fault.place);
        ui.redraw();
      },
    }, h(fault.stops ? "span.track-stops" : "span.track-warns", {}, fault.stops ? "✕" : "!"), faultText(fault))));
}

export function roadPanel(ui: Panel, checks: Checks): HTMLElement[] {
  const rows = checks.objects.map((object) => {
    const row = chooseField({
      key: `track.object.${object.name}`, label: object.name, value: object.said ? object.means : "",
      choices: [["", t("tracks.byName", { means: t(`tracks.means.${object.means}`) })], ...MEANS.map((means): [string, string] => [means, t(`tracks.means.${means}`)])],
      change: (means) => void ui.change("mark_track_object", { object: object.name, means: means || null }),
    });
    row.classList.add("track-object");
    row.style.setProperty("--colour", `#${(COLOURS[object.means] ?? COLOURS.scenery!).toString(16).padStart(6, "0")}`);
    if (object.name === ui.chosen.object) row.setAttribute("aria-current", "true");
    return row;
  });
  return [
    group(t("tracks.faults"), faultList(ui, checks)),
    group(t("tracks.objects"), h("p.note", {}, t("tracks.namesNote")), ...rows),
  ];
}

export function startPanel(ui: Panel, checks: Checks): HTMLElement[] {
  const { settings } = checks;
  const set = (fields: object) => void ui.change("set_track", fields);
  return [group(t("tracks.step.start"),
    h("p.note", {}, t("tracks.startNote")),
    // From A to B the lines say which way.
    ...(settings.open ? [] : [buttons(button(t("tracks.turn"), () => set({ turned: !settings.turned }), { icon: "refresh-cw", key: "track.turn" }))]),
    checkField({ key: "track.open", label: t("tracks.open"), value: settings.open, change: (open) => set({ open }) }),
    ...(settings.open ? [h("p.note", {}, t("tracks.openNote"))] : [checkField({ key: "track.reverse", label: t("tracks.reverse"), value: settings.reverse, change: (reverse) => set({ reverse }) })]),
    chooseField({ key: "track.ground", label: t("tracks.ground"), value: settings.ground, choices: ["tarmac", "dirt", "snow"].map((g): [string, string] => [g, t(`tracks.ground.${g}`)]), change: (ground) => set({ ground }) }),
    numberField({ key: "track.walls", label: t("tracks.walls"), value: settings.walls, unit: "m", step: 0.5, change: (walls) => walls !== null && set({ walls }) }),
    textField({ key: "track.country", label: t("tracks.country"), value: settings.country, change: (country) => set({ country: (country ?? "").toUpperCase() }) }))];
}

export function linePanel(ui: Panel, checks: Checks): HTMLElement[] {
  const { course, settings } = checks;
  const speeds = course?.line.map((p) => p[4] * 3.6) ?? [];
  return [group(t("tracks.step.line"),
    h("p.note", {}, t("tracks.lineNote")),
    ...(course ? [
      fact(t("tracks.speeds"), t("tracks.speedRange", { least: Math.round(Math.min(...speeds)), most: Math.round(Math.max(...speeds)) })),
      fact(t("tracks.brakes"), String(course.brake.length)),
    ] : []),
    fact(t("tracks.held"), String(settings.fixed.length)),
    buttons(button(t("tracks.free"), () => void ui.change("set_track_line", { points: [] }), { icon: "undo-2", key: "track.free", disabled: !settings.fixed.length })))];
}

export function camerasPanel(ui: Panel, checks: Checks): HTMLElement[] {
  const cameras = checks.course?.cameras ?? [];
  const set = (all: Camera[]) => void ui.change("set_track_cameras", { cameras: all });
  const n = ui.chosen.camera;
  const camera = cameras[n];
  const edit = (part: Partial<Camera>) => set(cameras.map((one, at) => (at === n ? { ...one, ...part } : one)));
  return [
    group(t("tracks.step.cameras"),
      h("p.note", {}, t(checks.settings.cameras.length ? "tracks.camerasOwn" : "tracks.camerasSet")),
      chooseField({
        key: "track.camera", label: t("tracks.camera"), value: String(camera ? n : ""),
        choices: [["", t("tracks.choose")], ...cameras.map((one, at): [string, string] => [String(at), t("tracks.cameraAt", { n: at + 1, from: Math.round(one.from), to: Math.round(one.to) })])],
        change: (at) => {
          ui.chosen.camera = at === "" ? -1 : Number(at);
          ui.redraw();
        },
      }),
      buttons(button(t("tracks.camerasAgain"), () => set([]), { icon: "refresh-cw", key: "track.cameras.again", disabled: !checks.settings.cameras.length }))),
    ...(camera ? [group(t("tracks.cameraNumber", { n: n + 1 }),
      buttons(
        button(t("tracks.look"), () => ui.lookFrom(n), { icon: "eye", key: "track.look" }),
        button(t("tracks.here"), () => edit({ at: ui.eye() }), { icon: "crosshair", key: "track.here" }),
        button(t("tracks.cameraRemove"), () => ((ui.chosen.camera = -1), set(cameras.filter((_, at) => at !== n))), { icon: "trash-2", key: "track.camera.remove", disabled: cameras.length < 2 })),
      tripleField({ key: "track.camera.at", label: t("tracks.place"), value: camera.at, unit: "m", step: 0.5, digits: 1, change: (at) => edit({ at: at as Point }) }),
      numberField({ key: "track.camera.fov", label: t("tracks.fov"), value: camera.fov, unit: "°", step: 1, digits: 0, change: (fov) => fov !== null && edit({ fov }) }),
      numberField({ key: "track.camera.from", label: t("tracks.from"), value: camera.from, unit: "m", step: 10, digits: 0, change: (from) => from !== null && edit({ from }) }),
      numberField({ key: "track.camera.to", label: t("tracks.to"), value: camera.to, unit: "m", step: 10, digits: 0, change: (to) => to !== null && edit({ to }) }))] : []),
  ];
}

const hex = (colour: Point): string => `#${colour.map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("")}`;
const unhex = (text: string): Point => [1, 3, 5].map((at) => parseInt(text.slice(at, at + 2), 16) / 255) as Point;

export function lampsPanel(ui: Panel, checks: Checks): HTMLElement[] {
  const { lamps } = checks.settings;
  const setLamps = (all: Lamp[]) => void ui.change("set_track_lamps", { lamps: all });
  const n = ui.chosen.lamp;
  const lamp = lamps[n];
  const edit = (part: Partial<Lamp>) => setLamps(lamps.map((one, at) => (at === n ? { ...one, ...part } : one)));
  const times = checks.settings.times.length ? checks.settings.times : [{ name: "Day", names: {}, sky: "", night: false, turn: 0, exposure: 1, lamps: false }];
  const setTimes = (all: Time[]) => void ui.change("set_track_times", { times: all });
  const timeGroup = (time: Time, at: number) => {
    const set = (part: Partial<Time>) => setTimes(times.map((one, i) => (i === at ? { ...one, ...part } : one)));
    const addSky = async () => {
      const source = await ui.app.choose({ kind: "file", title: t("tracks.sky"), types: ["png", "jpg", "jpeg"] });
      if (source) void ui.change("add_track_sky", { time: at + 1, source });
    };
    return group(t("tracks.time", { n: at + 1 }),
      textField({ key: `track.time.${at}.name`, label: t("tracks.name"), value: time.name, change: (name) => name && set({ name }) }),
      fact(t("tracks.sky"), time.sky || t("tracks.plainSky")),
      buttons(
        button(t("tracks.chooseSky"), () => void addSky(), { icon: "folder-open", key: `track.time.${at}.sky` }),
        ...(times.length > 1 ? [button(t("tracks.timeRemove"), () => setTimes(times.filter((_, i) => i !== at)), { icon: "trash-2", key: `track.time.${at}.remove` })] : [])),
      ...(time.sky
        ? [numberField({ key: `track.time.${at}.turn`, label: t("tracks.turnSky"), value: time.turn, unit: "°", step: 5, digits: 0, change: (turn) => turn !== null && set({ turn }) })]
        : [checkField({ key: `track.time.${at}.night`, label: t("tracks.night"), value: time.night, change: (night) => set({ night, lamps: night }) })]),
      numberField({ key: `track.time.${at}.exposure`, label: t("tracks.exposure"), value: time.exposure, step: 0.1, digits: 2, change: (exposure) => exposure !== null && set({ exposure }) }),
      checkField({ key: `track.time.${at}.lamps`, label: t("tracks.lampsOn"), value: time.lamps, change: (lampsOn) => set({ lamps: lampsOn }) }));
  };
  return [
    group(t("tracks.lamps"),
      fact(t("tracks.lampsModel"), String(checks.lamps.length)),
      fact(t("tracks.lampsOwn"), String(lamps.length)),
      buttons(button(t("tracks.lampAdd"), () => ui.placeLamp(), { icon: "plus", key: "track.lamp.add" })),
      ...(lamp ? [
        tripleField({ key: "track.lamp.at", label: t("tracks.place"), value: lamp.at, unit: "m", step: 0.5, digits: 1, change: (at) => edit({ at: at as Point }) }),
        colourField({ key: "track.lamp.colour", label: t("tracks.colour"), value: hex(lamp.colour), change: (colour) => edit({ colour: unhex(colour) }) }),
        slideField({ key: "track.lamp.strength", label: t("tracks.strength"), value: lamp.strength, least: 50, most: 5000, change: (strength) => edit({ strength }) }),
        numberField({ key: "track.lamp.reach", label: t("tracks.reach"), value: lamp.reach, unit: "m", step: 1, change: (reach) => reach !== null && edit({ reach }) }),
        buttons(button(t("tracks.lampRemove"), () => ((ui.chosen.lamp = -1), setLamps(lamps.filter((_, at) => at !== n))), { icon: "trash-2", key: "track.lamp.remove" })),
      ] : [h("p.note", {}, t("tracks.lampNote"))])),
    ...times.map(timeGroup),
    group(t("tracks.times"), buttons(button(t("tracks.timeAdd"), () => setTimes([...times, { name: "Night", names: {}, sky: "", night: true, turn: 0, exposure: 1, lamps: true }]), { icon: "plus", key: "track.time.add", disabled: times.length >= 8 }))),
  ];
}

/** Bytes in MB, other numbers as they are. */
export const amount = (name: string, value: number): string => (name.endsWith("bytes") ? `${number(value / 1048576, 1)} MB` : number(value));

export function costPanel(ui: Panel, checks: Checks): HTMLElement[] {
  const build = async () => {
    ui.app.say(t("tracks.building"));
    const done = (await ui.change("build_track", {})) as { cost: Record<string, number> } | null;
    ui.app.say("");
    ui.built = done
      ? t("tracks.built", { size: amount("file_bytes", done.cost.file_bytes!), card: amount("card_bytes", done.cost.card_bytes!), lamps: done.cost.lamps_at_once! })
      : "";
    ui.redraw();
  };
  /** Builds, starts the game with a race on this track, and shows what the game says. */
  const test = async () => {
    ui.app.say(t("tracks.testing"));
    const done = await ui.change("start_game", {});
    ui.app.say("");
    if (done) ui.app.select("test", "");
  };
  const stops = checks.faults.some((f) => f.stops);
  return [group(t("tracks.step.cost"),
    h("p.note", {}, t("tracks.costNote")),
    ...checks.cost.filter((row) => row.name === "triangles" || row.name === "lamps").flatMap((row) => [
      fact(t(`tracks.cost.${row.name}`), h(row.value > row.advised ? "span.wrong" : "span", {}, amount(row.name, row.value))),
      h("p.note", {}, t("tracks.costOf", { advised: amount(row.name, row.advised), allowed: amount(row.name, row.allowed) })),
    ]),
    buttons(
      button(t("tracks.build"), () => void build(), { kind: "main", icon: "hammer", key: "track.build", disabled: stops }),
      button(t("tracks.test"), () => void test(), { icon: "play", key: "track.test", disabled: stops })),
    h("p.note", {}, t("tracks.testNote")),
    ...(ui.built ? [h("p.note", { role: "status" }, ui.built)] : []))];
}
