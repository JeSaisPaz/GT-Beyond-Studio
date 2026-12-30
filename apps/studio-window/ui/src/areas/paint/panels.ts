// What the properties panel shows for the paint of a colour and for the layers of its design.

import type { App } from "../../app.js";
import { h, icon } from "../../dom.js";
import {
  button, buttons, checkField, chooseField, colourField, group, numberField, slideField, textField,
} from "../../fields.js";
import { t } from "../../i18n.js";
import type { CarFile, Colour, Layer, Triple } from "../cars/car.js";
import type { Kind } from "./places.js";
import type { LayerTools, Subject } from "./tools.js";

/** The layers of a design, wherever they are kept. */
export interface DesignPanel {
  app: App;
  subject: Subject;
  /** What lies under them. */
  base: { name: string; colour: string };
  /** -1 is the paint itself; 0 and up are the layers over it. */
  layer: number;
  placing: Kind | null;
  /** The layers that lie where nobody sees them. */
  unseen: Set<number>;
  select(layer: number): void;
  arm(kind: Kind, event: MouseEvent): void;
  chooseFile(at?: number): void;
  /** Shows a change of the layer at `at` before it is saved. */
  trial(at: number, change: Partial<Layer>): void;
}

const ICONS: Record<Layer["kind"], string> = { base: "palette", picture: "image", stripes: "paintbrush", text: "type", shape: "shapes" };
const SHAPES = ["circle", "ring", "square", "triangle", "star"] as const;

function summary(layer: Layer): string {
  switch (layer.kind) {
    case "picture": return layer.file?.split("/").pop() ?? "";
    case "stripes": return t("paint.stripesCount", { n: layer.count ?? 2 });
    case "text": return layer.text ?? "";
    case "shape": return t(`paint.shape.${layer.shape ?? "circle"}`);
    default: return layer.colour ?? "";
  }
}

function row(p: DesignPanel, layer: Layer, at: number, title = summary(layer)): HTMLElement {
  const chip = h("span.paint-chip");
  chip.style.background = layer.kind === "picture" ? "#6b7176" : (layer.colour ?? "#808080").slice(0, 7);
  return h("li", {}, h("button.paint-layer", {
    type: "button", "aria-selected": String(p.layer === at || (at < 0 && p.layer < 0)), "data-layer": at, "data-key": `layer.${at}`, title, onclick: () => p.select(at),
  }, icon(ICONS[layer.kind]), chip, h("span.paint-layer-name", {}, t(`paint.layer.${layer.kind}`)), h("em", {}, summary(layer)),
  h("span.paint-unseen", { "data-unseen": at, hidden: !p.unseen.has(at), title: t("paint.unseen") }, icon("triangle-alert")),
  layer.mirror ? icon("copy") : null));
}

/** Three numbers in one row; each one is set alone, so quick edits do not overwrite one another. */
function vectorField(field: {
  key: string; label: string; unit?: string; value: Triple; step?: number; digits?: number; change(axis: number, value: number): void;
}): HTMLElement {
  const names = ["X", "Y", "Z"];
  return h("div.field", { role: "group", "aria-label": field.label }, h("span", {}, field.unit ? `${field.label} (${field.unit})` : field.label),
    h("div.triple", {}, ...names.map((name, n) => {
      const input = h("input", {
        "data-key": `${field.key}.${n}`, type: "number", step: String(field.step ?? "any"),
        value: String(Number(field.value[n]!.toFixed(field.digits ?? 3))),
        onchange: () => {
          if (input.value !== "" && Number.isFinite(input.valueAsNumber)) field.change(n, input.valueAsNumber);
        },
      });
      input.setAttribute("aria-label", `${field.label} ${name}`);
      return h("span.axis", { "data-axis": name }, input);
    })));
}

