// Liveries: the player's own cars of the game, or of mods in it, painted. The mod holds the layers; the view shows the car
// from the game that is installed here. Selections: `<id>` a livery.

import type { App, Area, LiveryEntry, OpenArea, Tool, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, checkField, colourField, fact, group, textField } from "../../fields.js";
import { language, problemText, t } from "../../i18n.js";
import { fromBase64, type Problem } from "../../bridge.js";
import { showPicture } from "../../shell/picture.js";
import { settingsDialog } from "../../shell/settings.js";
import { Model } from "../../view3d/model.js";
import { View } from "../../view3d/view.js";
import type { CarFile } from "../cars/car.js";
import { modOf, paintNotes, type OverOneColour } from "./notes.js";
import { pickGameCar, type GameCar } from "../cars/data.js";
import { layerTools, type LayerTools, type Subject } from "../paint/tools.js";

const FOLDER = "liveries/";
/** What `add_livery_picture` makes a PNG of. */
const TYPES = ["png", "jpg", "jpeg", "svg"];

let painter: LayerTools | null = null;
/** The cars that can be painted, or why there are none. */
let cars: { list: GameCar[] } | { problem: Problem } | null = null;

const carOf = (id: string): GameCar | null => (cars && "list" in cars && cars.list.find((car) => car.id === id)) || null;
const carName = (id: string): string => carOf(id)?.name ?? id;
/** Of a car of a mod the list says the mod's name as its maker. */
const modName = (car: string): string => carOf(car)?.maker ?? modOf(car)!;

async function readCars(app: App): Promise<void> {
  if (cars && "list" in cars) return;
  const found = await app.ask<GameCar[]>("list_paintable_cars");
  cars = found.ok && found.value ? { list: found.value } : { problem: found.problems[0]! };
}

