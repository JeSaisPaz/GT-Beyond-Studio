// Cars: the model in the 3D view, what its parts are, its wheels, materials, colours and data.
// Selections: `<car>` the car, `<car>/part/<node>`, `<car>/wheel/<fl>`, `<car>/material/<name>`, `<car>/driving`,
// `<car>/sound`, `+brand/<id>`.

import { Vector3 } from "three";

import type { App, Area, CarEntry, OpenArea, Tool, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, checkField, fact, numberField, pathField, textField } from "../../fields.js";
import { has, language, number, t } from "../../i18n.js";
import { Model } from "../../view3d/model.js";
import { View, WHEELS, type Grip, type WheelName } from "../../view3d/view.js";
import type { Triple } from "./car.js";
import { BRAND, brandPanel, drivingPanel, gameCar, idOf, pickGameCar, readGameCars } from "./data.js";
import { soundPanel } from "./sound.js";
import { carPanel, materialPanel, partPanel, wheelPanel, type Panel } from "./panels.js";

const MODEL_TYPES = ["glb", "gltf", "fbx", "obj"];
/** How often the window asks whether Blender sent the model back. */
const BLENDER_EVERY = 1000;

/** The parts of a selection. */
export function read(id: string | null): { car: string; what?: "part" | "wheel" | "material" | "driving" | "sound"; name: string } | null {
  if (!id) return null;
  const [car, what, ...rest] = id.split("/");
  return { car: car!, what: what as "part" | undefined, name: rest.join("/") };
}

/** The names of the parts in the view, for the tree; empty while no model shows. */
let shown: { car: string; model: Model } | null = null;

function tree(app: App): TreeNode[] {
  const brands = app.project.brands.map((entry): TreeNode => ({ id: `${BRAND}/${entry.id}`, label: entry.brand?.name ?? entry.id, icon: "tag", wrong: entry.problems.length > 0 }));
  return [{
    id: "", label: t("cars.title"), icon: "car",
    children: app.project.cars.map((entry) => {
      const node: TreeNode = { id: entry.id, label: entry.car?.car.name ?? entry.id, icon: "car", wrong: entry.problems.length > 0 };
      if (entry.car) node.children = [
        { id: `${entry.id}/driving`, label: t("cars.driving"), icon: "gauge" },
        { id: `${entry.id}/sound`, label: t("cars.sound"), icon: "audio-lines" },
        ...(shown?.car === entry.id ? inside(entry, shown.model) : []),
      ];
      return node;
    }),
  }, ...(brands.length ? [{ id: BRAND, label: t("cars.brands"), icon: "tag", children: brands }] : [])];
}