function positionFields(p: DesignPanel, layer: Layer, at: number): HTMLElement[] {
  const { app, subject } = p;
  const size = layer.size ?? [0.5, 0.5];
  const set = (...key: (string | number)[]) => (value: number | null) => void (value !== null && app.set(subject.file, [...subject.list, at, ...key], value));
  const above = (change: (value: number | null) => void) => (value: number | null) => void (value !== null && value > 0 && change(value));
  return [
    vectorField({ key: `layer.${at}.position`, label: t("paint.position"), unit: "m", value: layer.position ?? [0, 0, 0], step: 0.01, digits: 3,
      change: (axis, value) => set("position", axis)(value) }),
    vectorField({ key: `layer.${at}.direction`, label: t("paint.direction"), value: layer.direction ?? [0, 1, 0], step: 0.05, digits: 3,
      change: (axis, value) => set("direction", axis)(value) }),
    h("div.pair", {},
      numberField({ key: `layer.${at}.width`, label: t("paint.width"), unit: "m", value: size[0], step: 0.01, digits: 3, change: above(set("size", 0)) }),
      numberField({ key: `layer.${at}.height`, label: t("paint.height"), unit: "m", value: size[1], step: 0.01, digits: 3, change: above(set("size", 1)) })),
    numberField({ key: `layer.${at}.turn`, label: t("paint.turn"), unit: "°", value: layer.turn ?? 0, step: 1, digits: 1,
      change: (turn) => turn !== null && void app.run("turn_layer", { ...subject.name, layer: at, turn }) }),
  ];
}

function selectedLayerPanel(p: DesignPanel, layer: Layer, at: number): HTMLElement {
  const { app, subject } = p;
  const { name, layers, pictures } = subject;
  const set = (field: string) => (value: unknown) => void app.set(subject.file, [...subject.list, at, field], value);
  const move = (to: number) => () => {
    p.select(to);
    void app.run("reorder_layer", { ...name, layer: at, to });
  };
  const colour = () => colourField({ key: `layer.${at}.colour`, label: t("paint.layerColour"), value: layer.colour ?? "#ffffff", change: set("colour") });
  const kinds: Record<Layer["kind"], () => (HTMLElement | false)[]> = {
    base: () => [],
    picture: () => {
      const now = layer.file ?? "";
      return [
        chooseField({ key: `layer.${at}.file`, label: t("paint.choosePicture"), value: now,
          choices: [...new Set([now, ...pictures])].sort().map((path) => [path, path.split("/").pop()!]), change: set("file") }),
        buttons(button(t("paint.chooseFile"), () => p.chooseFile(at), { icon: "folder-open", key: `layer.${at}.pick` })),
      ];
    },
    stripes: () => [colour(), numberField({ key: `layer.${at}.count`, label: t("paint.stripesNumber"), value: layer.count ?? 2, step: 1,
      change: (value) => value !== null && set("count")(Math.max(1, Math.min(16, Math.round(value)))) })],
    text: () => [textField({ key: `layer.${at}.text`, label: t("paint.text"), value: layer.text ?? "", absent: t("paint.textPlaceholder"),
      change: (text) => void app.run("write_layer", { ...name, layer: at, text: text ?? "" }) }), colour()],
    shape: () => [chooseField({ key: `layer.${at}.shape`, label: t("paint.shapeTool"), value: layer.shape ?? "circle",
      choices: SHAPES.map((shape) => [shape, t(`paint.shape.${shape}`)]), change: set("shape") }), colour()],
  };
  return h("div.paint-layer-panel", {},
    h("h4", {}, t(`paint.layer.${layer.kind}`)),
    h("p.wrong", { "data-unseen": at, hidden: !p.unseen.has(at) }, t("paint.unseen")),
    ...kinds[layer.kind]().filter((row): row is HTMLElement => !!row),
    h("p.note", {}, t("paint.dragHint")),
    checkField({ key: `layer.${at}.mirror`, label: t("paint.mirror"), value: layer.mirror ?? false,
      change: (also) => void app.run("mirror_layer", { ...name, layer: at, also }) }),
    slideField({ key: `layer.${at}.opacity`, label: t("paint.opacity"), value: layer.opacity ?? 1, change: set("opacity"),
      input: (opacity) => p.trial(at, { opacity }) }),
    ...positionFields(p, layer, at),
    buttons(
      at + 1 < layers.length && button(t("paint.up"), move(at + 1), { icon: "arrow-up", key: `layer.${at}.up` }),
      at > 0 && button(t("paint.down"), move(at - 1), { icon: "arrow-down", key: `layer.${at}.down` }),
      button(t("paint.removeLayer"), () => {
        p.select(-1);
        void app.run("remove_layer", { ...name, layer: at });
      }, { icon: "trash-2", key: `layer.${at}.remove` })));
}

