// Race tracks: the author's model, what the road is made of it, and what is set along it, step by step. Selections:
// `<id>` a track.

import type { App, Area, OpenArea, Tool, TrackEntry, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, fact, group, textField } from "../../fields.js";
import { t } from "../../i18n.js";
import { fromBase64 } from "../../bridge.js";
import { idFrom } from "../../ids.js";
import { hold, nearest, parseGeometry, type Geometry, type Point } from "./geometry.js";
import { camerasPanel, costPanel, faultList, lampsPanel, linePanel, roadPanel, startPanel, type Checks, type Panel } from "./panels.js";
import { TrackView, type Overlay } from "./view.js";

export const STEPS = ["road", "start", "line", "cameras", "lamps", "cost"] as const;
export type Step = (typeof STEPS)[number];
const STEP_ICONS: Record<Step, string> = { road: "layers", start: "flag", line: "pencil", cameras: "camera", lamps: "lightbulb", cost: "triangle-alert" };
const MODEL_TYPES = ["glb", "gltf"];

const nameOf = (track: TrackEntry): string => track.name || track.id;

function tree(app: App): TreeNode[] {
  return [{
    id: "", label: t("tracks.title"), icon: "flag",
    children: app.project.tracks.map((track) => ({ id: track.id, label: nameOf(track), icon: "flag", wrong: !track.has_model })),
  }];
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const view = new TrackView(holder);
  const over = h("div.over");
  const facts = h("div.facts");
  holder.append(over, facts);

  let step: Step = "road";
  /** What is read of the shown track, and of which state of the project. */
  let shown: { key: string; geometry: Geometry | null; checks: Checks | null } = { key: "", geometry: null, checks: null };
  let loading = "";
  let current = "";
  let framed = "";
  let closed = false;
  /** Of which track, model and colours the menus' picture was last taken. */
  let pictured = "";
  const chosen = { fault: -1, camera: -1, lamp: -1, object: "" };
  /** The next click on the ground puts a lamp there. */
  let placing = false;

  const entryOf = (): TrackEntry | undefined =>
    app.project.tracks.find((track) => track.id === app.selected("tracks")) ?? app.project.tracks.find((track) => track.id === current) ?? app.project.tracks[0];

  /** Reads the track anew when the project changed. The shapes are read only when its model did. */
  async function load(track: TrackEntry): Promise<void> {
    const model = app.project.files.find((file) => file.file === `tracks/${track.id}/model.glb`);
    const stamp = `${track.id} ${model?.size} ${model?.modified}`;
    const key = `${stamp} ${app.project.revision}`;
    if (key === shown.key || key === loading) return;
    loading = key;
    const same = shown.key.startsWith(`${stamp} `) && shown.geometry;
    if (!same) app.say(t("tracks.reading"));
    const seen = same ? null : await app.ask<{ shapes: string }>("track_view", { track: track.id });
    const geometry = same || (seen?.value ? parseGeometry(fromBase64(seen.value.shapes)) : null);
    const checks = geometry ? await app.ask<Checks>("track_checks", { track: track.id }) : null;
    if (closed || key !== loading) return;
    loading = "";
    app.say("");
    for (const reply of [seen, checks]) if (reply && !reply.ok) app.problems(reply.problems);
    shown = { key, geometry: geometry || null, checks: checks?.value ?? null };
    update();
  }

  /** The menus' picture, when the author gives none. */
  function takePicture(track: TrackEntry, geometry: Geometry, checks: Checks): void {
    if (app.project.files.some((file) => new RegExp(`^tracks/${track.id}/photo\\.(png|jpg)$`).test(file.file))) return;
    const model = app.project.files.find((file) => file.file === `tracks/${track.id}/model.glb`);
    const now = `${track.id} ${model?.modified} ${geometry.objects.length} ${checks.objects.map((object) => object.means)}`;
    if (now === pictured) return;
    const data = view.picture();
    if (!data) return;
    pictured = now;
    void app.ask("keep_track_picture", { track: track.id, data });
  }

  const change = (command: string, fields: object) => app.run(command, { track: current, ...fields });
  const redraw = () => update();

  const ui: Panel = {
    app,
    change,
    chosen,
    built: "",
    redraw,
    fly: (place) => view.flyTo(place),
    lookFrom(n) {
      const course = shown.checks?.course;
      const camera = course?.cameras[n];
      if (!course || !camera) return;
      // One that follows the car is looked through at the middle of its stretch.
      const at = camera.from <= camera.to ? (camera.from + camera.to) / 2 : (camera.from + camera.to + course.length) / 2 % course.length;
      const target = camera.target ?? course.across.reduce((best, c) => (Math.abs(c[0] - at) < Math.abs(best[0] - at) ? c : best))[2];
      view.lookFrom(camera.at, target, camera.fov);
    },
    eye: () => view.eye(),
    placeLamp() {
      placing = true;
      app.say(t("tracks.lampClick"));
    },
    async importModel() {
      const source = await app.choose({ kind: "file", title: t("tracks.import"), types: MODEL_TYPES });
      if (!source) return;
      app.say(t("tracks.reading"));
      if (await change("import_track", { source })) framed = "";
      app.say("");
    },
  };

  function overlay(checks: Checks): Overlay {
    const { course } = checks;
    const base: Overlay = { start: checks.start, finish: checks.finish, across: course?.across };
    if (step === "road") {
      return { ...base, walls: checks.walls, faults: checks.faults.flatMap((f, n) => (f.place ? [{ place: f.place, stops: f.stops, chosen: n === chosen.fault }] : [])) };
    }
    if (!course) return base;
    if (step === "start") return { ...base, walls: checks.walls, grid: course.grid };
    if (step === "line") {
      const held = checks.settings.fixed.map((point) => {
        const cross = course.across.reduce((best, c) => (Math.abs(c[0] - point.at) < Math.abs(best[0] - point.at) ? c : best));
        return [0, 1, 2].map((a) => cross[1][a]! + (cross[3][a]! - cross[1][a]!) * point.side) as Point;
      });
      return { ...base, line: course.line, brake: course.brake, held };
    }
    if (step === "cameras") return { ...base, cameras: course.cameras.map((camera, n) => ({ at: camera.at, chosen: n === chosen.camera })) };
    if (step === "lamps") {
      return {
        ...base,
        lamps: [
          ...checks.settings.lamps.map((lamp, n) => ({ at: lamp.at, chosen: n === chosen.lamp, own: true })),
          ...checks.lamps.map((at) => ({ at, chosen: false, own: false })),
        ],
      };
    }
    return base;
  }

  view.onPick = (picked, point) => {
    if (placing && point) {
      placing = false;
      app.say("");
      const lamps = shown.checks?.settings.lamps ?? [];
      chosen.lamp = lamps.length;
      void change("set_track_lamps", { lamps: [...lamps, { at: [point[0], point[1] + 8, point[2]] }] });
      return;
    }
    if (!picked) return;
    if ("camera" in picked) chosen.camera = picked.camera;
    else if ("lamp" in picked) chosen.lamp = picked.lamp;
    else if ("fault" in picked) {
      // The marks are only of the faults with a place, in their order.
      chosen.fault = shown.checks?.faults.map((f, n) => (f.place ? n : -1)).filter((n) => n >= 0)[picked.fault] ?? -1;
    } else chosen.object = picked.object;
    update();
    panel.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" });
  };

  /** The racing line is dragged at any of its places; where it is let go it is held. */
  let dragged = -1;
  view.onDrag = (what, point) => {
    const course = shown.checks?.course;
    if (step !== "line" || !course) return false;
    if (what === "down") {
      const i = nearest(course.across, point);
      const on = course.line[i];
      if (!on || Math.hypot(on[1] - point[0], on[3] - point[2]) > 4) return false;
      dragged = i;
      return true;
    }
    const cross = course.across[dragged];
    if (!cross) return false;
    const [, left, , right] = cross;
    const x = right[0] - left[0];
    const z = right[2] - left[2];
    const side = Math.min(1, Math.max(0, ((point[0] - left[0]) * x + (point[2] - left[2]) * z) / (x * x + z * z || 1)));
    if (what === "move") {
      view.overlay({ ...overlay(shown.checks!), held: [[left[0] + x * side, left[1], left[2] + z * side]] });
    } else {
      dragged = -1;
      void change("set_track_line", { points: hold(shown.checks!.settings.fixed, cross[0], side) });
    }
    return true;
  };

  function add(): void {
    addDialog(app);
  }

  function update(): void {
    const track = entryOf();
    if (current !== (track?.id ?? "")) {
      current = track?.id ?? "";
      chosen.fault = chosen.camera = chosen.lamp = -1;
      chosen.object = "";
      ui.built = "";
      pictured = "";
      placing = false;
      shown = { key: "", geometry: null, checks: null };
    }
    const nothing = !track && [
      h("h2", {}, t("tracks.none")), h("p", {}, t("tracks.noneNote")),
      button(t("tracks.add"), add, { kind: "main", icon: "plus", key: "track.add" }),
    ];
    const waits = track && !track.has_model && [
      h("p", {}, t("tracks.noModel")),
      button(t("tracks.import"), () => void ui.importModel(), { kind: "main", icon: "download", key: "track.import" }),
    ];
    const empty = nothing || waits;
    over.replaceChildren(...(empty ? [h("div.empty.track-empty", {}, ...empty)] : []));
    facts.textContent = "";
    if (!track?.has_model) {
      view.show(null, new Map());
      view.overlay({});
      return fill(panel);
    }
    void load(track);
    const { geometry, checks } = shown;
    if (!geometry || !checks) return fill(panel);
    view.show(geometry, new Map(checks.objects.map((object) => [object.name, object.means])));
    view.overlay(overlay(checks));
    takePicture(track, geometry, checks);
    if (framed !== track.id && !holder.hidden) {
      framed = track.id;
      view.home();
    }
    const triangles = geometry.placed.reduce((sum, placed) => sum + geometry.meshes[placed.mesh]!.triangles.length / 3, 0);
    facts.textContent = checks.course
      ? t("tracks.facts", { length: Math.round(checks.course.length), triangles: Math.round(triangles) })
      : t("tracks.factsNoRoad", { triangles: Math.round(triangles) });
    const panels = { road: roadPanel, start: startPanel, line: linePanel, cameras: camerasPanel, lamps: lampsPanel, cost: costPanel };
    fill(panel,
      group(t("tracks.track"),
        textField({ key: "track.name", label: t("tracks.name"), value: checks.settings.name, change: (name) => name && void change("set_track", { name }) }),
        fact(t("tracks.id"), track.id),
        buttons(
          button(t("tracks.import"), () => void ui.importModel(), { icon: "download", key: "track.import" }),
          button(t("tracks.remove"), () => removeDialog(app, track), { icon: "trash-2", key: "track.remove" }))),
      ...(step !== "road" && checks.faults.some((f) => f.stops) ? [group(t("tracks.faults"), h("p.wrong", {}, t("tracks.roadFirst")), faultList(ui, checks))] : []),
      ...panels[step](ui, checks));
  }

  return {
    update,
    tools: (): Tool[] => [
      { id: "add-track", icon: "plus", label: t("tracks.add"), run: add },
      ...STEPS.map((one, n): Tool => ({
        id: `step-${one}`, icon: STEP_ICONS[one], label: t(`tracks.step.${one}`), on: step === one, apart: n === 0, disabled: !entryOf()?.has_model,
        run() {
          if (step === "cameras") view.usualLens();
          step = one;
          placing = false;
          app.say("");
          app.refresh();
          update();
        },
      })),
      { id: "track-home", icon: "house", label: t("tracks.home"), apart: true, disabled: !entryOf()?.has_model, run: () => { view.usualLens(); view.home(); } },
    ],
    close() {
      closed = true;
      view.close();
    },
  };
}