function inside(entry: CarEntry, model: Model): TreeNode[] {
  const car = entry.car!;
  const wheels = WHEELS.filter((name) => car.wheels[name]);
  return [
    {
      id: `${entry.id}/wheels`, label: t("cars.wheels"), icon: "disc-3", note: `${wheels.length}/4`,
      children: wheels.map((name) => ({ id: `${entry.id}/wheel/${name}`, label: t(`cars.wheel.${name}`), icon: "disc-3" })),
    },
    {
      id: `${entry.id}/parts`, label: t("cars.parts"), icon: "layers", note: String(model.parts.size), closed: true,
      children: [...model.parts.keys()].map((name) => ({
        id: `${entry.id}/part/${name}`, label: name, icon: "box", note: car.parts[name] ? t(`cars.kind.${car.parts[name]}`) : undefined,
      })),
    },
    {
      id: `${entry.id}/materials`, label: t("cars.materials"), icon: "palette", note: String(model.materials.size), closed: true,
      children: [...model.materials.keys()].map((name) => ({
        id: `${entry.id}/material/${name}`, label: name, icon: "circle-dot", note: car.materials[name]?.kind ? t(`cars.finish.${car.materials[name].kind}`) : undefined,
      })),
    },
  ];
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const view = new View(holder);
  void readGameCars(app).then(() => update());
  const over = h("div.over");
  const facts = h("div.facts");
  holder.append(over, facts);
  let loading = "";
  let grip: Grip | null = null;
  let colour = 0;
  /** The car whose model is open in Blender. */
  let inBlender: string | null = null;
  let closed = false;
  let timer = 0;
  /** Parts chosen with Ctrl beside the selected one. */
  let more: string[] = [];

  const entry = (): CarEntry | undefined => {
    const id = read(app.selected("cars"))?.car || shown?.car;
    return app.project.cars.find((car) => car.id === id) ?? app.project.cars[0];
  };
  const file = (id: string) => `cars/${id}/car.toml`;

  /** Reads the model of `car` unless it shows already. */
  async function load(car: CarEntry | undefined): Promise<void> {
    const wanted = car?.model ? `${car.id} ${car.model.size} ${car.model.modified}` : "";
    if (wanted === loading) return;
    loading = wanted;
    if (!car?.model) {
      shown = null;
      view.show(null);
      return;
    }
    app.say(t("cars.loading"));
    try {
      const model = await Model.load(await app.bytes(car.model.file));
      if (wanted !== loading) return model.dispose();
      const other = shown?.car !== car.id;
      shown = { car: car.id, model };
      view.show(model);
      if (car.car) model.dress(car.car, colour);
      if (other) view.home();
      app.say("");
      app.refresh();
      update();
    } catch (error) {
      app.say("");
      shown = null;
      view.show(null);
      app.problems([{ code: "E_MODEL", message: String(error), file: car.model.file }]);
    }
  }

  const context = (car: CarEntry): Panel => ({
    app, car: car.car!, id: car.id, file: file(car.id), model: shown?.car === car.id ? shown.model : null, colour, selected: [...more],
    showColour(place) {
      colour = place;
      shown?.model.dress(car.car!, colour);
      view.draw();
      update();
    },
    tryMaterial(name, wish) {
      const trial = structuredClone(car.car!);
      trial.materials[name] = { ...trial.materials[name], ...wish };
      shown?.model.dress(trial, colour);
      view.draw();
    },
    tryTurn(names, pivot, axis, degrees) {
      view.mark([]);
      for (const name of names) shown?.model.turn(name, pivot, axis, degrees);
      view.draw();
    },
    lookFrom: (eye) => view.hands.from(eye),
    lookAt: (names) => view.fit(names.map((name) => shown!.model.parts.get(name)!)),
    choose(names) {
      more = names;
      app.select("cars", `${car.id}/part/${names.at(-1)}`);
    },
    work,
    redraw: () => update(),
  });

  /** Runs a tool on the model; it may take a while. */
  async function work<T>(say: string, name: string, fields: object): Promise<T | null> {
    app.say(t(say));
    const done = await app.run<T>(name, fields);
    app.say("");
    return done;
  }

  async function repair(car: string): Promise<void> {
    const done = await work<{ report: Record<string, number> }>("cars.repairing", "repair_model", { car });
    if (!done) return;
    const found = Object.entries(done.report).filter(([, count]) => count > 0);
    app.problems(found.length === 0 ? [{ code: "", message: t("cars.repair.nothing"), severity: "good" }]
      : found.map(([what, count]) => ({ code: "", message: t(`cars.repair.${what}`, { n: count }), severity: "good" })));
  }

  async function simpler(car: string): Promise<void> {
    if (await work("cars.simplifying", "make_simpler_versions", { car })) app.problems([{ code: "", message: t("cars.simplerDone"), severity: "good" }]);
  }

  async function blender(car: string): Promise<void> {
    if (await app.run("open_in_blender", { car })) {
      inBlender = car;
      app.say(t("cars.inBlender"));
      app.refresh();
      look(BLENDER_EVERY);
    }
  }

  /** Whether Blender has a model of the Studio, sent one back or was closed. */
  function look(after: number): void {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void (async () => {
      const state = await app.ask<{ car: string | null; files?: string[] }>("blender_state");
      if (closed) return;
      const before = inBlender;
      if (!state.ok) app.problems(state.problems);
      inBlender = state.ok ? state.value!.car : inBlender;
      if (inBlender) look(BLENDER_EVERY);
      if (inBlender !== before) {
        app.say(inBlender ? t("cars.inBlender") : "");
        app.refresh();
      }
    })(), after);
  }

  function update(): void {
    const car = entry();
    const what = read(app.selected("cars"));
    void load(car);
    over.replaceChildren(...(car ? (car.model ? [] : [noModel(app, car)]) : [noCar(app)]));
    if (!car) {
      facts.textContent = "";
      return panel.replaceChildren();
    }
    if (!car.car) return panel.replaceChildren(h("p.note", {}, t("cars.broken", { file: file(car.id) })), ...car.problems.map((p) => h("p.wrong", {}, p.message)));

    const model = shown?.car === car.id ? shown.model : null;
    if (what?.what !== "part") more = [];
    else if (!more.includes(what.name)) more = [what.name];
    if (model) {
      model.dress(car.car, colour);
      const { id, car: read } = car;
      void model.readDesign(read, colour, (file) => app.bytes(`cars/${id}/${file}`)).then((more) => {
        if (!more || shown?.model !== model) return;
        model.dress(read, colour);
        view.draw();
      }, (error) => app.problems([{ code: "E_MODEL", message: String(error), severity: "warning" }]));
      view.mark(what?.what === "part" ? more : what?.what === "material" ? [...model.parts.values()].filter((p) => p.materials.includes(what.name)).map((p) => p.name) : []);
    }
    const wheel = what?.what === "wheel" ? (what.name as WheelName) : null;
    view.wheels(car.car.wheels, wheel);
    const turn = what?.what === "part" ? car.car.turns[what.name] : undefined;
    view.axle(turn && model ? { axis: turn.axis, at: turn.pivot ?? model.box([model.parts.get(what!.name)!]).getCenter(new Vector3()).toArray() } : null);
    view.handles(grip && (wheel && car.car.wheels[wheel] ? wheel : model && !wheel ? "model" : null), wheel ? "translate" : grip ?? "translate");
    facts.textContent = model ? t("cars.facts", { triangles: model.triangles.toLocaleString(language()), parts: model.parts.size }) : "";

    const here = context(car);
    const brand = what?.car === BRAND && app.project.brands.find((entry) => entry.id === app.selected("cars")!.slice(BRAND.length + 1));
    const rows = brand ? brandPanel(app, brand)
      : what?.what === "driving" ? drivingPanel(here)
      : what?.what === "sound" ? soundPanel(here)
      : wheel && car.car.wheels[wheel] ? wheelPanel(here, wheel)
      : what?.what === "part" && model?.parts.has(what.name) ? partPanel(here, model.parts.get(what.name)!)
      : what?.what === "material" && model?.materials.has(what.name) ? materialPanel(here, what.name)
      : carPanel(here);
    fill(panel, ...rows);
  }

  view.onPick = (picked) => {
    const car = entry();
    if (!car) return;
    if (!picked) return app.select("cars", car.id);
    if ("wheel" in picked) return app.select("cars", `${car.id}/wheel/${picked.wheel}`);
    if (picked.again && read(app.selected("cars"))?.what === "part") {
      more = more.includes(picked.part) ? more.filter((name) => name !== picked.part) : [...more, picked.part];
      const last = more.at(-1);
      return app.select("cars", last ? `${car.id}/part/${last}` : car.id);
    }
    more = [picked.part];
    app.select("cars", `${car.id}/part/${picked.part}`);
  };

  view.onMoved = (held) => {
    const car = entry();
    if (!car) return;
    const round = (value: number, digits = 4) => Number(value.toFixed(digits));
    const place = held.position.toArray().map((v) => round(v)) as Triple;
    const wheel = held.userData.wheel as WheelName | undefined;
    if (wheel) return void app.set(file(car.id), ["wheels", wheel, "centre"], place);
    const turn = [held.rotation.x, held.rotation.y, held.rotation.z].map((v) => round((v * 180) / Math.PI, 2));
    // The handle in the middle scales alike in every direction; one of an axis counts for all three.
    const old = car.car!.fit.scale;
    const scale = round(held.scale.toArray().reduce((far, s) => (Math.abs(s - old) > Math.abs(far - old) ? s : far), old), 6);
    void app.set(file(car.id), ["fit"], { scale: Math.max(scale, 0.0001), turn, move: place });
  };

  // Blender stays open when a project is closed.
  look(0);

  const names = () => view.names((side) => t(`cars.side.${side}`));
  let named = "";
  void document.fonts.ready.then(names);

  const hold = (next: Grip) => () => {
    grip = grip === next ? null : next;
    app.refresh();
    update();
  };

  return {
    update() {
      if (named !== language()) {
        named = language();
        names();
      }
      update();
    },
    tools(): Tool[] {
      const car = entry();
      const none = !car?.model;
      return [
        { id: "add", icon: "plus", label: t("cars.add"), run: () => void addDialog(app) },
        { id: "import", icon: "import", label: t("cars.import"), disabled: !car, run: () => void importModel(app, car!.id) },
        { id: "setup", icon: "wand-sparkles", label: t("cars.setUp"), disabled: none, run: () => void setUpCar(app, car!.id) },
        { id: "repair", icon: "wrench", label: t("cars.repair"), disabled: none, run: () => void repair(car!.id) },
        { id: "simpler", icon: "layers", label: t("cars.simpler"), disabled: none, run: () => void simpler(car!.id) },
        { id: "blender", icon: "external-link", label: t("cars.blender"), disabled: none || inBlender !== null, run: () => void blender(car!.id) },
        { id: "move", icon: "move", label: t("cars.move"), on: grip === "translate", disabled: none, apart: true, run: hold("translate") },
        { id: "turn", icon: "rotate-3d", label: t("cars.turn"), on: grip === "rotate", disabled: none, run: hold("rotate") },
        { id: "scale", icon: "scaling", label: t("cars.scale"), on: grip === "scale", disabled: none, run: hold("scale") },
        { id: "home", icon: "house", label: t("cars.home"), apart: true, run: () => view.home() },
      ];
    },
    close() {
      closed = true;
      window.clearTimeout(timer);
      view.close();
      shown = null;
    },
  };
}