export function designPanel(p: DesignPanel): HTMLElement[] {
  const { layers } = p.subject;
  const add = (kind: Kind, label: string) => button(label, (event) => p.arm(kind, event), { icon: ICONS[kind], key: `layer.add.${kind}`, kind: p.placing === kind ? "main" : "small" });
  const rows = [
    group(t("paint.design"),
      // The uppermost first, as they lie on the car.
      h("ol.paint-layers", {}, ...layers.map((layer, at) => row(p, layer, at)).reverse(), row(p, { kind: "base", colour: p.base.colour }, -1, p.base.name)),
      layers.length === 0 && h("p.note", {}, t("paint.noDesign")),
      p.placing && h("p.note", {}, t("paint.placeHint")),
      buttons(add("picture", t("paint.addSticker")), add("stripes", t("paint.addStripes")), add("shape", t("paint.addShape")), add("text", t("paint.addText")))),
  ];
  if (layers[p.layer]) rows.push(selectedLayerPanel(p, layers[p.layer]!, p.layer));
  return rows;
}

/** The colour of a car under its design. */
export function colourPanel(app: App, entry: { id: string; car: CarFile }, at: number, tools: LayerTools, picture: boolean | null): HTMLElement {
  const { id, car } = entry;
  const colour: Colour = car.colours[at]!;
  const set = (key: string) => (value: unknown) => void app.set(`cars/${id}/car.toml`, ["colours", at, key], value);
  return group(t("paint.paint"),
    textField({ key: "colour.name", label: t("paint.name"), value: colour.name, change: (value) => value && set("name")(value) }),
    colourField({ key: "colour.colour", label: t("paint.paintColour"), value: colour.colour, change: set("colour"), input: (paint) => tools.preview({ paint }) }),
    // An author's own model can have a picture on its paint; the colour is under it, as in the game.
    picture !== null && checkField({ key: "colour.picture", label: t("paint.keepPicture"), value: picture, change: (keep) => void app.run("keep_paint_picture", { car: id, keep }) }),
    picture && h("p.note", {}, t("paint.pictureNote")),
    slideField({ key: "colour.metallic", label: t("paint.metallic"), value: colour.metallic, change: set("metallic"),
      input: (metallic) => tools.preview({ metallic }) }),
    slideField({ key: "colour.pearl", label: t("paint.pearl"), value: colour.pearl, change: set("pearl"), input: (pearl) => tools.preview({ pearl }) }),
    colour.pearl > 0 && colourField({ key: "colour.pearl_colour", label: t("paint.pearlColour"), value: colour.pearl_colour ?? "#4060c0", change: set("pearl_colour") }),
    (colour.layers ?? []).length > 0 && h("p.note", {}, t("paint.paintUnderDesign")),
    h("p.note", {}, t("paint.colourNote")),
    buttons(
      button(t("paint.copyColour"), () => void app.run("copy_colour", { car: id, colour: at }).then((done) => {
        if (done) app.select("paint", `${id}/${car.colours.length}`);
      }), { icon: "copy", key: "colour.copy" }),
      button(t("paint.removeColour"), () => void app.run("remove_colour", { car: id, colour: at }).then((done) => {
        if (done) app.select("paint", `${id}/${Math.max(0, at - 1)}`);
      }), { icon: "trash-2", key: "colour.remove" })));
}
