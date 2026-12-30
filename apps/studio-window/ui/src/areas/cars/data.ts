// The cars of the game, what a car takes from them, and the mod's own brands.

import type { App, BrandEntry } from "../../app.js";
import { h, icon } from "../../dom.js";
import { button, buttons, chooseField, group, numberField, pathField, textField } from "../../fields.js";
import { language, t } from "../../i18n.js";
import { idFrom } from "../../ids.js";
import { COUNTRIES, DRIVES, TAKES } from "./car.js";
import type { Panel } from "./panels.js";

export interface GameCar {
  id: string;
  name: string;
  maker: string;
  maker_id: string;
  year: number;
  price: number;
  power: number;
  weight: number;
  drive: string;
  /** How many colours it is sold in. */
  colours: number;
  /** Millimetres. */
  wheelbase: number;
  track: [front: number, rear: number];
}

let known: Map<string, GameCar> | null = null;

export const gameCar = (id: string): GameCar | undefined => known?.get(id);

/** "as Honda S2000 '99", or with the id while the game's cars are not known. */
export const likeName = (id: string): string => gameCar(id)?.name ?? id;
export const asLike = (id: string): string => t("cars.asLike", { car: likeName(id) });

/** Searches the game's cars, or `list` of them, by name, maker or id; returns only an id of a car that exists. */
export async function pickGameCar(app: App, current?: string | null, list?: GameCar[]): Promise<string | null> {
  let cars: GameCar[] = list ?? (known ? [...known.values()] : []);
  if (!cars.length) {
    const found = await app.ask<GameCar[]>("game_cars");
    if (!found.ok || !found.value || found.value.length === 0) {
      app.problems(found.problems?.length ? found.problems : [{ code: "", message: t("championships.noCars"), severity: "warning" }]);
      return null;
    }
    cars = found.value;
  }
  return new Promise((resolve) => {
  let answer: string | null = null;
  let active = Math.max(0, current ? cars.findIndex((car) => car.id === current) : 0);
  let shown: GameCar[] = [];
  const rows = h("ul.picks", { role: "listbox" });
  const empty = h("p.note", {}, t("championships.noCars"));
  const input = h("input", {
    type: "search", spellcheck: "false", placeholder: t("championships.searchCars"), "aria-label": t("championships.searchCars"),
  });
  const finish = (id: string): void => {
    answer = id;
    dialog.close();
  };
  const mark = (): void => {
    [...rows.children].forEach((child, at) => child.setAttribute("aria-selected", String(at === active)));
    rows.children[active]?.scrollIntoView({ block: "nearest" });
  };
  const draw = (): void => {
    const text = input.value.trim().toLowerCase();
    shown = cars.filter((car) => `${car.name} ${car.maker} ${car.maker_id} ${car.id}`.toLowerCase().includes(text));
    if (active >= shown.length) active = Math.max(0, shown.length - 1);
    rows.replaceChildren(...shown.map((car, at) => h("button.pick", {
      type: "button", role: "option", "aria-selected": String(at === active), "data-key": `pick.${car.id}`,
      onclick: () => finish(car.id), onmousemove: () => { if (active !== at) { active = at; mark(); } },
    }, icon("car"), h("span", {}, car.name), h("em", {}, car.year ? `${car.maker} · ${car.year}` : car.maker))));
    empty.hidden = shown.length > 0;
    rows.hidden = shown.length === 0;
    mark();
  };
  input.addEventListener("input", () => { active = 0; draw(); });
  input.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (shown.length) { active = (active + 1) % shown.length; mark(); }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (shown.length) { active = (active - 1 + shown.length) % shown.length; mark(); }
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (shown[active]) finish(shown[active]!.id);
    }
  });
  const dialog = h("dialog.picker", {},
    h("h2", {}, t("championships.chooseCar")),
    h("label.search", {}, icon("search"), input),
    rows, empty);
  dialog.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape") { event.preventDefault(); dialog.close(); }
  });
  dialog.addEventListener("close", () => { resolve(answer); dialog.remove(); });
  document.body.append(dialog);
  dialog.showModal();
  input.focus();
  draw();
  });
}