async function importModel(app: App, car: string, source?: string | null): Promise<void> {
  source ??= await app.choose({ kind: "file", title: t("cars.import"), types: MODEL_TYPES });
  if (!source) return;
  app.say(t("cars.importing"));
  const done = await app.run<{ report: Report }>("import_model", { car, source });
  app.say("");
  if (done) reportDialog(app, car, done.report);
}

interface Report {
  triangles: number;
  parts: unknown[];
  materials: string[];
  pictures: unknown[];
  size: [width: number, height: number, length: number];
  changes: { code: string; message: string }[];
  missing: { code: string; message: string }[];
}

interface SetUpDone { colour?: string; note?: string }

/** Sets the car up and tells the author about the Standard colour it starts with. */
async function setUpCar(app: App, car: string): Promise<void> {
  app.say(t("cars.settingUp"));
  const done = await app.run<SetUpDone>("set_up_car", { car });
  app.say("");
  if (done?.colour) app.problems([{ code: "", message: t("cars.setUpColour", { name: done.colour }), severity: "good" }]);
}

/** What came in, what was changed, and the next step. */
function reportDialog(app: App, car: string, report: Report): void {
  const [width, height, length] = report.size.map((side) => number(side, 2));
  const say = (note: { code: string; message: string }) => h("li", {}, has(`cars.note.${note.code}`) ? t(`cars.note.${note.code}`) : note.message);
  const dialog = h("dialog.report", {}, h("form", { method: "dialog" },
    h("h2", {}, icon("box"), t("cars.imported")),
    h("div.numbers", {},
      fact(t("cars.triangles"), number(report.triangles)), fact(t("cars.parts"), number(report.parts.length)),
      fact(t("cars.materials"), number(report.materials.length)), fact(t("cars.pictures"), number(report.pictures.length)),
      fact(t("cars.size"), `${length} × ${width} × ${height} m`)),
    report.missing.length > 0 && h("section", {}, h("h3", {}, t("cars.missing")), h("ul.notes", {}, ...report.missing.map(say))),
    report.changes.length > 0 && h("section", {}, h("h3", {}, t("cars.changed")), h("ul.notes", {}, ...report.changes.map(say))),
    h("p.note", {}, t("cars.setUpNote")),
    buttons(
      h("button.main", { type: "button", "data-key": "setup", onclick: () => {
        dialog.close();
        void setUpCar(app, car);
      } }, t("cars.setUp")),
      button(t("close"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

function noModel(app: App, car: CarEntry): HTMLElement {
  return h("div.empty", {}, h("p", {}, t("cars.noModel", { name: car.car?.car.name ?? car.id })),
    button(t("cars.import"), () => void importModel(app, car.id), { kind: "main", icon: "import" }), h("p.note", {}, t("cars.dropHere")));
}

function noCar(app: App): HTMLElement {
  return h("div.empty", {}, h("p", {}, t("cars.none")), button(t("cars.add"), () => void addDialog(app), { kind: "main", icon: "plus" }));
}

async function addDialog(app: App, source?: string): Promise<void> {
  const wish = { name: "", id: "", like: "", model: source ?? "", copy: false, price: null as number | null, year: null as number | null };
  const carId = () => wish.id || idOf(wish.name, "car");
  const likeLabel = h("span", {}, t("championships.chooseCar"));
  const likeButton = h("button.pick", {
    type: "button", "data-key": "like",
    onclick: () => void pickGameCar(app, wish.like || null).then((id) => {
      if (!id) return;
      wish.like = id;
      likeLabel.textContent = gameCar(id)?.name ?? id;
    }),
  }, icon("car"), likeLabel);
  const dialog = h("dialog.add-car", {}, h("form", {
    onsubmit: (event: Event) => {
      event.preventDefault();
      if (!wish.like) {
        app.problems([{ code: "", message: t("cars.likeNote"), severity: "warning" }]);
        return;
      }
      void (async () => {
        const id = carId();
        dialog.close();
        app.say(t("cars.adding"));
        const fields: Record<string, unknown> = { id, name: wish.name, like: wish.like };
        if (wish.price !== null) fields.price = wish.price;
        if (wish.year !== null) fields.year = wish.year;
        const done = await (wish.copy ? app.run("add_game_car", { id, name: wish.name, from: wish.like }) : app.run("add_car", fields));
        app.say("");
        if (!done) return;
        app.select("cars", id);
        if (wish.model && !wish.copy) await importModel(app, id, wish.model);
      })();
    },
  },
  h("h2", {}, icon("car"), t("cars.add")),
  textField({ key: "name", label: t("cars.name"), change: (value) => {
    wish.name = value ?? "";
    dialog.querySelector<HTMLInputElement>("[data-key=id]")!.placeholder = carId();
  } }),
  textField({ key: "id", label: t("cars.id"), change: (value) => (wish.id = value ?? "") }),
  h("p.note", {}, t("cars.idNote")),
  h("div.field", {}, h("span", {}, t("cars.like")), likeButton),
  h("p.note", {}, t("cars.likeNote")),
  h("div.pair.new-car-only", {},
    numberField({ key: "price", label: t("cars.price"), unit: "Cr.", step: 100, change: (value) => (wish.price = value ?? null) }),
    numberField({ key: "year", label: t("cars.year"), step: 1, digits: 0, change: (value) => (wish.year = value ?? null) })),
  !source && checkField({ key: "copy", label: t("cars.copy"), value: false, change: (on) => {
    wish.copy = on;
    dialog.querySelector<HTMLElement>(".field.path")!.hidden = on;
    dialog.querySelector<HTMLElement>(".new-car-only")!.hidden = on;
    dialog.querySelector<HTMLElement>(".copied")!.hidden = !on;
  } }),
  h("p.note.copied", { hidden: true }, t("cars.copyNote")),
  pathField({ key: "model", label: t("cars.model"), value: wish.model, absent: t("cars.modelLater"), pick: () => app.choose({ kind: "file", title: t("cars.import"), types: MODEL_TYPES }), change: (value) => (wish.model = value ?? "") }),
  buttons(h("button.main", { type: "submit", "data-key": "add" }, t("cars.add")), button(t("cancel"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

export const cars: Area = {
  id: "cars",
  icon: "car",
  tree,
  open,
  drop(app, paths) {
    const model = paths.find((path) => MODEL_TYPES.some((type) => path.toLowerCase().endsWith(`.${type}`)));
    if (!model) return;
    const car = read(app.selected("cars"))?.car || shown?.car || app.project.cars[0]?.id;
    if (car) void importModel(app, car, model);
    else void addDialog(app, model);
  },
};
