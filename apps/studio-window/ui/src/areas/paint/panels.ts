// What the properties panel shows for the paint of a colour and for the layers of its design.

import type { App } from "../../app.js";
import { h, icon } from "../../dom.js";
import {
  button, buttons, checkField, chooseField, colourField, group, numberField, slideField, textField,
} from "../../fields.js";
import { t } from "../../i18n.js";
import type { CarFile, Colour, Layer, Triple } from "../cars/car.js";

export interface PaintPanel {
  app: App;
  carId: string;
  car: CarFile;
  file: string;
  colour: number;
  /** -1 is the paint itself; 0 and up are the layers over it. */
  layer: number;
  pictures: string[];
  picture: string;
  placing: string | null;
  select(layer: number): void;
  arm(kind: "picture" | "stripes" | "text"): void;
  choosePicture(path: string): void;
  chooseFile(at?: number): void;
  /** Shows a change in the view before anything is saved. */
  tryTrial(trial: { paint?: string; metallic?: number; pearl?: number }): void;
}

const kindIcon = (kind: Layer["kind"]): string =>
  kind === "picture" ? "image" : kind === "stripes" ? "paintbrush" : kind === "text" ? "file-code" : "palette";

function summary(layer: Layer): string {
  switch (layer.kind) {
    case "picture": return layer.file?.split("/").pop() ?? "";
    case "stripes": return t("paint.stripesCount", { n: layer.count ?? 2 });
    case "text": return layer.text ?? "";
    default: return layer.colour ?? "";
  }
}

function baseRow(p: PaintPanel, colour: Colour): HTMLElement {
  const chip = h("span.paint-chip");
  chip.style.background = colour.colour.slice(0, 7);
  return h("li", {}, h("button.paint-layer", {
    type: "button", "aria-selected": String(p.layer < 0), "data-layer": -1, title: colour.name,
    onclick: () => p.select(-1),
  }, icon("palette"), chip, h("span.paint-layer-name", {}, t("paint.layer.base")), h("em", {}, colour.colour)));
}

