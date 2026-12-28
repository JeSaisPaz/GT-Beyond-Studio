// What the properties show for a car, a part, a wheel or a material.

import { Vector3 } from "three";

import type { App } from "../../app.js";
import { h, icon, type Child } from "../../dom.js";
import {
  button, buttons, checkField, chooseField, colourField, fact, group, numberField, slideField, textField, tripleField,
} from "../../fields.js";
import { number, t } from "../../i18n.js";
import type { Model, Part } from "../../view3d/model.js";
import { WHEELS, type WheelName } from "../../view3d/view.js";
import { brandFields, carPicker, gameCar } from "./data.js";
import { FINISHES, KINDS, isUntouchedStandard, type CarFile, type Material, type Triple, type Turn, type Wheel } from "./car.js";

export interface Panel {
  app: App;
  id: string;
  car: CarFile;
  file: string;
  /** Null until it is read, and when the car has none. */
  model: Model | null;
  /** Place of the colour the view shows. */
  colour: number;
  /** The parts selected in the view. */
  selected: string[];
  showColour(place: number): void;
  /** Shows a material while a slider moves, before anything is saved. */
  tryMaterial(name: string, wish: Material): void;
  /** Turns parts in the view, before anything is saved. */
  tryTurn(parts: string[], pivot: Triple, axis: Triple, degrees: number): void;
  lookAt(parts: string[]): void;
  /** Puts the camera where the driver's eyes are. */
  lookFrom(eye: Triple): void;
  /** Shows the panel again: something of its own changed. */
  redraw(): void;
  /** Selects these parts together. */
  choose(parts: string[]): void;
  /** Runs a tool on the model and says so meanwhile. */
  work<T>(say: string, command: string, fields: object): Promise<T | null>;
}

const round = (value: number, digits = 3): number => Number(value.toFixed(digits));

export function carPanel(p: Panel): HTMLElement[] {
  const { car, app, file } = p;
  const set = (...key: (string | number)[]) => (value: unknown) => void app.set(file, key, value);
  return [
    group(t("cars.car"),
      textField({ key: "car.name", label: t("cars.name"), value: car.car.name, change: (value) => value && set("car", "name")(value) }),
      carPicker({ app, key: "car.like", label: t("cars.like"), value: car.car.like, absent: t("cars.like"), change: (value) => set("car", "like")(value) }),
      checkField({ key: "car.replaces", label: t("cars.replaces"), value: car.car.replaces, change: (on) => set("car", "replaces")(on || null) }),
      ...(car.car.replaces ? [] : [
        ...brandFields(p),
        h("div.pair", {},
          numberField({ key: "car.price", label: t("cars.price"), value: car.car.price, unit: "Cr.", absent: t("cars.same"), step: 100, change: set("car", "price") }),
          numberField({ key: "car.year", label: t("cars.year"), value: car.car.year, absent: t("cars.same"), step: 1, change: set("car", "year") })),
      ])),
    group(t("cars.fit"),
      ...measures(p),
      numberField({ key: "fit.scale", label: t("cars.scale"), value: car.fit.scale, digits: 6, change: (value) => set("fit", "scale")(value ?? 1) }),
      tripleField({ key: "fit.turn", label: t("cars.turn"), unit: "°", value: car.fit.turn, step: 1, digits: 2, change: set("fit", "turn") }),
      tripleField({ key: "fit.move", label: t("cars.move"), unit: "m", value: car.fit.move, step: 0.01, change: set("fit", "move") }),
      p.model && buttons(
        button(t("cars.toGround"), () => ground(p), { icon: "arrow-down-to-line" }),
        button(t("cars.halfTurn"), () => set("fit", "turn")([car.fit.turn[0], (car.fit.turn[1] + 180) % 360, car.fit.turn[2]]), { icon: "refresh-cw" }))),
    wheelsGroup(p),
    coloursGroup(p),
    ...(Object.values(car.parts).includes("interior") ? [cockpitGroup(p)] : []),
  ];
}

/** Length, width and height, and what follows from the wheels. The length can be typed: it scales the car. */
function measures(p: Panel): Child[] {
  const box = p.model?.box();
  if (!box || box.isEmpty()) return [];
  const [width, height, length] = [box.max.x - box.min.x, box.max.y - box.min.y, box.max.z - box.min.z];
  return [
    numberField({
      key: "length", label: t("cars.length"), value: length, unit: "m", step: 0.01,
      change: (value) => {
        if (value && value > 0.1 && length > 0) void p.app.set(p.file, ["fit", "scale"], round((p.car.fit.scale * value) / length, 6));
      },
    }),
    h("div.pair", {}, fact(t("cars.width"), `${number(width, 2)} m`), fact(t("cars.height"), `${number(height, 2)} m`)),
  ];
}