function tree(app: App): TreeNode[] {
  return [{
    id: "", label: t("liveries.title"), icon: "spray-can",
    children: app.project.liveries.map((entry) => ({
      id: entry.id, label: entry.livery?.name ?? entry.id, icon: "spray-can", wrong: entry.problems.length > 0,
      note: entry.livery ? carName(entry.livery.car) : undefined,
    })),
  }];
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const view = new View(holder);
  const over = h("div.over");
  const facts = h("div.facts");
  holder.append(over, facts);

  /** The car in the view: it stays for another livery of the same car. */
  let shown: { key: string; model: Model; car: CarFile; over_one_colour: OverOneColour; car_sha256: string; changed: boolean } | null = null;
  let loading = "";
  /** Why the car of the chosen livery cannot be shown. */
  let failed: Problem | null = null;
  let current = "";
  let named = "";
  let closed = false;

  const entryOf = (): LiveryEntry | undefined =>
    app.project.liveries.find((entry) => entry.id === app.selected("liveries")) ?? app.project.liveries.find((entry) => entry.id === current) ?? app.project.liveries[0];
  const keyOf = (entry: LiveryEntry) => `${entry.livery?.car} ${entry.livery?.car_sha256}`;

  function subject(): Subject | null {
    const entry = entryOf();
    if (!entry?.livery) return null;
    const { livery } = entry;
    const here = shown?.key === keyOf(entry) ? shown : null;
    const paint = { name: livery.name, colour: livery.base, metallic: 0, pearl: 0 };
    return {
      name: { livery: entry.id }, file: `${FOLDER}${entry.id}.toml`, list: ["layer"], layers: livery.layer ?? [],
      car: { ...(here?.car ?? { materials: {} }), colours: [paint] } as CarFile, colour: 0, model: here?.model ?? null, types: TYPES,
      pictures: app.project.files.map((one) => one.file).filter((file) => file.startsWith(FOLDER) && /\.png$/i.test(file)).sort(),
    };
  }

  const tools = layerTools(app, view, {
    subject, update: () => update(),
    bring: async (source) => (await app.run<{ file: string }>("add_livery_picture", { source }))?.file ?? null,
  });

  /** Asks the installed game for the car, unless it is in the view. */
  async function load(entry: LiveryEntry): Promise<void> {
    const key = keyOf(entry);
    if (key === loading) return;
    loading = key;
    failed = null;
    shown = null;
    view.show(null);
    app.say(t("liveries.loading"));
    const reply = await app.ask<{ model: string; car: CarFile; over_one_colour: OverOneColour; car_sha256: string; changed: boolean }>("show_livery", { livery: entry.id });
    const model = reply.value ? await Model.load(fromBase64(reply.value.model)) : null;
    if (closed || key !== loading) return model?.dispose();
    app.say("");
    if (model) {
      const { car, over_one_colour, car_sha256, changed } = reply.value!;
      shown = { key, model, car, over_one_colour, car_sha256, changed };
      view.show(model);
      view.home();
    } else failed = reply.problems[0]!;
    app.refresh();
    update();
  }

  /** Its mod may change the car once more after it was shown: then it is shown anew, and nothing is said of it. */
  async function accept(livery: string, car_sha256: string): Promise<void> {
    if (await app.run("accept_livery_car", { livery, car_sha256 })) return;
    loading = "";
    update();
  }

  /** Again, after the settings may have named another game. */
  async function again(): Promise<void> {
    await settingsDialog();
    cars = null;
    loading = "";
    await readCars(app);
    app.refresh();
    update();
  }

  const reason = (problem: Problem): HTMLElement[] => [
    h("p", {}, problemText(problem)), button(t("settings"), () => void again(), { icon: "settings", key: "settings" }),
  ];

  async function add(): Promise<void> {
    await readCars(app);
    update();
    if (cars && "list" in cars) addDialog(app, cars.list);
  }

  /** The game has a simpler model in races, and the view shows the one of the menus. */
  async function race(livery: string): Promise<void> {
    app.say(t("liveries.racing"));
    const made = await app.ask<{ data: string }>("render_livery", { livery, race: true });
    app.say("");
    if (!made.ok) app.problems(made.problems);
    else if (!closed) showPicture(made.value!.data, t("liveries.race"));
  }

  function drawOver(entry: LiveryEntry | undefined): void {
    const nothing = !entry && [
      h("h2", {}, t("liveries.none")), h("p", {}, t("liveries.noneNote")),
      ...(cars && "problem" in cars ? reason(cars.problem) : [button(t("liveries.add"), () => void add(), { kind: "main", icon: "plus", key: "livery.add" })]),
    ];
    const rows = nothing || (failed && reason(failed));
    over.replaceChildren(...(rows ? [h("div.empty.livery-empty", {}, ...rows)] : []));
  }

  function update(): void {
    if (named !== language()) {
      named = language();
      view.names((side) => t(`cars.side.${side}`));
    }
    const entry = entryOf();
    if (current !== entry?.id) tools.reset();
    current = entry?.id ?? "";
    if (!entry?.livery) {
      if (loading) app.say("");
      loading = "";
      failed = shown = null;
      view.show(null);
      view.frameOf(null);
    }
    drawOver(entry);
    facts.textContent = "";
    if (!entry) return panel.replaceChildren();
    const { livery } = entry;
    if (!livery) return fill(panel, broken(app, entry));
    void load(entry);
    const file = `${FOLDER}${entry.id}.toml`;
    const own = livery.over_original !== false;
    const paint = (colour?: string) => void app.run("paint_livery", { livery: entry.id, paint: colour });
    fill(panel,
      group(t("liveries.livery"),
        textField({ key: "livery.name", label: t("liveries.name"), value: livery.name, change: (name) => name && void app.set(file, ["name"], name) }),
        fact(t("liveries.car"), carName(livery.car)),
        h("p.note", {}, t("liveries.soldNote", { car: carName(livery.car), name: livery.name })),
        ...(modOf(livery.car) ? [h("p.note", {}, t("liveries.modNote", { mod: modName(livery.car) }))] : []),
        ...(shown?.key === keyOf(entry) && shown.changed ? changedNote(modName(livery.car), accept.bind(null, entry.id, shown.car_sha256)) : []),
        buttons(
          button(t("liveries.test"), () => app.select("test", ""), { icon: "play", key: "livery.test" }),
          button(t("liveries.race"), () => void race(entry.id), { icon: "flag", key: "livery.race" }),
          removeButton(app, entry.id))),
      group(t("paint.paint"),
        colourField({ key: "livery.base", label: t("paint.paintColour"), value: livery.base, change: paint, input: (colour) => tools.preview({ paint: colour }) }),
        checkField({ key: "livery.own", label: t("liveries.own"), value: own, change: (keep) => paint(keep ? undefined : livery.base) }),
        ...paintNotes(own, shown?.key === keyOf(entry) ? shown.over_one_colour : null).map((note) => h("p.note", {}, t(note)))),
      ...tools.panel({ name: t("paint.layer.base"), colour: livery.base }));
    tools.show();
  }

  void document.fonts.ready.then(() => view.names((side) => t(`cars.side.${side}`)));
  void readCars(app).then(() => {
    if (closed) return;
    app.refresh();
    update();
  });
  painter = tools;
  return {
    update,
    tools: (): Tool[] => [{ id: "add-livery", icon: "plus", label: t("liveries.add"), run: () => void add() }, ...tools.buttons()],
    close() {
      closed = true;
      painter = null;
      tools.close();
      view.close();
    },
  };
}