function layerRow(p: PaintPanel, layer: Layer, at: number): HTMLElement {
  const active = p.layer === at;
  const chip = h("span.paint-chip");
  chip.style.background = layer.kind === "picture" ? "#6b7176" : (layer.colour ?? "#808080").slice(0, 7);
  return h("li", {}, h("button.paint-layer", {
    type: "button", "aria-selected": String(active), "data-layer": at, title: summary(layer),
    onclick: () => p.select(at),
  }, icon(kindIcon(layer.kind)), chip,
  h("span.paint-layer-name", {}, t(`paint.layer.${layer.kind}`)),
  h("em", {}, summary(layer)),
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

function positionFields(p: PaintPanel, layer: Layer, at: number): HTMLElement[] {
  const size = layer.size ?? [0.5, 0.5];
  const position = layer.position ?? [0, 0, 0];
  const direction = layer.direction ?? [0, 1, 0];
  return [
    vectorField({ key: `layer.${at}.position`, label: t("paint.position"), unit: "m", value: position, step: 0.01, digits: 3,
      change: (axis, value) => void p.app.set(p.file, ["colours", p.colour, "layers", at, "position", axis], value) }),
    vectorField({ key: `layer.${at}.direction`, label: t("paint.direction"), value: direction, step: 0.05, digits: 3,
      change: (axis, value) => void p.app.set(p.file, ["colours", p.colour, "layers", at, "direction", axis], value) }),
    h("div.pair", {},
      numberField({ key: `layer.${at}.width`, label: t("paint.width"), unit: "m", value: size[0], step: 0.01, digits: 3,
        change: (value) => value !== null && value > 0 && void p.app.set(p.file, ["colours", p.colour, "layers", at, "size", 0], value) }),
      numberField({ key: `layer.${at}.height`, label: t("paint.height"), unit: "m", value: size[1], step: 0.01, digits: 3,
        change: (value) => value !== null && value > 0 && void p.app.set(p.file, ["colours", p.colour, "layers", at, "size", 1], value) })),
    numberField({ key: `layer.${at}.turn`, label: t("paint.turn"), unit: "°", value: layer.turn ?? 0, step: 1, digits: 1,
      change: (value) => value !== null && void p.app.run("turn_layer", { car: p.carId, colour: p.colour, layer: at, turn: value }) }),
  ];
}

function selectedLayerPanel(p: PaintPanel, layer: Layer, at: number): HTMLElement {
  const base = ["colours", p.colour, "layers", at];
  const rows: (HTMLElement | false)[] = [
    at > 0 && button(t("paint.up"), () => {
      p.select(at - 1);
      void p.app.run("reorder_layer", { car: p.carId, colour: p.colour, layer: at, to: at - 1 });
    }, { icon: "arrow-up", key: `layer.${at}.up` }),
    at + 1 < (p.car.colours[p.colour]?.layers?.length ?? 0) && button(t("paint.down"), () => {
      p.select(at + 1);
      void p.app.run("reorder_layer", { car: p.carId, colour: p.colour, layer: at, to: at + 1 });
    }, { icon: "arrow-down", key: `layer.${at}.down` }),
    button(t("paint.removeLayer"), () => {
      p.select(-1);
      void p.app.run("remove_layer", { car: p.carId, colour: p.colour, layer: at });
    }, { icon: "trash-2", key: `layer.${at}.remove` }),
  ];
  const kindRows: (HTMLElement | false)[] = [];
  if (layer.kind === "picture") {
    const options: [string, string][] = p.pictures.map((path) => [path, path]);
    const now = layer.file ?? "";
    if (now && !p.pictures.includes(now)) options.unshift([now, now]);
    kindRows.push(
      options.length > 0 && chooseField({
        key: `layer.${at}.file`, label: t("paint.choosePicture"), value: now, choices: options,
        change: (file) => void p.app.set(p.file, [...base, "file"], file),
      }),
      buttons(button(t("paint.chooseFile"), () => p.chooseFile(at), { icon: "folder-open", key: `layer.${at}.pick` })),
      options.length === 0 && h("p.note", {}, t("paint.noPictures")),
      h("p.note", {}, t("paint.pictureNote")));
  } else if (layer.kind === "stripes") {
    kindRows.push(
      colourField({ key: `layer.${at}.colour`, label: t("paint.layerColour"), value: layer.colour ?? "#ffffff",
        change: (value) => void p.app.set(p.file, [...base, "colour"], value) }),
      numberField({ key: `layer.${at}.count`, label: t("paint.stripesNumber"), value: layer.count ?? 2, step: 1,
        change: (value) => value !== null && void p.app.set(p.file, [...base, "count"], Math.max(1, Math.min(16, Math.round(value)))) }));
  } else if (layer.kind === "text") {
    kindRows.push(
      textField({ key: `layer.${at}.text`, label: t("paint.text"), value: layer.text ?? "", absent: t("paint.textPlaceholder"),
        change: (value) => void p.app.set(p.file, [...base, "text"], value ?? "") }),
      colourField({ key: `layer.${at}.colour`, label: t("paint.layerColour"), value: layer.colour ?? "#000000",
        change: (value) => void p.app.set(p.file, [...base, "colour"], value) }));
  }
  return h("div.paint-layer-panel", {},
    h("h4", {}, t(`paint.layer.${layer.kind}`)),
    ...kindRows.filter((row): row is HTMLElement => !!row),
    ...positionFields(p, layer, at),
    slideField({ key: `layer.${at}.opacity`, label: t("paint.opacity"), value: layer.opacity ?? 1,
      change: (value) => void p.app.set(p.file, [...base, "opacity"], value) }),
    checkField({ key: `layer.${at}.mirror`, label: t("paint.mirror"), value: layer.mirror ?? false,
      change: (also) => void p.app.run("mirror_layer", { car: p.carId, colour: p.colour, layer: at, also }) }),
    h("p.note", {}, t("paint.dragHint")),
    buttons(...rows.filter((row): row is HTMLButtonElement => !!row)));
}

export function paintPanel(p: PaintPanel): HTMLElement[] {
  const { app, car, file, colour: at } = p;
  const colour: Colour = car.colours[at]!;
  const set = (key: string) => (value: unknown) => void app.set(file, ["colours", at, key], value);
  const layers = colour.layers ?? [];
  const rows: HTMLElement[] = [
    group(t("paint.paint"),
      textField({ key: "colour.name", label: t("paint.name"), value: colour.name, change: (value) => value && set("name")(value) }),
      colourField({ key: "colour.colour", label: t("paint.paintColour"), value: colour.colour,
        change: set("colour"), input: (paint) => p.tryTrial({ paint }) }),
      slideField({ key: "colour.metallic", label: t("paint.metallic"), value: colour.metallic, change: set("metallic"),
        input: (metallic) => p.tryTrial({ metallic }) }),
      slideField({ key: "colour.pearl", label: t("paint.pearl"), value: colour.pearl, change: set("pearl"),
        input: (pearl) => p.tryTrial({ pearl }) }),
      colour.pearl > 0 && colourField({ key: "colour.pearl_colour", label: t("paint.pearlColour"), value: colour.pearl_colour ?? "#4060c0", change: set("pearl_colour") }),
      layers.length > 0 && h("p.note", {}, t("paint.paintUnderDesign")),
      h("p.note", {}, t("paint.colourNote")),
      buttons(
        button(t("paint.copyColour"), () => void app.run("copy_colour", { car: p.carId, colour: at }).then((done) => {
          if (done) app.select("paint", `${p.carId}/${car.colours.length}`);
        }), { icon: "copy", key: "colour.copy" }),
        button(t("paint.removeColour"), () => void app.run("remove_colour", { car: p.carId, colour: at }).then((done) => {
          if (done) app.select("paint", `${p.carId}/${Math.max(0, at - 1)}`);
        }), { icon: "trash-2", key: "colour.remove" }))),
    group(t("paint.design"),
      h("ol.paint-layers", {}, baseRow(p, colour), ...layers.map((layer, n) => layerRow(p, layer, n))),
      layers.length === 0 && h("p.note", {}, t("paint.noDesign")),
      p.placing && h("p.note", {}, t("paint.placeHint")),
      buttons(
        button(t("paint.addSticker"), () => p.arm("picture"), { icon: "image", key: "layer.add.picture", kind: p.placing === "picture" ? "main" : "small" }),
        button(t("paint.addStripes"), () => p.arm("stripes"), { icon: "paintbrush", key: "layer.add.stripes", kind: p.placing === "stripes" ? "main" : "small" }),
        button(t("paint.addText"), () => p.arm("text"), { icon: "file-code", key: "layer.add.text", kind: p.placing === "text" ? "main" : "small" }))),
  ];
  if (p.layer >= 0 && layers[p.layer]) rows.push(selectedLayerPanel(p, layers[p.layer]!, p.layer));
  return rows;
}
