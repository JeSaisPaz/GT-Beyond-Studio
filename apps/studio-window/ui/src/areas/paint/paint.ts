// Paint: the colours of a car and their designs (stickers, stripes, text) in the 3D view.
// Selections: `<car>` a car, `<car>/<n>` its colour at place n from 0.

import * as THREE from "three";

import type { App, Area, CarEntry, OpenArea, Tool, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { language, t } from "../../i18n.js";
import { Model } from "../../view3d/model.js";
import { View, type Frame, type Hit } from "../../view3d/view.js";
import { firstOwnColourIndex, type CarFile, type Layer, type Triple } from "../cars/car.js";
import { paintPanel, type PaintPanel } from "./panels.js";

const COLLISION = 0.0001;
const SHARP = 2048;
const COARSE = 256;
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
        id: `${entry.id}/${n}`, label: colour.name, icon: "palette", note: colour.layers && colour.layers.length > 0 ? String(colour.layers.length - 1) : undefined,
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

function frameOf(layer: Layer): Frame {
  const direction = layer.direction ?? [0, 1, 0];
  const length = Math.hypot(...direction);
  const unit: Triple = length > 0 ? direction.map((v) => v / length) as Triple : [0, 1, 0];
  return {
    position: layer.position ?? [0, 0, 0],
    direction: unit,
    size: layer.size ?? [0.5, 0.5],
    turn: layer.turn ?? 0,
  };
}

/** The axes of a sticker as Placement in studio-paint has them. */
function frameBasis(frame: Frame) {
  const out = new THREE.Vector3(...frame.direction).normalize();
  const reference = Math.abs(out.y) < 0.95 ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(0, 0, -1);
  const right = reference.cross(out).normalize();
  const up = out.clone().cross(right).normalize();
  const turn = THREE.MathUtils.degToRad(frame.turn);
  const turnedRight = right.clone().multiplyScalar(Math.cos(turn)).addScaledVector(up, Math.sin(turn));
  const turnedUp = up.clone().multiplyScalar(Math.cos(turn)).addScaledVector(right, -Math.sin(turn));
  return { right, up, turnedRight, turnedUp };
}

function rounded(values: number[], digits = 4): number[] {
  return values.map((value) => Number(value.toFixed(digits)));
}

interface Wish {
  car: string;
  colour: number;
  size: number;
  carData: CarFile;
  layers?: Layer[];
  paint?: string;
  metallic?: number;
  pearl?: number;
}

interface Drag {
  kind: "move" | "turn" | "size";
  layer: number;
  frame: Frame;
  moved: boolean;
}

let painter: { dropFile(path: string): Promise<void> } | null = null;

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const view = new View(holder);
  const over = h("div.over");
  const facts = h("div.facts.paint-facts");
  const band = h("div.paint-band", { role: "listbox", "aria-label": t("paint.colours") });
  const tip = h("div.paint-tip", { hidden: true });
  holder.append(over, facts, band, tip);

  let loading = "";
  let shown: { car: string; model: Model } | null = null;
  let current: Choice = { car: "", colour: null };
  let activeLayer = -1;
  let placing: "picture" | "stripes" | "text" | null = null;
  let picture = "";
  let drag: Drag | null = null;
  let dragColour: number | null = null;
  let closed = false;
  let wish: Wish | null = null;
  let pumping = false;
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

  const pictures = (): string[] => app.project.files
    .map((one) => one.file)
    .filter((file) => PNG.test(file) && !file.startsWith("build/"))
    .sort();

  const paintMaterial = (entry: CarEntry, material: string): boolean => {
    const car = entry.car;
    if (!car) return false;
    const marked = Object.values(car.materials).some((wish) => wish.kind === "paint");
    return !marked || car.materials[material]?.kind === "paint";
  };

  async function applyWish(job: Wish, data: string): Promise<void> {
    if (closed) return;
    const entry = app.project.cars.find((one) => one.id === job.car);
    const model = shown?.car === job.car ? shown.model : null;
    if (!entry?.car || !model) return;
    if (current.car !== job.car) return;
    const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
    const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
    if (closed || wish || current.car !== job.car || current.colour !== job.colour) {
      (bitmap as ImageBitmap).close?.();
      return;
    }
    const texture = new THREE.Texture(bitmap);
    texture.needsUpdate = true;
    model.wear(texture);
    model.dress(job.carData, job.colour);
    view.draw();
  }

  async function pump(): Promise<void> {
    if (pumping) return;
    pumping = true;
    try {
      while (wish && !closed) {
        const job = wish;
        wish = null;
        const reply = await app.ask<{ data?: string; unwrapped?: boolean }>("paint_preview", {
          car: job.car, colour: job.colour, size: job.size,
          layers: job.layers, paint: job.paint, metallic: job.metallic, pearl: job.pearl,
        });
        if (!reply.ok) {
          if (!wish) app.problems(reply.problems);
          continue;
        }
        const data = reply.value?.data;
        if (!data || wish) continue;
        await applyWish(job, data);
      }
    } finally {
      pumping = false;
      if (wish && !closed) void pump();
    }
  }

  function want(next: Wish): void {
    wish = next;
    void pump();
  }

  async function showStoredDesign(entry: CarEntry, colour: number, model: Model): Promise<void> {
    const car = entry.car!;
    try {
      const more = await model.readDesign(car, colour, (file) => app.bytes(`cars/${entry.id}/${file}`));
      if (closed || shown?.model !== model || current.car !== entry.id || current.colour !== colour) return;
      model.wear(null);
      model.dress(car, colour);
      view.draw();
      if (more) app.refresh();
    } catch (error) {
      app.problems([{ code: "E_MODEL", message: String(error), severity: "warning" }]);
    }
  }

  function schedulePreview(size: number, trial?: { layers?: Layer[]; paint?: string; metallic?: number; pearl?: number }): void {
    const entry = entryOf();
    if (!entry?.car || !entry.model) return;
    const model = shown?.car === entry.id ? shown.model : null;
    if (!model) return;
    const colour = colourOf(entry);
    const one = entry.car.colours[colour];
    if (!one) return;
    const layers = one.layers ?? [];
    if (layers.length === 0 && one.design && Object.keys(one.design).length > 0 && !trial?.layers) {
      void showStoredDesign(entry, colour, model);
      return;
    }
    let carData = entry.car;
    if (trial?.paint !== undefined || trial?.metallic !== undefined || trial?.pearl !== undefined) {
      carData = structuredClone(entry.car);
      const changed = carData.colours[colour];
      if (changed) {
        if (trial.paint !== undefined) changed.colour = trial.paint;
        if (trial.metallic !== undefined) changed.metallic = trial.metallic;
        if (trial.pearl !== undefined) changed.pearl = trial.pearl;
      }
    }
    want({ car: entry.id, colour, size, carData, layers: trial?.layers, paint: trial?.paint, metallic: trial?.metallic, pearl: trial?.pearl });
  }

  async function loadModel(entry: CarEntry): Promise<void> {
    const key = entry.model ? `${entry.id} ${entry.model.size} ${entry.model.modified}` : "";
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
      shown = { car: entry.id, model };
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
      if (closed) return;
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

  async function copyIntoProject(source: string): Promise<string | null> {
    const base = source.split(/[\\/]/).pop() ?? "sticker.png";
    const target = freePng(app, base);
    const done = await app.run("put_file", { file: target, source });
    return done ? target : null;
  }

  /** Asks which of the mod's pictures to use when there is more than one; "__file__" opens the file dialog. */
  function pickPicture(names: string[], current: string): Promise<string | null> {
    return new Promise((resolve) => {
    let answer: string | null = null;
    const dialog = h("dialog.picker", {},
      h("h2", {}, t("paint.addSticker")),
      h("ul.picks", { role: "listbox" }, ...names.map((name) => h("button.pick", {
        type: "button", role: "option", "aria-selected": String(name === current), "data-key": `picture.${name}`,
        onclick: () => { answer = name; dialog.close(); },
      }, icon("image"), h("span", {}, name)))),
      h("div.buttons", {},
        h("button.small", { type: "button", "data-key": "picture.choose-file", onclick: () => { answer = "__file__"; dialog.close(); } },
          icon("folder-open"), t("paint.chooseFile")),
        h("button.small", { type: "button", "data-key": "picture.cancel", onclick: () => dialog.close() }, t("cancel"))));
    dialog.addEventListener("close", () => { resolve(answer); dialog.remove(); });
    document.body.append(dialog);
    dialog.showModal();
    });
  }

  async function placeDefaultFile(target: string): Promise<void> {
    const entry = entryOf();
    const car = entry?.car;
    if (!entry || !car || !car.colours.length) return;
    const model = shown?.car === entry.id ? shown.model : null;
    const box = model?.box();
    const centre = box && !box.isEmpty() ? box.getCenter(new THREE.Vector3()) : new THREE.Vector3(0, 0.8, 0);
    const top = box && !box.isEmpty() ? box.max.y : 1;
    const colour = colourOf(entry);
    const one = car.colours[colour]!;
    const index = one.layers?.length ?? 0;
    activeLayer = index;
    placing = null;
    const done = await app.run("add_layer", {
      car: entry.id, colour, kind: "picture", file: target,
      position: rounded([centre.x, top, centre.z], 3), direction: [0, 1, 0],
    });
    if (done) {
      activeLayer = index;
      app.refresh();
      update();
    }
  }

  /** Imports a picture and puts it on the chosen layer, or on the car as a new sticker when no layer is named. */
  async function chooseFile(at?: number): Promise<string | null> {
    const source = await app.choose({ kind: "file", title: t("paint.chooseFile"), types: ["png"] });
    if (!source) return null;
    const target = await copyIntoProject(source);
    if (!target) return null;
    picture = target;
    const entry = entryOf();
    if (at !== undefined && entry?.car) {
      const colour = colourOf(entry);
      await app.set(`cars/${entry.id}/car.toml`, ["colours", colour, "layers", at, "file"], target);
      app.refresh();
      update();
      return target;
    }
    app.refresh();
    update();
    await placeDefaultFile(target);
    return target;
  }

  async function placeLayer(kind: "picture" | "stripes" | "text", hit: Hit): Promise<void> {
    const entry = entryOf();
    const car = entry?.car;
    if (!entry || !car) return;
    const colour = colourOf(entry);
    const one = car.colours[colour];
    if (!one) return;
    const file = picture;
    if (kind === "picture" && !file) return;
    const normal = new THREE.Vector3(...hit.normal);
    if (normal.lengthSq() < COLLISION) normal.set(0, 1, 0);
    normal.normalize();
    const params: Record<string, unknown> = {
      car: entry.id, colour, kind,
      position: rounded(hit.point, 4), direction: rounded(normal.toArray(), 4),
    };
    if (kind === "picture") Object.assign(params, { file });
    else if (kind === "stripes") Object.assign(params, { paint: "#101214", size: [1.2, 1.4], count: 2 });
    else Object.assign(params, { text: t("paint.defaultText"), paint: "#ffffff", size: [0.7, 0.25] });
    const index = one.layers?.length ?? 0;
    activeLayer = index;
    placing = null;
    const done = await app.run("add_layer", params);
    if (done) {
      activeLayer = index;
      app.refresh();
      update();
    }
  }

  async function dropFile(path: string): Promise<void> {
    if (!PNG.test(path)) return;
    const target = await copyIntoProject(path);
    if (!target) return;
    picture = target;
    app.refresh();
    update();
    await placeDefaultFile(target);
  }

  const arm = (kind: "picture" | "stripes" | "text"): void => {
    if (placing === kind) {
      placing = null;
      app.refresh();
      update();
      return;
    }
    if (kind === "picture") {
      const entry = entryOf();
      const names = pictures().filter((file) => !entry || !file.startsWith(`cars/${entry.id}/colours/`));
      if (names.length === 0) {
        void chooseFile();
        return;
      }
      if (names.length > 1) {
        void pickPicture(names, names.includes(picture) ? picture : names[0]!).then((chosen) => {
          if (chosen === "__file__") void chooseFile();
          else if (chosen) {
            picture = chosen;
            placing = "picture";
            drag = null;
            app.refresh();
            update();
          }
        });
        return;
      }
      picture = names[0]!;
    }
    placing = kind;
    drag = null;
    app.refresh();
    update();
  };

  function planePoint(event: PointerEvent, frame: Frame): THREE.Vector3 | null {
    const width = view.canvas.clientWidth;
    const height = view.canvas.clientHeight;
    if (!width || !height) return null;
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2((event.offsetX / width) * 2 - 1, 1 - (event.offsetY / height) * 2), view.hands.camera);
    const normal = new THREE.Vector3(...frame.direction).normalize();
    const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(normal, new THREE.Vector3(...frame.position));
    const point = new THREE.Vector3();
    return ray.ray.intersectPlane(plane, point) ? point : null;
  }

  function dragTrial(): void {
    const entry = entryOf();
    const car = entry?.car;
    if (!entry || !car || !drag) return;
    const colour = colourOf(entry);
    const one = car.colours[colour];
    if (!one) return;
    const layers: Layer[] = structuredClone(one.layers ?? []);
    const layer = layers[drag.layer];
    if (layer) {
      layer.position = rounded(drag.frame.position, 4) as Triple;
      layer.direction = rounded(drag.frame.direction, 4) as Triple;
      layer.size = [Number(drag.frame.size[0].toFixed(4)), Number(drag.frame.size[1].toFixed(4))];
      layer.turn = Number(drag.frame.turn.toFixed(2));
    }
    view.frameOf(drag.frame);
    schedulePreview(COARSE, { layers });
  }

  function finishDrag(): void {
    if (!drag) return;
    const done = drag;
    drag = null;
    if (!done.moved) {
      update();
      return;
    }
    const entry = entryOf();
    if (!entry?.car) return;
    const colour = colourOf(entry);
    const frame = done.frame;
    const settle = () => update();
    if (done.kind === "move") {
      void app.run("move_layer", {
        car: entry.id, colour, layer: done.layer,
        position: rounded(frame.position, 4), direction: rounded(frame.direction, 4),
      }).then(settle);
    } else if (done.kind === "turn") {
      void app.run("turn_layer", { car: entry.id, colour, layer: done.layer, turn: Number(frame.turn.toFixed(2)) }).then(settle);
    } else {
      void app.run("scale_layer", {
        car: entry.id, colour, layer: done.layer,
        size: [Number(Math.max(0.02, frame.size[0]).toFixed(4)), Number(Math.max(0.02, frame.size[1]).toFixed(4))],
      }).then(settle);
    }
  }

  view.onDraw = (what, hit, event): boolean => {
    const entry = entryOf();
    const car = entry?.car;
    const colour = entry ? colourOf(entry) : 0;
    const one = car?.colours[colour];
    const layers = one?.layers ?? [];
    if (what === "down") {
      if (!entry || !car || !one || !shown?.model) return false;
      if (placing) {
        if (!hit || !hit.part) return false;
        if (!paintMaterial(entry, hit.material)) {
          app.problems([{ code: "", message: t("paint.notPaint"), severity: "warning" }]);
          return true;
        }
        void placeLayer(placing, hit);
        return true;
      }
      if (activeLayer < 0 || !layers[activeLayer]) return false;
      if (hit?.frame === "size" || hit?.frame === "turn") {
        drag = { kind: hit.frame, layer: activeLayer, frame: frameOf(layers[activeLayer]!), moved: false };
        return true;
      }
      if (!hit || !hit.part) return false;
      if (!paintMaterial(entry, hit.material)) {
        if (activeLayer >= 0 && layers[activeLayer]) app.problems([{ code: "", message: t("paint.notPaint"), severity: "warning" }]);
        return false;
      }
      const normal = new THREE.Vector3(...hit.normal).normalize();
      if (normal.lengthSq() < COLLISION) normal.set(0, 1, 0);
      const frame: Frame = { ...frameOf(layers[activeLayer]!), position: rounded(hit.point, 4) as Triple, direction: rounded(normal.toArray(), 4) as Triple };
      drag = { kind: "move", layer: activeLayer, frame, moved: true };
      dragTrial();
      return true;
    }
    if (what === "move") {
      if (!drag) return false;
      if (drag.kind === "move") {
        if (!hit || !hit.part) return true;
        const normal = new THREE.Vector3(...hit.normal);
        if (normal.lengthSq() < COLLISION) normal.set(0, 1, 0);
        normal.normalize();
        drag.frame = { ...drag.frame, position: rounded(hit.point, 4) as Triple, direction: rounded(normal.toArray(), 4) as Triple };
        drag.moved = true;
      } else {
        const point = planePoint(event, drag.frame);
        if (!point) return true;
        const relative = point.clone().sub(new THREE.Vector3(...drag.frame.position));
        const basis = frameBasis(drag.frame);
        if (drag.kind === "turn") {
          const sideways = relative.dot(basis.right);
          const upward = relative.dot(basis.up);
          if (relative.lengthSq() > 1e-8) {
            drag.frame = { ...drag.frame, turn: THREE.MathUtils.radToDeg(Math.atan2(-sideways, upward)) };
            drag.moved = true;
          }
        } else {
          const width = Math.max(0.02, Math.min(20, Math.abs(relative.dot(basis.turnedRight)) * 2));
          const height = Math.max(0.02, Math.min(20, Math.abs(relative.dot(basis.turnedUp)) * 2));
          drag.frame = { ...drag.frame, size: [width, height] };
          drag.moved = true;
        }
      }
      dragTrial();
      return true;
    }
    if (what === "up") {
      if (!drag) return true;
      finishDrag();
      return true;
    }
    return false;
  };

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
      activeLayer = -1;
      fill(band);
      panel.replaceChildren();
      emptyOver(t("paint.none"));
      return;
    }
    const colour = colourOf(entry);
    if (current.car !== entry.id || current.colour !== colour) {
      activeLayer = -1;
      drag = null;
      placing = null;
    }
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
    const model = shown?.car === entry.id ? shown.model : null;
    void loadModel(entry);
    facts.textContent = model
      ? t(entry.car.colours.length === 1 ? "paint.factsOneColour" : "paint.facts", { triangles: model.triangles.toLocaleString(), colours: entry.car.colours.length })
      : "";

    const car = entry.car;
    const one = car.colours[colour]!;
    const layers = one.layers ?? [];
    if (activeLayer >= layers.length) activeLayer = -1;
    const names = pictures();
    if (!names.includes(picture)) picture = names.find((file) => !file.startsWith(`cars/${entry.id}/colours/`)) ?? names[0] ?? "";
    if (placing === "picture" && !picture) placing = null;

    const here: PaintPanel = {
      app, carId: entry.id, car, file: `cars/${entry.id}/car.toml`, colour, layer: activeLayer,
      pictures: names, picture, placing,
      select(layer) {
        activeLayer = layer;
        update();
      },
      arm,
      choosePicture(path) {
        picture = path;
        update();
      },
      chooseFile: (at?: number) => void chooseFile(at),
      tryTrial(trial) {
        schedulePreview(COARSE, trial);
      },
    };
    fill(panel, ...paintPanel(here));

    if (model) {
      view.mark([]);
      view.axle(null);
      view.handles(null);
      const layer = activeLayer >= 0 ? layers[activeLayer] : undefined;
      view.frameOf(layer ? frameOf(layer) : null);
      if (!drag) schedulePreview(SHARP);
    } else {
      view.frameOf(null);
    }
  }

  const area: OpenArea = {
    update,
    tools(): Tool[] {
      const entry = entryOf();
      const none = !entry?.model || !entry?.car;
      return [
        { id: "add-colour", icon: "plus", label: t("paint.addColour"), disabled: !entry?.car || entry.car.colours.length >= 32, run: () => entry && void addColour(entry) },
        { id: "sticker", icon: "image", label: t("paint.sticker"), on: placing === "picture", disabled: none, apart: true, run: () => arm("picture") },
        { id: "stripes", icon: "paintbrush", label: t("paint.stripes"), on: placing === "stripes", disabled: none, run: () => arm("stripes") },
        { id: "text", icon: "file-code", label: t("paint.textTool"), on: placing === "text", disabled: none, run: () => arm("text") },
        { id: "home", icon: "house", label: t("paint.home"), apart: true, run: () => view.home() },
      ];
    },
    close() {
      closed = true;
      painter = null;
      drag = null;
      view.close();
      shown = null;
      fill(band);
    },
  };
  painter = { dropFile };
  return area;
}

export const paint: Area = {
  id: "paint",
  icon: "paintbrush",
  tree,
  open,
  drop(app, paths) {
    if (!painter) return;
    for (const path of paths.filter((one) => PNG.test(one))) void painter.dropFile(path);
  },
};