/** A name, an id from it, and the model. */
function addDialog(app: App, source?: string): void {
  const wish = { id: "", name: "", source: source ?? null };
  const make = h("button.main", { type: "submit", "data-key": "add", disabled: true }, t("tracks.add"));
  const file = h("span", {}, source ?? t("tracks.chooseModel"));
  const id = h("input", { type: "text", "data-key": "track.id", spellcheck: "false", oninput: () => ((wish.id = id.value.trim()), ready()) });
  const ready = () => (make.disabled = !wish.name || !(wish.id || idFrom(wish.name, "track", "-", 40)));
  const name = h("input", {
    type: "text", "data-key": "track.name", oninput: () => {
      wish.name = name.value.trim();
      id.placeholder = idFrom(wish.name, "track", "-", 40);
      ready();
    },
  });
  const pick = async () => {
    const path = await app.choose({ kind: "file", title: t("tracks.import"), types: MODEL_TYPES });
    if (path) file.textContent = wish.source = path;
  };
  const dialog = h("dialog.add-car", {}, h("form", {
    onsubmit: (event: Event) => {
      event.preventDefault();
      dialog.close();
      const track = wish.id || idFrom(wish.name, "track", "-", 40);
      app.say(t("tracks.reading"));
      void app.run("add_track", { id: track, name: wish.name, source: wish.source }).then((done) => {
        app.say("");
        if (done) app.select("tracks", track);
      });
    },
  },
  h("h2", {}, icon("flag"), t("tracks.add")),
  h("label.field", {}, h("span", {}, t("tracks.name")), name),
  h("label.field", {}, h("span", {}, t("tracks.id")), id),
  h("div.field", {}, h("span", {}, t("tracks.model")), h("button.pick", { type: "button", "data-key": "track.model", onclick: () => void pick() }, icon("box"), file)),
  h("p.note", {}, t("tracks.namesNote")),
  buttons(make, button(t("cancel"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

/** The model cannot be brought back, so this asks. */
function removeDialog(app: App, track: TrackEntry): void {
  const dialog = h("dialog.add-car", {}, h("form", { method: "dialog" },
    h("h2", {}, icon("trash-2"), t("tracks.remove")),
    h("p.note", {}, t("tracks.removeNote", { name: nameOf(track) })),
    buttons(
      button(t("tracks.remove"), () => {
        dialog.close();
        void app.run("remove_track", { track: track.id });
      }, { kind: "main", key: "track.remove.yes" }),
      button(t("cancel"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

export const tracks: Area = {
  id: "tracks",
  icon: "flag",
  tree,
  open,
  drop(app, paths) {
    const source = paths.find((path) => MODEL_TYPES.includes(path.split(".").pop()!.toLowerCase()));
    if (source) addDialog(app, source);
  },
};

