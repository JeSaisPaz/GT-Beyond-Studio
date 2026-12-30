// Paint: the colours of a car and their designs in the 3D view.
// Selections: `<car>` a car, `<car>/<n>` its colour at place n from 0.

import type { App, Area, CarEntry, OpenArea, Tool, TreeNode } from "../../app.js";
import { fromBase64, type Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { language, t } from "../../i18n.js";
import { Model } from "../../view3d/model.js";
import { View } from "../../view3d/view.js";
import { firstOwnColourIndex } from "../cars/car.js";
import { colourPanel } from "./panels.js";
import { layerTools, type LayerTools, type Subject } from "./tools.js";

/** New colours in turn, so the row does not stay pale. */
const PALETTE = ["#c8322a", "#2f6fd0", "#e0b23a", "#2e8b57", "#8c4fd6", "#d9dde0", "#202326"];
const PNG = /\.png$/i;

interface Choice {
  car: string;
  colour: number | null;
}

function read(id: string | null): Choice {
  if (!id) return { car: "", colour: null };
  const [car, place] = id.split("/");
  const n = place === undefined || place === "" ? NaN : Number(place);
  return { car: car ?? "", colour: Number.isInteger(n) && n >= 0 ? n : null };
}

function tree(app: App): TreeNode[] {
  return [{
    id: "", label: t("paint.colours"), icon: "palette",
    children: app.project.cars.map((entry): TreeNode => {
      const node: TreeNode = { id: entry.id, label: entry.car?.car.name ?? entry.id, icon: "car", wrong: entry.problems.length > 0 };
      if (entry.car) node.children = entry.car.colours.map((colour, n) => ({
        id: `${entry.id}/${n}`, label: colour.name, icon: "palette", note: colour.layers && colour.layers.length > 0 ? String(colour.layers.length) : undefined,
      }));
      return node;
    }),
  }];
}

/** A name for a dropped picture that is not in the project yet. */
function freePng(app: App, name: string): string {
  const clean = name.replace(/[^A-Za-z0-9._-]+/g, "_").replace(/^_+|_+$/g, "").toLowerCase();
  const stem = (clean.replace(PNG, "") || "sticker").slice(0, 48);
  const used = new Set(app.project.files.map((one) => one.file));
  for (let n = 1; n < 100_000; n++) {
    const target = `pictures/paint/${stem}${n === 1 ? "" : `-${n}`}.png`;
    if (!used.has(target)) return target;
  }
  return `pictures/paint/sticker.png`;
}

let painter: LayerTools | null = null;

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const view = new View(holder);
  const over = h("div.over");
  const facts = h("div.facts.paint-facts");
  const band = h("div.paint-band", { role: "listbox", "aria-label": t("paint.colours") });
  const tip = h("div.paint-tip", { hidden: true });
  holder.append(over, facts, band, tip);

  let loading = "";
  /** `ready` once it is the model that wears what the painter paints. */
  let shown: { car: string; model: Model; ready: boolean; picture: boolean | null } | null = null;
  let current: Choice = { car: "", colour: null };
  let dragColour: number | null = null;
  let closed = false;
  let named = "";
  const prepared = new Set<string>();

  const entryOf = (): CarEntry | undefined => {
    const choice = read(app.selected("paint"));
    return app.project.cars.find((entry) => entry.id === choice.car) ?? app.project.cars[0];
  };

  const colourOf = (entry: CarEntry): number => {
    const choice = read(app.selected("paint"));
    const count = entry.car?.colours.length ?? 0;
    const fallback = current.car === entry.id && current.colour !== null ? current.colour : 0;
    const wanted = choice.car === entry.id && choice.colour !== null ? choice.colour : fallback;
    return Math.max(0, Math.min(Math.max(0, count - 1), wanted));
  };

  function subject(): Subject | null {
    const entry = entryOf();
    if (!entry?.car) return null;
    const colour = colourOf(entry);
    const one = entry.car.colours[colour];
    if (!one) return null;
    return {
      name: { car: entry.id, colour }, file: `cars/${entry.id}/car.toml`, list: ["colours", colour, "layers"],
      layers: (one.layers ?? []).map(({ mirrored, ...layer }) => (mirrored ? { ...layer, mirror: true } : layer)),
      car: entry.car, colour, model: shown?.car === entry.id && shown.ready ? shown.model : null, types: ["png"],
      pictures: app.project.files.map((one) => one.file).filter((file) => PNG.test(file) && !file.startsWith(`cars/${entry.id}/colours/`)).sort(),
    };
  }

  async function bring(source: string): Promise<string | null> {
    const file = freePng(app, source.split(/[\\/]/).pop() ?? "sticker.png");
    return (await app.run("put_file", { file, source })) ? file : null;
  }

  const tools = layerTools(app, view, { subject, bring, update: () => update() });

  async function loadModel(entry: CarEntry): Promise<void> {
    // What is paint decides how it is laid out.
    const key = entry.model ? `${entry.id} ${entry.model.size} ${entry.model.modified} ${JSON.stringify(entry.car?.materials)}` : "";
    if (key === loading) return;
    loading = key;
    if (!entry.model) {
      shown = null;
      view.show(null);
      return;
    }
    app.say(t("paint.loading"));
    try {
      const model = await Model.load(await app.bytes(entry.model.file));
      if (closed || key !== loading) {
        model.dispose();
        return;
      }
      const other = shown?.car !== entry.id;
      shown = { car: entry.id, model, ready: false, picture: null };
      view.show(model);
      if (other) view.home();
      if (entry.car) model.dress(entry.car, colourOf(entry));
      app.say("");
      if (!prepared.has(key)) {
        prepared.add(key);
        app.say(t("paint.preparing"));
        const reply = await app.ask<{ prepared?: boolean }>("prepare_paint", { car: entry.id });
        app.say("");
        if (!reply.ok) app.problems(reply.problems);
        else if (reply.value?.prepared) {
          loading = "";
          await loadModel(entry);
          return;
        }
      }
      if (closed || key !== loading) return;
      const reply = await app.ask<{ model: string | null; picture: boolean | null; problems: Problem[] }>("show_paint", { car: entry.id });
      const laid = reply.value?.model ? await Model.load(fromBase64(reply.value.model)) : null;
      if (closed || key !== loading) return laid?.dispose();
      if (laid) view.show(laid);
      shown = { car: entry.id, model: laid ?? model, ready: true, picture: reply.value?.picture ?? null };
      const problems = reply.value?.problems ?? reply.problems;
      if (problems.length > 0) app.problems(problems);
      app.refresh();
      update();
    } catch (error) {
      app.say("");
      shown = null;
      view.show(null);
      app.problems([{ code: "E_MODEL", message: String(error), file: entry.model.file }]);
    }
  }

  async function addColour(entry: CarEntry): Promise<void> {
    const car = entry.car;
    if (!car) return;
    if (car.colours.length >= 32) return;
    const place = firstOwnColourIndex(car.colours);
    const done = await app.run<{ colour?: number }>("add_colour", { car: entry.id, paint: PALETTE[place % PALETTE.length], metallic: 0.35 });
    if (done) app.select("paint", `${entry.id}/${typeof done.colour === "number" ? done.colour : place}`);
  }

  function renderBand(entry: CarEntry): void {
    const car = entry.car!;
    const swatches = car.colours.map((colour, n) => {
      const swatch = h("button.paint-swatch", {
        type: "button", role: "option", draggable: "true", "data-colour": n,
        title: colour.name, "aria-label": colour.name, "aria-selected": String(n === current.colour),
        onclick: () => app.select("paint", `${entry.id}/${n}`),
        onmouseenter: (event: MouseEvent) => {
          tip.textContent = colour.name;
          tip.hidden = false;
          tip.style.left = `${event.clientX + 12}px`;
          tip.style.top = `${event.clientY + 12}px`;
        },
        onmousemove: (event: MouseEvent) => {
          tip.style.left = `${event.clientX + 12}px`;
          tip.style.top = `${event.clientY + 12}px`;
        },
        onmouseleave: () => (tip.hidden = true),
        ondragstart: (event: DragEvent) => {
          dragColour = n;
          event.dataTransfer?.setData("text/plain", String(n));
          if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
          tip.hidden = true;
        },
        ondragover: (event: DragEvent) => event.preventDefault(),
        ondrop: (event: DragEvent) => {
          event.preventDefault();
          const from = dragColour ?? Number(event.dataTransfer?.getData("text/plain"));
          dragColour = null;
          if (!Number.isInteger(from) || from === n) return;
          void app.run("move_colour", { car: entry.id, colour: from, to: n }).then((done) => {
            if (done) app.select("paint", `${entry.id}/${n}`);
          });
        },
      });
      swatch.style.background = colour.colour.slice(0, 7);
      if ((colour.layers?.length ?? 0) > 0) swatch.append(h("span.paint-design-dot"));
      return swatch;
    });
    const add = car.colours.length < 32
      ? h("button.paint-swatch.new", { type: "button", title: t("paint.addColour"), "aria-label": t("paint.addColour"), onclick: () => void addColour(entry) }, icon("plus"))
      : null;
    fill(band, ...swatches, add);
  }

  function emptyOver(text: string, action?: HTMLElement): void {
    over.replaceChildren(h("div.empty", {}, h("p", {}, text), action ?? null));
    facts.textContent = "";
    fill(band);
  }

  const nameSides = () => view.names((side) => t(`cars.side.${side}`));
  void document.fonts.ready.then(nameSides);

  function update(): void {
    if (named !== language()) {
      named = language();
      nameSides();
    }
    const entry = entryOf();
    if (!entry || !entry.car) {
      current = { car: "", colour: null };
      fill(band);
      panel.replaceChildren();
      emptyOver(t("paint.none"));
      return;
    }
    const colour = colourOf(entry);
    if (current.car !== entry.id || current.colour !== colour) tools.reset();
    current = { car: entry.id, colour };

    if (!entry.model) {
      shown = null;
      loading = "";
      view.show(null);
      view.frameOf(null);
      fill(band);
      panel.replaceChildren();
      const openCars = h("button.main", { type: "button", onclick: () => app.select("cars", entry.id) }, icon("car"), t("paint.openCars"));
      emptyOver(t("paint.noModel", { name: entry.car.car.name }), openCars);
      return;
    }

    over.replaceChildren();
    renderBand(entry);
    const model = shown?.car === entry.id && shown.ready ? shown.model : null;
    void loadModel(entry);
    facts.textContent = model
      ? t(entry.car.colours.length === 1 ? "paint.factsOneColour" : "paint.facts", { triangles: model.triangles.toLocaleString(), colours: entry.car.colours.length })
      : "";

    const one = entry.car.colours[colour]!;
    fill(panel, colourPanel(app, { id: entry.id, car: entry.car }, colour, tools, shown?.car === entry.id ? shown.picture : null), ...tools.panel(one));
    tools.show();
  }

  const area: OpenArea = {
    update,
    tools(): Tool[] {
      const entry = entryOf();
      return [
        { id: "add-colour", icon: "plus", label: t("paint.addColour"), disabled: !entry?.car || entry.car.colours.length >= 32, run: () => entry && void addColour(entry) },
        ...tools.buttons(),
      ];
    },
    close() {
      closed = true;
      painter = null;
      tools.close();
      view.close();
      shown = null;
      fill(band);
    },
  };
  painter = tools;
  return area;
}

export const paint: Area = {
  id: "paint",
  icon: "paintbrush",
  tree,
  open,
  async drop(_, paths) {
    for (const path of paths) await painter?.drop(path);
  },
};
