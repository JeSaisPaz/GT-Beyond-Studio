// The tools for the layers of a design: put them on the car in the view, move, turn and scale them there. The areas Paint
// and Liveries say what is painted.

import * as THREE from "three";

import type { App, Tool } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { h, icon } from "../../dom.js";
import { t } from "../../i18n.js";
import type { Model } from "../../view3d/model.js";
import type { Frame, Hit, View } from "../../view3d/view.js";
import type { CarFile, Layer, Triple } from "../cars/car.js";
import { designPanel } from "./panels.js";
import { against, axesOf, frameOf, layerAt, mirrored, movedTo, newPlace, onTop, rounded, type Kind } from "./places.js";

const SHARP = 2048;
const COARSE = 256;

/** What is painted: a colour of one of the mod's cars, or a livery. */
export interface Subject {
  /** Its fields in the commands. */
  name: { car: string; colour: number } | { livery: string };
  file: string;
  /** Where the list of its layers is in that file. */
  list: (string | number)[];
  layers: Layer[];
  /** What the model wears, in the colour at `colour`. */
  car: CarFile;
  colour: number;
  /** In the view; null until it is there. */
  model: Model | null;
  /** Files that can be put on. */
  pictures: string[];
  /** The kinds of picture it can bring in. */
  types: string[];
}

export interface Trial {
  layers?: Layer[];
  paint?: string;
  metallic?: number;
  pearl?: number;
}

export interface Host {
  subject(): Subject | null;
  update(): void;
  /** Copies a picture of this PC into the mod and gives its name there. */
  bring(source: string): Promise<string | null>;
}

interface Drag {
  kind: "move" | "turn" | "size";
  layer: number;
  frame: Frame;
  /** The place of the car where it was taken. */
  from: Triple;
  /** Taken by its copy on the other side. */
  other: boolean;
  moved: boolean;
}

export interface LayerTools {
  /** Shows the design, sharp. */
  show(): void;
  /** Shows a change before it is saved. */
  preview(trial: Trial): void;
  /** The design in the properties. */
  panel(base: { name: string; colour: string }): HTMLElement[];
  buttons(): Tool[];
  /** Something else is painted from now on. */
  reset(): void;
  /** Puts a picture of this PC on the car. */
  drop(path: string): Promise<void>;
  close(): void;
}