/** A field that shows the chosen car's name and opens the searchable list of the game's cars. */
export function carPicker(field: { app: App; key: string; label: string; value?: string; absent: string; change(value: string): void }): HTMLElement {
  const shown = field.value ? gameCar(field.value)?.name ?? field.value : field.absent;
  return h("div.field", {}, h("span", {}, field.label),
    h("button.pick", {
      type: "button", "data-key": field.key,
      onclick: () => void pickGameCar(field.app, field.value).then((id) => { if (id) field.change(id); }),
    }, icon("car"), h("span", {}, shown)));
}

/** Reads the cars of the game once, for the car pickers; without a game there are none. */
export async function readGameCars(app: App): Promise<void> {
  if (known) return;
  const found = await app.ask<GameCar[]>("game_cars");
  if (!found.ok || !found.value) return;
  known = new Map(found.value.map((car) => [car.id, car]));
  document.body.append(h("datalist", { id: "game-cars" }, ...found.value.map((car) => h("option", { value: car.id }, car.name))));
  const makers = new Map(found.value.map((car) => [car.maker_id, car.maker]));
  document.body.append(h("datalist", { id: "makers" }, ...[...makers].map(([id, name]) => h("option", { value: id }, name))));
}

/** Selections of brands begin with this in place of a car's id. */
export const BRAND = "+brand";

export function drivingPanel(p: Panel): HTMLElement[] {
  const { car, data } = p.car;
  const like = gameCar(car.like);
  const same = asLike(car.like);
  const set = (...key: string[]) => (value: unknown) => void p.app.set(p.file, ["data", ...key], value);
  const whole = (key: string) => (value: number | null) => set(key)(value === null ? null : Math.round(value));
  return [
    group(t("cars.driving"),
      h("p.note", {}, t("cars.drivingNote", { car: likeName(car.like) })),
      h("div.pair", {},
        numberField({ key: "data.power", label: t("cars.power"), value: data?.power, unit: "PS", absent: like ? String(like.power) : t("cars.same"), step: 1, change: whole("power") }),
        numberField({ key: "data.weight", label: t("cars.weight"), value: data?.weight, unit: "kg", absent: like ? String(like.weight) : t("cars.same"), step: 1, change: whole("weight") })),
      chooseField({
        key: "data.drive", label: t("cars.drive"), value: data?.drive ?? "",
        choices: [["", like?.drive ? `${same} (${like.drive})` : same], ...DRIVES.map((drive): [string, string] => [drive, `${drive}: ${t(`cars.drive.${drive}`)}`])],
        change: (value) => set("drive")(value || null),
      }),
      !p.car.car.replaces && h("p.note", {}, t("cars.zeroNote")),
      !p.car.car.replaces && buttons(button(t("cars.zero"), () => void fromZero(p, like), { icon: "search", key: "zero", disabled: !known }))),
    group(t("cars.take"),
      h("p.note", {}, t("cars.takeNote")),
      ...TAKES.map((key) => carPicker({ app: p.app, key: `data.take.${key}`, label: t(`cars.take.${key}`), value: data?.take?.[key], absent: same, change: set("take", key) }))),
  ];
}

/** Makes the game's car nearest to these three values the one that all other driving data come from. */
async function fromZero(p: Panel, like: GameCar | undefined): Promise<void> {
  const { data } = p.car;
  const done = await p.app.run<{ like: { name: string }; kept: string[] }>("start_from_zero", {
    car: p.id, weight: data?.weight ?? like?.weight ?? 1200, power: data?.power ?? like?.power ?? 200, drive: data?.drive ?? (like?.drive || "FR"),
  });
  if (!done) return;
  const kept = done.kept.map((part) => t(`cars.take.${part}`)).join(", ");
  p.app.problems([{ code: "", message: t("cars.zeroDone", { car: done.like.name, parts: kept }), severity: "good" }]);
}