function ground(p: Panel): void {
  // On the wheels if they are marked, else on the lowest point.
  const wheels = WHEELS.map((name) => p.car.wheels[name]).filter((wheel): wheel is Wheel => !!wheel);
  const move = [...p.car.fit.move] as Triple;
  const box = p.model!.box();
  const low = wheels.length === 4 ? Math.min(...wheels.map((wheel) => wheel.centre[1] - wheel.radius)) : box.min.y;
  const middle = (axis: 0 | 2, from: number, to: number) => (wheels.length === 4 ? wheels.reduce((sum, wheel) => sum + wheel.centre[axis] / 4, 0) : (from + to) / 2);
  const by: Triple = [-middle(0, box.min.x, box.max.x), -low, -middle(2, box.min.z, box.max.z)];
  const fit = { ...p.car.fit, move: move.map((v, n) => round(v + by[n]!, 4)) };
  void (async () => {
    if (!(await p.app.set(p.file, ["fit"], fit)) || wheels.length === 0) return;
    // The marks stand in the same space and go along.
    const moved = Object.fromEntries(WHEELS.flatMap((name) => {
      const wheel = p.car.wheels[name];
      return wheel ? [[name, { ...wheel, centre: wheel.centre.map((v, n) => round(v + by[n]!, 4)) }]] : [];
    }));
    await p.app.set(p.file, ["wheels"], moved);
  })();
}

/** Where the driver looks from; asked only of a car with an interior. */
function cockpitGroup(p: Panel): HTMLElement {
  const { car, model } = p;
  const wheel = Object.keys(car.parts).filter((name) => car.parts[name] === "steering_wheel").map((name) => model?.parts.get(name)).filter((part) => !!part);
  const place = (): Triple => {
    // The eyes are above the steering wheel and an arm's length behind it.
    const at = wheel.length ? model!.box(wheel).getCenter(new Vector3()).toArray() : [0.36, 0.75, 0.2];
    return [round(at[0]!, 3), round(at[1]! + 0.3, 3), round(at[2]! - 0.55, 3)];
  };
  const set = (value: unknown) => void p.app.set(p.file, ["eye"], value);
  return group(t("cars.cockpit"),
    ...(car.eye ? [
      tripleField({ key: "eye", label: t("cars.eye"), unit: "m", value: car.eye, step: 0.01, change: set }),
      buttons(button(t("cars.eyeLook"), () => p.lookFrom(car.eye!), { icon: "eye" }), button(t("cars.eyeRemove"), () => set(null), { icon: "trash-2" })),
    ] : [
      h("p.note", {}, t("cars.eyeNote")),
      buttons(button(t("cars.eyePlace"), () => set(place()), { icon: "eye", key: "eye.place" })),
    ]));
}

function wheelsGroup(p: Panel): HTMLElement {
  const { wheels } = p.car;
  const all = WHEELS.every((name) => wheels[name]);
  const between = (a: WheelName, b: WheelName, axis: 0 | 2) => Math.abs(wheels[a]!.centre[axis] - wheels[b]!.centre[axis]);
  return group(t("cars.wheels"),
    h("ul.picks", {}, ...WHEELS.map((name) => h("li", {}, h(`button.pick${wheels[name] ? "" : ".absent"}`, {
      type: "button", "data-key": `wheel.${name}`, disabled: !wheels[name], onclick: () => p.app.select("cars", `${p.id}/wheel/${name}`),
    }, icon("disc-3"), h("span", {}, t(`cars.wheel.${name}`)), h("em", {}, wheels[name] ? `${number(wheels[name].radius * 2000)} mm` : t("cars.notMarked")))))),
    ...(all ? [h("div.pair", {}, fact(t("cars.wheelbase"), `${number(between("fl", "rl", 2), 3)} m`), fact(t("cars.track"), `${number(between("fl", "fr", 0), 3)} m`)), ...likeStance(p, between("fl", "rl", 2))]
      : [h("p.note", {}, t("cars.wheelsNote")), p.model && buttons(button(t("cars.findWheels"), () => void p.work("cars.findingWheels", "find_wheels", { car: p.id }), { icon: "search", key: "wheels.find" }))]));
}