export function layerTools(app: App, view: View, host: Host): LayerTools {
  let active = -1;
  let placing: Kind | null = null;
  let picture = "";
  let drag: Drag | null = null;
  let closed = false;
  let wish: { subject: Subject; size: number; trial: Trial } | null = null;
  let pumping = false;
  /** What the properties show of the design; the chosen layer's fields are the last. */
  let rows: HTMLElement[] = [];
  /** The layers that lie where nobody sees them. */
  let unseen = new Set<number>();

  /** Brings the fields of the chosen layer into sight. */
  const reveal = () => rows.at(-1)?.scrollIntoView({ block: "nearest" });

  const same = (a: Subject, b: Subject | null): boolean => JSON.stringify(a.name) === JSON.stringify(b?.name);

  function redraw(): void {
    app.refresh();
    host.update();
  }

  function preview(size: number, trial: Trial = {}): void {
    const subject = host.subject();
    if (!subject?.model) return;
    wish = { subject, size, trial };
    void pump();
  }

  /** One picture at a time, always the last one asked for. */
  async function pump(): Promise<void> {
    if (pumping) return;
    pumping = true;
    try {
      while (wish && !closed) {
        const { subject, size, trial } = wish;
        wish = null;
        const reply = await app.ask<{ data?: string; problems: Problem[] }>("paint_preview", { ...subject.name, size, ...trial });
        if (wish || closed) continue;
        if (!reply.ok) app.problems(reply.problems);
        else if (reply.value?.data) {
          // A coarse picture says nothing of small layers.
          if (size === SHARP && same(subject, host.subject())) warn(reply.value.problems);
          await wear(subject, trial, reply.value.data);
        }
      }
    } finally {
      pumping = false;
    }
  }

  function warn(problems: Problem[]): void {
    unseen = new Set(problems.map((problem) => Number(problem.key?.split(".").pop())));
    for (const row of rows) for (const mark of row.querySelectorAll<HTMLElement>("[data-unseen]")) mark.hidden = !unseen.has(Number(mark.dataset.unseen));
  }

  async function wear(subject: Subject, trial: Trial, data: string): Promise<void> {
    const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
    const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
    const now = host.subject();
    if (closed || wish || !now?.model || !same(subject, now)) return bitmap.close();
    const car = structuredClone(subject.car);
    const colour = car.colours[subject.colour];
    if (colour) Object.assign(colour, { colour: trial.paint ?? colour.colour, metallic: trial.metallic ?? colour.metallic, pearl: trial.pearl ?? colour.pearl });
    const texture = new THREE.Texture(bitmap);
    texture.needsUpdate = true;
    now.model.wear(texture);
    now.model.dress(car, subject.colour);
    view.draw();
  }

  function isPaint(subject: Subject, material: string): boolean {
    const { materials } = subject.car;
    return materials[material]?.kind === "paint" || !Object.values(materials).some((wish) => wish.kind === "paint");
  }

  /** Runs `add_layer`; the new layer is the chosen one then. After a key the next one goes on with its fields. */
  async function add(subject: Subject, fields: object, byKey = false): Promise<void> {
    placing = null;
    const done = await app.run<{ layer: number }>("add_layer", { ...subject.name, ...fields });
    if (!done) return redraw();
    active = done.layer;
    redraw();
    reveal();
    const panel = rows.at(-1);
    if (byKey) panel?.querySelector<HTMLElement>("input, select, button")?.focus();
    // The words are what comes next.
    panel?.querySelector<HTMLInputElement>(`[data-key="layer.${active}.text"]`)?.select();
  }

  /** Puts a new layer where the car was clicked, or on top of it. */
  function place(kind: Kind, subject: Subject, hit?: Hit): void {
    const under = hit && subject.layers[layerAt(subject.layers, hit.point, hit.normal)?.layer ?? -1];
    const paint = against(under?.colour ?? subject.car.colours[subject.colour]!.colour);
    const own = {
      picture: { file: picture },
      stripes: { paint, count: 2 },
      text: { text: t("paint.defaultText"), paint },
      shape: { shape: "circle", paint },
    }[kind];
    const box = subject.model!.box();
    void add(subject, { kind, ...own, ...(hit ? newPlace(kind, hit.point, hit.normal, box) : onTop(kind, box)) }, !hit);
  }

  /** Imports a picture: for the layer at `at`, or as a new one in the middle of the roof. */
  async function chooseFile(at?: number): Promise<void> {
    const types = host.subject()?.types ?? ["png"];
    const source = await app.choose({ kind: "file", title: t("paint.chooseFile"), types });
    if (source) await drop(source, at);
  }

  async function drop(source: string, at?: number): Promise<void> {
    const file = await host.bring(source);
    const subject = host.subject();
    if (!file || !subject) return;
    picture = file;
    if (at === undefined) return add(subject, { kind: "picture", file });
    await app.set(subject.file, [...subject.list, at, "file"], file);
    redraw();
  }

  /** Asks which picture of the mod to use, or for one of this PC. */
  function askPicture(files: string[]): Promise<string | null> {
    return new Promise((resolve) => {
      let answer: string | null = null;
      const thumbs = files.map(() => h("span.paint-thumb", {}, icon("image")));
      const dialog = h("dialog.picker", {},
        h("h2", {}, t("paint.addSticker")),
        h("ul.picks", { role: "listbox" }, ...files.map((file, n) => h("button.pick", {
          type: "button", role: "option", "aria-selected": String(file === picture), "data-key": `picture.${file}`,
          onclick: () => { answer = file; dialog.close(); },
        }, thumbs[n]!, h("span", {}, file.split("/").pop()!)))),
        h("div.buttons", {},
          h("button.small", { type: "button", "data-key": "picture.cancel", onclick: () => dialog.close() }, t("cancel")),
          h("button.small", { type: "button", "data-key": "picture.choose-file", onclick: () => { dialog.close(); void chooseFile(); } },
            icon("folder-open"), t("paint.chooseFile"))));
      dialog.addEventListener("close", () => { resolve(answer); dialog.remove(); });
      document.body.append(dialog);
      dialog.showModal();
      void app.ask<(string | null)[]>("picture_thumbs", { files, side: 64 }).then((reply) => reply.value?.forEach((data, n) => {
        if (data) thumbs[n]!.replaceChildren(h("img", { src: `data:image/png;base64,${data}`, alt: "" }));
      }));
    });
  }

  /** The next click on the car puts one there; the same tool again gives up. A key puts it on top of the car at once. */
  async function arm(kind: Kind, event: MouseEvent): Promise<void> {
    const byKey = event.detail === 0;
    if (placing === kind) placing = null;
    else if (kind === "picture") {
      const files = host.subject()?.pictures ?? [];
      if (files.length === 0) return chooseFile();
      const chosen = await askPicture(files);
      if (!chosen) return;
      picture = chosen;
      placing = kind;
    } else placing = kind;
    drag = null;
    const subject = host.subject();
    if (byKey && placing && subject?.model) return place(placing, subject);
    redraw();
  }

  /** Where the pointer is on the plane of a frame. */
  function onPlane(event: PointerEvent, frame: Frame): THREE.Vector3 | null {
    const { clientWidth: width, clientHeight: height } = view.canvas;
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2((event.offsetX / width) * 2 - 1, 1 - (event.offsetY / height) * 2), view.hands.camera);
    const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(new THREE.Vector3(...frame.direction), new THREE.Vector3(...frame.position));
    return ray.ray.intersectPlane(plane, new THREE.Vector3());
  }

  function choose(layer: number): void {
    const inside = rows.some((row) => row.contains(document.activeElement));
    active = layer;
    host.update();
    if (layer >= 0) reveal();
    // The button that was pressed is gone with the layer it belonged to.
    if (inside && document.activeElement === document.body) rows[0]?.querySelector<HTMLElement>(`[data-layer="${layer}"]`)?.focus();
  }

  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !placing || !view.canvas.offsetParent) return;
    placing = null;
    redraw();
  };
  document.addEventListener("keydown", escape);

  function press(subject: Subject, hit: Hit | null): boolean {
    const { layers } = subject;
    if (placing) {
      if (!hit?.part) return false;
      if (isPaint(subject, hit.material)) place(placing, subject, hit);
      else app.problems([{ code: "", message: t("paint.notPaint"), severity: "warning" }]);
      return true;
    }
    if (hit?.frame && layers[active]) {
      drag = { kind: hit.frame, layer: active, frame: frameOf(layers[active]!), from: hit.point, other: false, moved: false };
      return true;
    }
    if (!hit?.part) return false;
    const found = isPaint(subject, hit.material) ? layerAt(layers, hit.point, hit.normal, active) : null;
    if (!found) {
      if (active >= 0) choose(-1);
      return false;
    }
    if (found.layer !== active) choose(found.layer);
    drag = {
      kind: "move", layer: found.layer, frame: frameOf(layers[found.layer]!), other: found.other, moved: false,
      from: found.other ? mirrored(hit.point) : hit.point,
    };
    return true;
  }

  function pull(subject: Subject, held: Drag, hit: Hit | null, event: PointerEvent): void {
    if (held.kind === "move") {
      if (!hit?.part) return;
      const [point, normal] = held.other ? [mirrored(hit.point), mirrored(hit.normal)] : [hit.point, hit.normal];
      if (!held.moved && Math.hypot(...point.map((value, axis) => value - held.from[axis]!)) < 0.01) return;
      held.frame = movedTo(held.frame, held.from, point, normal);
      held.from = point;
    } else {
      const point = onPlane(event, held.frame);
      if (!point) return;
      const from = point.sub(new THREE.Vector3(...held.frame.position));
      const { right, up, turnedRight, turnedUp } = axesOf(held.frame);
      if (held.kind === "turn") held.frame = { ...held.frame, turn: THREE.MathUtils.radToDeg(Math.atan2(-from.dot(right), from.dot(up))) };
      else {
        const side = (axis: THREE.Vector3) => Math.max(0.02, Math.min(20, Math.abs(from.dot(axis)) * 2));
        const size: [number, number] = [side(turnedRight), side(turnedUp)];
        // A picture, a text or a shape keeps its form unless Shift is held.
        const [width, height] = held.frame.size;
        const factor = Math.max(size[0] / width, size[1] / height);
        const free = event.shiftKey || subject.layers[held.layer]?.kind === "stripes";
        held.frame = { ...held.frame, size: free ? size : [width * factor, height * factor] };
      }
    }
    held.moved = true;
    const layers = structuredClone(subject.layers);
    Object.assign(layers[held.layer]!, fieldsOf(held.frame));
    view.frameOf(held.frame);
    preview(COARSE, { layers });
  }

  const fieldsOf = (frame: Frame) => ({
    position: rounded(frame.position) as Triple, direction: rounded(frame.direction) as Triple,
    size: rounded(frame.size) as [number, number], turn: Number(frame.turn.toFixed(1)),
  });

  function release(subject: Subject, held: Drag): void {
    if (!held.moved) return host.update();
    const { position, direction, size, turn } = fieldsOf(held.frame);
    const name = { ...subject.name, layer: held.layer };
    void ({
      move: () => app.run("move_layer", { ...name, position, direction }),
      turn: () => app.run("turn_layer", { ...name, turn }),
      size: () => app.run("scale_layer", { ...name, size }),
    }[held.kind]()).then(() => host.update());
  }

  view.onDraw = (what, hit, event): boolean => {
    const subject = host.subject();
    if (!subject?.model) return false;
    if (what === "down") return press(subject, hit);
    const held = drag;
    if (!held) return true;
    if (what === "move") pull(subject, held, hit, event);
    else {
      drag = null;
      release(subject, held);
    }
    return true;
  };

  return {
    show() {
      const subject = host.subject();
      if (subject && active >= subject.layers.length) active = -1;
      const layer = subject?.model ? subject.layers[active] : undefined;
      if (drag) return;
      view.frameOf(layer ? frameOf(layer) : null);
      preview(SHARP);
    },
    preview: (trial) => preview(COARSE, trial),
    panel(base) {
      const subject = host.subject();
      if (!subject) return [];
      if (active >= subject.layers.length) active = -1;
      return rows = designPanel({ app, subject, base, layer: active, placing, unseen, select: choose, arm: (kind, event) => void arm(kind, event), chooseFile: (at) => void chooseFile(at),
        trial(at, change) {
          const layers = structuredClone(subject.layers);
          Object.assign(layers[at]!, change);
          preview(COARSE, { layers });
        } });
    },
    buttons() {
      const none = !host.subject()?.model;
      const one = (kind: Kind, icon: string, label: string, apart = false): Tool =>
        ({ id: kind === "picture" ? "sticker" : kind, icon, label, on: placing === kind, disabled: none, apart, run: (event) => void arm(kind, event) });
      return [
        one("picture", "image", t("paint.sticker"), true), one("stripes", "paintbrush", t("paint.stripes")),
        one("shape", "shapes", t("paint.shapeTool")), one("text", "type", t("paint.textTool")),
        { id: "home", icon: "house", label: t("paint.home"), apart: true, run: () => view.home() },
      ];
    },
    reset() {
      active = -1;
      placing = drag = null;
      unseen = new Set();
    },
    async drop(path) {
      const subject = host.subject();
      if (subject?.model && subject.types.some((type) => path.toLowerCase().endsWith(`.${type}`))) await drop(path);
    },
    close() {
      closed = true;
      document.removeEventListener("keydown", escape);
    },
  };
}