/** Where a car's brand is chosen. */
export function brandFields(p: Panel): HTMLElement[] {
  const { app, car } = p;
  const like = gameCar(car.car.like);
  const own = app.project.brands.find((brand) => brand.id === car.car.maker);
  const list = document.getElementById("makers");
  list?.querySelectorAll("[data-own]").forEach((option) => option.remove());
  list?.prepend(...app.project.brands.map((brand) => h("option", { value: brand.id, "data-own": "" }, brand.brand?.name ?? brand.id)));
  return [
    textField({ key: "car.maker", label: t("cars.maker"), value: car.car.maker, absent: like?.maker ?? asLike(car.car.like), list: "makers", change: (value) => void app.set(p.file, ["car", "maker"], value) }),
    buttons(own ? button(t("cars.brandOpen"), () => app.select("cars", `${BRAND}/${own.id}`), { icon: "tag" })
      : button(t("cars.brandNew"), () => brandDialog(p), { icon: "plus", key: "brand.new" })),
  ];
}

const country = (code: string): string => new Intl.DisplayNames([language()], { type: "region" }).of(code) ?? code;
const countries = (): [string, string][] => COUNTRIES.map((code): [string, string] => [code, country(code)]).sort((a, b) => a[1].localeCompare(b[1], language()));

/** The id of a car or brand of that name. */
export const idOf = (name: string, word: "car" | "brand"): string => idFrom(name, word, "_", 32);

function brandDialog(p: Panel): void {
  const wish = { name: "", id: "", country: "IT", logo: "" };
  const { app } = p;
  const dialog = h("dialog.add-car", {}, h("form", {
    onsubmit: (event: Event) => {
      event.preventDefault();
      dialog.close();
      const id = wish.id || idOf(wish.name, "brand");
      void app.run("add_brand", { ...wish, id }).then((done) => done && app.set(p.file, ["car", "maker"], id));
    },
  },
  h("h2", {}, icon("tag"), t("cars.brandNew")),
  textField({ key: "brand.name", label: t("cars.name"), change: (value) => {
    wish.name = value ?? "";
    dialog.querySelector<HTMLInputElement>("[data-key='brand.id']")!.placeholder = idOf(wish.name, "brand");
  } }),
  textField({ key: "brand.id", label: t("cars.id"), change: (value) => (wish.id = value ?? "") }),
  chooseField({ key: "brand.country", label: t("cars.country"), value: wish.country, choices: countries(), change: (value) => (wish.country = value) }),
  pathField({ key: "brand.logo", label: t("cars.logo"), absent: "logo.png", pick: () => app.choose({ kind: "file", title: t("cars.logo"), types: ["png"] }), change: (value) => (wish.logo = value ?? "") }),
  h("p.note", {}, t("cars.logoNote")),
  buttons(h("button.main", { type: "submit", "data-key": "add" }, t("cars.brandNew")), button(t("cancel"), () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
}

export function brandPanel(app: App, entry: BrandEntry): HTMLElement[] {
  const file = `brands/${entry.id}.toml`;
  const { brand } = entry;
  if (!brand) return [h("p.note", {}, t("cars.broken", { file })), ...entry.problems.map((problem) => h("p.wrong", {}, problem.message))];
  const set = (key: string) => (value: unknown) => void app.set(file, [key], value);
  const logo = h("img.brand-logo", { alt: t("cars.logo") });
  void app.bytes(brand.logo).then((bytes) => {
    logo.src = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
    logo.addEventListener("load", () => URL.revokeObjectURL(logo.src), { once: true });
  }, () => logo.replaceWith(h("p.wrong", {}, t("cars.missing"))));
  return [group(t("cars.brand"),
    textField({ key: "name", label: t("cars.name"), value: brand.name, change: (value) => value && set("name")(value) }),
    chooseField({ key: "country", label: t("cars.country"), value: brand.country, choices: countries(), change: set("country") }),
    logo,
    buttons(button(t("cars.logoChange"), () => void app.choose({ kind: "file", title: t("cars.logo"), types: ["png"] })
      .then((source) => source && app.run("put_file", { file: brand.logo, source })), { icon: "image" })),
    numberField({ key: "every_days", label: t("cars.everyDays"), value: brand.every_days, step: 1, change: (value) => set("every_days")(value && Math.round(value)) }),
    h("p.note", {}, t("cars.everyDaysNote")))];
}