/** The car drives with the wheels of the game's car, so both show. */
function likeStance(p: Panel, wheelbase: number): Child[] {
  const like = gameCar(p.car.car.like);
  if (!like?.wheelbase) return [];
  const values = { car: like.name, wheelbase: number(like.wheelbase / 1000, 3), track: number(like.track[0] / 1000, 3) };
  const far = Math.abs(wheelbase * 1000 - like.wheelbase) > like.wheelbase * 0.1;
  return [h("p.note", {}, t("cars.likeStance", values)), far && h("p.wrong", {}, t("cars.likeFar"))];
}

/** How the game's lists of cars show this colour; it takes the finished car, so it is made only when asked for. */
async function listPicture(p: Panel, colour: number): Promise<void> {
  const done = await p.work<{ data: string; finished: boolean }>("cars.picturing", "render_car", { car: p.id, from: "list", colour: colour + 1 });
  if (!done) return;
  const dialog = h("dialog.list-picture", {}, h("form", { method: "dialog" },
    h("h2", {}, icon("image"), p.car.colours[colour]!.name),
    h("img", { src: `data:image/png;base64,${done.data}`, alt: t("cars.listPicture") }),
    h("p.note", {}, t(done.finished ? "cars.listPictureNote" : "cars.listPictureEarly")),
    buttons(h("button.main", { type: "submit" }, t("close")))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

function coloursGroup(p: Panel): HTMLElement {
  const { colours } = p.car;
  const set = (key: (string | number)[]) => (value: unknown) => void p.app.set(p.file, ["colours", ...key], value);
  const at = Math.min(p.colour, colours.length - 1);
  const one = colours[at];
  const wanted = p.car.car.replaces ? gameCar(p.car.car.like)?.colours : undefined;
  return group(t("cars.colours"),
    h("div.swatches", { role: "listbox", "aria-label": t("cars.colours") }, ...colours.map((colour, n) => {
      const swatch = h("button.swatch", {
        type: "button", role: "option", title: colour.name, "aria-label": colour.name, "aria-selected": String(n === at), "data-key": `colour.${n}`, onclick: () => p.showColour(n),
      });
      swatch.style.background = colour.colour.slice(0, 7);
      return swatch;
    }), colours.length < 32 && h("button.swatch.new", {
      type: "button", title: t("cars.addColour"), "aria-label": t("cars.addColour"), "data-key": "colour.new",
      onclick: () => {
        const replace = colours.length === 1 && isUntouchedStandard(colours[0]!);
        const next = { name: t("cars.newColour", { n: replace ? 1 : colours.length + 1 }), colour: one?.colour ?? "#b4141e", metallic: one?.metallic ?? 0.3 };
        if (replace) {
          void p.app.set(p.file, ["colours", 0], next).then((done) => done && p.showColour(0));
        } else {
          void p.app.set(p.file, colours.length ? ["colours", colours.length] : ["colours"], colours.length ? next : [next]).then((done) => done && p.showColour(colours.length));
        }
      },
    }, icon("plus"))),
    wanted !== undefined && wanted !== colours.length && h("p.wrong", {}, t("cars.coloursWanted", { car: gameCar(p.car.car.like)!.name, n: wanted })),
    ...(one ? [
      textField({ key: "colour.name", label: t("cars.name"), value: one.name, change: (value) => value && set([at, "name"])(value) }),
      colourField({ key: "colour.colour", label: t("cars.colour"), value: one.colour, change: set([at, "colour"]) }),
      slideField({ key: "colour.metallic", label: t("cars.metallic"), value: one.metallic, change: set([at, "metallic"]) }),
      slideField({ key: "colour.pearl", label: t("cars.pearl"), value: one.pearl, change: set([at, "pearl"]) }),
      one.pearl > 0 && colourField({ key: "colour.pearl_colour", label: t("cars.pearlColour"), value: one.pearl_colour ?? "#4060c0", change: set([at, "pearl_colour"]) }),
      buttons(p.model && button(t("cars.listPicture"), () => void listPicture(p, at), { icon: "image", key: "colour.list" }), button(t("cars.removeColour"), () => {
        p.showColour(Math.max(0, at - 1));
        set([at])(null);
      }, { icon: "trash-2" })),
    ] : [h("p.note", {}, t("cars.coloursNote"))]));
}

export function partPanel(p: Panel, part: Part): HTMLElement[] {
  const names = p.selected.length ? p.selected : [part.name];
  const parts = names.map((name) => p.model!.parts.get(name)!);
  const kinds = new Set(names.map((name) => p.car.parts[name] ?? "body"));
  const setKind = (kind: string) => p.app.run("mark_parts", { car: p.id, parts: names, kind });
  const split = (by: string) => p.work("cars.splitting", "split_part", { car: p.id, part: part.name, by });
  const markWheel = async (name: WheelName) => {
    const box = p.model!.box(parts);
    const [x, y, z] = [box.min.x + box.max.x, box.min.y + box.max.y, box.min.z + box.max.z].map((v) => v / 2);
    const wheel: Wheel = {
      centre: [round(x!), round(y!), round(z!)],
      radius: round(Math.max(box.max.y - box.min.y, box.max.z - box.min.z) / 2),
      width: round(box.max.x - box.min.x),
      parts: names,
    };
    await p.app.set(p.file, ["wheels", name], wheel);
  };
  const rows = [
    group(names.length === 1 ? part.name : t("cars.partsChosen", { n: names.length }),
      chooseField({
        key: "part.kind", label: t("cars.kind"), value: kinds.size === 1 ? [...kinds][0]! : "",
        choices: [...(kinds.size > 1 ? [["", t("cars.different")] as [string, string]] : []), ...KINDS.map((kind) => [kind, t(`cars.kind.${kind}`)] as [string, string])],
        change: (kind) => kind && void setKind(kind),
      }),
      fact(t("cars.triangles"), number(parts.reduce((sum, one) => sum + one.triangles, 0))),
      buttons(
        button(t("cars.lookAt"), () => p.lookAt(names), { icon: "crosshair" }),
        part.group && names.length === 1 && button(t("cars.wholeGroup", { group: part.group.name }), () => p.choose(part.group!.parts), { icon: "layers", key: "group" })),
      names.length === 1 && buttons(
        part.materials.length > 1 && button(t("cars.splitMaterial"), () => void split("material"), { icon: "scissors" }),
        button(t("cars.splitPieces"), () => void split("pieces"), { icon: "scissors" }))),
    ...(kinds.size === 1 && p.car.turns[part.name] ? [turnGroup(p, part.name)] : []),
    [...kinds].every((kind) => kind === "body" || kind === "wheel") && group(t("cars.isWheel"),
      h("div.four", {}, ...WHEELS.map((name) => button(t(`cars.wheel.${name}`), () => void markWheel(name), { key: `mark.${name}` }))),
      h("p.note", {}, t("cars.isWheelNote"))),
    group(t("cars.materials"), h("ul.picks", {}, ...[...new Set(parts.flatMap((one) => one.materials))].map((name) =>
      h("li", {}, h("button.pick", { type: "button", onclick: () => p.app.select("cars", `${p.id}/material/${name}`) },
        icon("circle-dot"), h("span", {}, name), p.car.materials[name]?.kind ? h("em", {}, t(`cars.finish.${p.car.materials[name].kind}`)) : null))))),
  ];
  return rows.filter((row) => row !== false);
}

/** How a steering wheel or needle turns. All parts of its kind turn together and share the values. */
function turnGroup(p: Panel, name: string): HTMLElement {
  const kind = p.car.parts[name]!;
  const turn = p.car.turns[name]!;
  const together = Object.keys(p.car.turns).filter((other) => p.car.parts[other] === kind);
  const middle = (): Triple => {
    const box = p.model!.box(together.map((other) => p.model!.parts.get(other)!).filter(Boolean));
    return [(box.min.x + box.max.x) / 2, (box.min.y + box.max.y) / 2, (box.min.z + box.max.z) / 2].map((v) => round(v, 4)) as Triple;
  };
  const set = (wish: Partial<Turn>) => void p.app.set(p.file, ["turns"], { ...p.car.turns, ...Object.fromEntries(together.map((other) => [other, { ...turn, ...wish }])) });
  const pair = (values: [number, number], n: number, value: number) => values.map((old, at) => (at === n ? value : old)) as [number, number];
  const unit = kind === "needle_speed" ? "km/h" : kind === "needle_rpm" ? "rpm" : "";
  // Handles are at the first or second value; dials are at a speed.
  const ends = kind === "steering_wheel" ? [t("cars.turn.right"), t("cars.turn.left")] : [t("cars.turn.from"), t("cars.turn.to")];
  const pivot = turn.pivot ?? middle();
  const slider = h("input", {
    type: "range", min: 0, max: 1, step: 0.01, value: kind === "steering_wheel" ? 0.5 : 0, "data-key": "turn.try",
    oninput: () => p.tryTurn(together, pivot, turn.axis, turn.angles[0] + (turn.angles[1] - turn.angles[0]) * slider.valueAsNumber),
  });
  return group(t("cars.turns"),
    h("label.field", {}, h("span", {}, t("cars.turn.try")), h("span.slide", {}, slider)),
    ...ends.flatMap((label, n) => [h("div.pair", {},
      kind === "steering_wheel" ? fact(label, "") : numberField({ key: `turn.value.${n}`, label, unit, value: turn.values[n], change: (value) => value !== null && set({ values: pair(turn.values, n, value) }) }),
      numberField({ key: `turn.angle.${n}`, label: t("cars.turn.angle"), unit: "°", value: turn.angles[n], step: 1, change: (value) => value !== null && set({ angles: pair(turn.angles, n, value) }) }))]),
    tripleField({ key: "turn.pivot", label: t("cars.turn.pivot"), unit: "m", value: pivot, step: 0.005, digits: 4, change: (value) => set({ pivot: value as Triple }) }),
    tripleField({ key: "turn.axis", label: t("cars.turn.axis"), value: turn.axis, step: 0.05, change: (value) => value.some((v) => v !== 0) && set({ axis: value as Triple }) }),
    h("p.note", {}, t("cars.turn.note")),
    buttons(
      button(t("cars.turn.other"), () => set({ axis: turn.axis.map((v) => -v || 0) as Triple }), { icon: "refresh-cw" }),
      turn.pivot && button(t("cars.turn.middle"), () => set({ pivot: undefined }), { icon: "crosshair" })));
}

export function wheelPanel(p: Panel, name: WheelName): HTMLElement[] {
  const wheel = p.car.wheels[name]!;
  const set = (key: string) => (value: unknown) => value !== null && void p.app.set(p.file, ["wheels", name, key], value);
  const twin = ({ fl: "fr", fr: "fl", rl: "rr", rr: "rl" } as const)[name];
  return [group(t(`cars.wheel.${name}`),
    tripleField({ key: "wheel.centre", label: t("cars.centre"), unit: "m", value: wheel.centre, step: 0.005, change: set("centre") }),
    h("div.pair", {},
      numberField({ key: "wheel.radius", label: t("cars.radius"), value: wheel.radius, unit: "m", step: 0.005, change: set("radius") }),
      numberField({ key: "wheel.width", label: t("cars.width"), value: wheel.width, unit: "m", step: 0.005, change: set("width") })),
    fact(t("cars.parts"), wheel.parts.join(", ") || t("cars.noParts")),
    buttons(
      button(t("cars.mirror", { wheel: t(`cars.wheel.${twin}`) }), () => {
        const { centre, radius, width } = wheel;
        void p.app.set(p.file, ["wheels", twin], { centre: [round(-centre[0], 4), centre[1], centre[2]], radius, width, parts: p.car.wheels[twin]?.parts ?? [] });
      }, { icon: "copy", key: "wheel.mirror" }),
      button(t("cars.removeMark"), () => void p.app.set(p.file, ["wheels", name], null), { icon: "trash-2" })))];
}

export function materialPanel(p: Panel, name: string): HTMLElement[] {
  const wish = p.car.materials[name] ?? {};
  const original = p.model!.original(name)!;
  const set = (key: keyof Material) => (value: unknown) => void p.app.set(p.file, ["materials", name, key], value);
  const paint = wish.kind === "paint" && p.car.colours.length > 0;
  return [group(name,
    chooseField({
      key: "material.kind", label: t("cars.finish"), value: wish.kind ?? "",
      choices: [["", t("cars.asModel")], ...FINISHES.map((kind) => [kind, t(`cars.finish.${kind}`)] as [string, string])], change: (kind) => set("kind")(kind || null),
    }),
    paint ? h("p.note", {}, t("cars.paintNote"))
      : colourField({ key: "material.colour", label: t("cars.colour"), value: wish.colour ?? original.colour, change: set("colour"), input: (colour) => p.tryMaterial(name, { colour }) }),
    slideField({ key: "material.rough", label: t("cars.rough"), value: wish.rough ?? original.rough, change: set("rough"), input: (rough) => p.tryMaterial(name, { rough }) }),
    slideField({ key: "material.metal", label: t("cars.metal"), value: wish.metal ?? original.metal, change: set("metal"), input: (metal) => p.tryMaterial(name, { metal }) }),
    (wish.kind === "light" || wish.glow !== undefined) && slideField({ key: "material.glow", label: t("cars.glow"), value: wish.glow ?? 0, most: 20, change: set("glow"), input: (glow) => p.tryMaterial(name, { glow }) }),
    Object.keys(wish).length > 0 && buttons(button(t("cars.asModel"), () => void p.app.set(p.file, ["materials", name], null), { icon: "undo-2" })))];
}