const removeButton = (app: App, livery: string): HTMLElement =>
  button(t("liveries.remove"), () => void remove(app, livery), { icon: "trash-2", key: `livery.remove.${livery}` });

/** The last livery for the cars of a mod leaves that mod needed: whether it stays so is for the author to say. */
async function remove(app: App, livery: string): Promise<void> {
  const done = await app.run<{ still_needs?: { mod: string; name: string; others: string[] } }>("remove_livery", { livery });
  if (!done?.still_needs) return;
  const { name, others } = done.still_needs;
  const dialog = h("dialog.still-needs", {}, h("form", {},
    h("h2", {}, icon("spray-can"), t("liveries.stillNeeds", { mod: name })),
    h("p.note", {}, t("liveries.stillNeedsNote", { mod: name })),
    buttons(
      button(t("liveries.needNoMore"), () => {
        dialog.close();
        void app.set("mod.toml", ["depends"], others);
      }, { kind: "main", key: "livery.need-no-more" }),
      button(t("liveries.needStill"), () => dialog.close(), { key: "livery.need-still" }))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

/** The car's mod changed it since the livery was made; the author looks whether it still fits, and says so. */
export const changedNote = (mod: string, accept: () => unknown): HTMLElement[] => [
  h("p.wrong", {}, t("liveries.changedNote", { mod })),
  buttons(button(t("liveries.changedKeep"), () => void accept(), { icon: "check", key: "livery.accept" })),
];

/** What the properties show of a livery whose file has a mistake. */
export const broken = (app: App, entry: LiveryEntry): HTMLElement =>
  group(t("liveries.livery"),
    h("p.note", {}, t("cars.broken", { file: `${FOLDER}${entry.id}.toml` })), ...entry.problems.map((p) => h("p.wrong", {}, problemText(p))),
    buttons(removeButton(app, entry.id)));

/** Which car, and what the livery is called. */
function addDialog(app: App, list: GameCar[]): void {
  const wish = { car: "", name: "" };
  const label = h("span", {}, t("championships.chooseCar"));
  const picture = h("img.livery-car", { alt: "", hidden: true });
  const make = h("button.main", { type: "submit", "data-key": "add", disabled: true }, t("liveries.add"));
  const ready = () => (make.disabled = !wish.car || !wish.name);
  const choose = async () => {
    const id = await pickGameCar(app, wish.car || null, list);
    if (!id) return;
    wish.car = id;
    label.textContent = list.find((car) => car.id === id)!.name;
    ready();
    dialog.querySelector<HTMLInputElement>("[data-key='livery.name']")!.focus();
    const seen = await app.ask<{ data?: string }>("car_picture", { car: id });
    if (wish.car !== id) return;
    picture.hidden = !seen.value?.data;
    if (seen.value?.data) picture.src = `data:image/png;base64,${seen.value.data}`;
  };
  const name = textField({ key: "livery.name", label: t("liveries.name"), change: (value) => (wish.name = value ?? "") });
  name.querySelector("input")!.addEventListener("input", (event) => {
    wish.name = (event.target as HTMLInputElement).value.trim();
    ready();
  });
  const dialog = h("dialog.add-car", {}, h("form", {
    onsubmit: (event: Event) => {
      event.preventDefault();
      dialog.close();
      app.say(t("liveries.loading"));
      void app.run<{ livery: string }>("add_livery", wish).then((done) => {
        app.say("");
        if (!done) return;
        app.select("liveries", done.livery);
        // What comes next; the dialog left the focus nowhere.
        document.querySelector<HTMLElement>(".panel[data-area=liveries] [data-key='livery.base']")?.focus({ preventScroll: true });
      });
    },
  },
  h("h2", {}, icon("spray-can"), t("liveries.add")),
  h("div.field", {}, h("span", {}, t("liveries.car")), h("button.pick", { type: "button", "data-key": "livery.car", onclick: () => void choose() }, icon("car"), label)),
  picture, name,
  h("p.note", {}, t("liveries.addNote")),
  buttons(make, button(t("cancel"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  void choose();
}

export const liveries: Area = {
  id: "liveries",
  icon: "spray-can",
  tree,
  open,
  look: readCars,
  async drop(_, paths) {
    for (const path of paths) await painter?.drop(path);
  },
};
