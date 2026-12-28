// What the properties show for a page, its tile and the chosen block.

import type { App } from "../../app.js";
import { h, icon, type Child } from "../../dom.js";
import {
  button, buttons, checkField, chooseField, colourField, fact, group, numberField, textField,
} from "../../fields.js";
import { t } from "../../i18n.js";
import {
  ACTION_FOR_KIND, ACTION_KINDS, DISABLEABLE, HAS_HELP, HAS_TEXT, KIND_ICONS,
  clipBytes, emptyAction, emptyIconButton, emptyShape, itemId, itemLabel, itemSelection, plain,
  type IconButton, type Item, type Page, type PageEntry, type Picture, type Shape, type Tile,
} from "./model.js";
import { pictureImage } from "./pictures.js";

export interface PanelContext {
  app: App;
  entry: PageEntry;
  page: Page;
  file: string;
  pictures: Picture[];
  pages: Page[];
}

function changeItem(ctx: PanelContext, index: number, item: Item): void {
  void ctx.app.run("change_item", { page: ctx.page.name, index, item: plain(item) });
}

function setItem(ctx: PanelContext, index: number, key: string, value: unknown): void {
  void ctx.app.set(ctx.file, ["items", index, key], value);
}

function removeButton(label: string, run: () => void, disabled = false): HTMLButtonElement {
  return h("button.plain", { type: "button", title: label, "aria-label": label, disabled, onclick: run }, icon("trash-2"));
}

function problemsOf(ctx: PanelContext, match: (problem: PageEntry["problems"][number]) => boolean): HTMLElement[] {
  const list = ctx.entry.problems.filter(match);
  if (!list.length) return [];
  return [group(t("menus.problems"), ...list.map((problem) => h("p.wrong", {}, problem.message)))];
}

/** Pictures of the mod by name, each with a small preview. */
function pictureField(ctx: PanelContext, key: string, label: string, value: string | undefined, required: boolean, change: (value: string | null) => void): HTMLElement {
  const list = h("div.pictures", { role: "listbox", "aria-label": label, "data-key": key });
  if (!required) {
    list.append(h(`button.pick${value ? "" : ".selected"}`, { type: "button", role: "option", "aria-selected": String(!value) },
      h("span.menu-thumb.missing", {}, icon("x")), h("span", {}, t("menus.picture.none"))));
  }
  let found = false;
  for (const picture of ctx.pictures) {
    const selected = value === picture.name;
    if (selected) found = true;
    list.append(h(`button.pick${selected ? ".selected" : ""}`, {
      type: "button", role: "option", "aria-selected": String(selected), "data-key": `${key}.${picture.name}`,
      onclick: () => change(picture.name),
    }, pictureImage(ctx.app, picture.name, "menu-thumb"), h("span", {}, picture.name), selected ? icon("check") : null));
  }
  if (value && !found) {
    list.append(h("button.pick.selected.wrong", { type: "button", role: "option", "aria-selected": "true", onclick: () => change(value) },
      h("span.menu-thumb.missing", {}, icon("triangle-alert")), h("span", {}, value)));
  }
  if (!ctx.pictures.length) list.append(h("p.note", {}, t("menus.noPictures")));
  return h("div.field", {}, h("span", {}, label), list);
}

function scalarNumber(ctx: PanelContext, index: number, key: string, label: string, value: number | undefined, options: { step?: number; digits?: number; unit?: string; optional?: boolean } = {}): HTMLElement {
  return numberField({
    key, label, value, step: options.step, digits: options.digits, unit: options.unit,
    change: (next) => {
      if (next === null) {
        if (options.optional) setItem(ctx, index, key, null);
        return;
      }
      setItem(ctx, index, key, next);
    },
  });
}

export function pagePanel(ctx: PanelContext): HTMLElement[] {
  const { app, page, file } = ctx;
  const out: HTMLElement[] = [];
  out.push(...problemsOf(ctx, (problem) => !problem.key?.includes(".items[")));
  const itemChoices: [string, string][] = [["", t("menus.focus.none")]];
  page.items.forEach((item, index) => itemChoices.push([itemId(item, index), itemLabel(item, index)]));
  const backgrounds: [string, string][] = [
    ["", t("menus.background.none")],
    ["dark", t("menus.background.dark")],
    ["menu", t("menus.background.menu")],
  ];
  for (const picture of ctx.pictures) backgrounds.push([picture.name, picture.name]);
  if (page.background && !backgrounds.some(([value]) => value === page.background)) backgrounds.push([page.background, page.background]);
  const saveTile = (patch: Partial<Tile>): void => {
    const tile = { ...page.tile, ...patch };
    void app.run("set_tile", {
      page: page.name, id: tile.id, title: tile.title,
      subtitle: tile.subtitle ?? null, picture: tile.picture ?? null,
    });
  };
  out.push(group(t("menus.page"),
    textField({
      key: "page.title", label: t("menus.field.title"), value: page.title,
      change: (value) => {
        if (value && value !== page.title) void app.run("rename_page", { page: page.name, title: value });
      },
    }),
    textField({ key: "page.subtitle", label: t("menus.field.subtitle"), value: page.subtitle, change: (value) => void app.set(file, ["subtitle"], value) }),
    textField({ key: "page.help", label: t("menus.field.help"), value: page.help, change: (value) => void app.set(file, ["help"], value) }),
    chooseField({
      key: "page.columns", label: t("menus.field.columns"), value: String(page.columns ?? 1),
      choices: [["1", "1"], ["2", "2"], ["3", "3"]],
      change: (value) => void app.set(file, ["columns"], Number(value)),
    }),
    chooseField({
      key: "page.focus", label: t("menus.field.focus"), value: page.focus ?? "",
      choices: itemChoices, change: (value) => void app.set(file, ["focus"], value || null),
    }),
    chooseField({
      key: "page.background", label: t("menus.field.background"), value: page.background ?? "",
      choices: backgrounds, change: (value) => void app.set(file, ["background"], value || null),
    })));
  out.push(...pageTile(ctx, saveTile));
  const hidden = page.items.flatMap((item, index) => (item.hidden ? [{ item, index }] : []));
  if (hidden.length) {
    out.push(group(t("menus.hiddenItems"), h("ul.picks", {}, ...hidden.map(({ item, index }) =>
      h("li", {}, h("button.pick", {
        type: "button", "data-key": `hidden.${index}`, onclick: () => app.select("menus", itemSelection(page.name, index)),
      }, icon("eye-off"), h("span", {}, itemLabel(item, index)), h("em", {}, t(`menus.kind.${item.kind}`))))))));
  }
  return out;
}

function pageTile(ctx: PanelContext, saveTile: (patch: Partial<Tile>) => void): HTMLElement[] {
  const { page } = ctx;
  return [group(t("menus.tile"),
    textField({
      key: "tile.title", label: t("menus.field.tileTitle"), value: page.tile.title,
      change: (value) => {
        if (value) saveTile({ title: clipBytes(value, 32) });
      },
    }),
    textField({
      key: "tile.subtitle", label: t("menus.field.tileSubtitle"), value: page.tile.subtitle,
      change: (value) => saveTile({ subtitle: value ?? undefined }),
    }),
    pictureField(ctx, "tile.picture", t("menus.field.tilePicture"), page.tile.picture, false, (value) => saveTile({ picture: value ?? undefined })))];
}

/** Picks a picture of the mod for a block; when there is none yet, points to the Pictures area. */
function choosePictureDialog(ctx: PanelContext, pick: (name: string) => void): void {
  const dialog = h("dialog.picker", {},
    h("h2", {}, t("menus.picture.choose")),
    ctx.pictures.length
      ? h("ul.picks", { role: "listbox" }, ...ctx.pictures.map((picture) => h("button.pick", {
        type: "button", role: "option", "data-key": `choose.${picture.name}`,
        onclick: () => { pick(picture.name); dialog.close(); },
      }, pictureImage(ctx.app, picture.name, "menu-thumb"), h("span", {}, picture.name))))
      : h("p.note", {}, t("menus.noPictures")),
    h("div.buttons", {},
      !ctx.pictures.length ? h("button.small", {
        type: "button", "data-key": "choose.open-pictures",
        onclick: () => { dialog.close(); ctx.app.select("pictures", null); },
      }, icon("image"), t("menus.picture.open")) : null,
      h("button.small", { type: "button", "data-key": "choose.cancel", onclick: () => dialog.close() }, t("cancel"))));
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
}

export function itemPanel(ctx: PanelContext, index: number): HTMLElement[] {
  const { page } = ctx;
  const item = page.items[index];
  if (!item) return [];
  const out: HTMLElement[] = [];
  out.push(...problemsOf(ctx, (problem) => (problem.key ?? "").includes(`.items[${index}]`)));
  const save = (next: Item): void => changeItem(ctx, index, next);

  const head: Child[] = [
    fact(t("menus.field.kind"), h("span.kind-fact", {}, icon(KIND_ICONS[item.kind] ?? "file"), h("span", {}, t(`menus.kind.${item.kind}`)))),
  ];
  if (HAS_TEXT.has(item.kind)) {
    head.push(textField({
      key: "item.text", label: t("menus.field.text"), value: item.text,
      change: (value) => setItem(ctx, index, "text", value),
    }));
  }
  if (HAS_HELP.has(item.kind)) {
    head.push(textField({
      key: "item.help", label: t("menus.field.help"), value: item.help,
      change: (value) => setItem(ctx, index, "help", value),
    }));
  }
  if (item.kind === "button") {
    head.push(textField({
      key: "item.value", label: t("menus.field.value"), value: typeof item.value === "string" ? item.value : undefined,
      change: (value) => setItem(ctx, index, "value", value),
    }));
    head.push(pictureField(ctx, "item.picture", t("menus.field.picture"), item.picture, false, (value) => setItem(ctx, index, "picture", value)));
  }
  if (item.kind === "toggle") {
    head.push(checkField({ key: "item.on", label: t("menus.field.on"), value: !!item.on, change: (on) => setItem(ctx, index, "on", on) }));
  }
  if (item.kind === "input") {
    head.push(textField({
      key: "item.value", label: t("menus.field.value"), value: typeof item.value === "string" ? item.value : "",
      change: (value) => setItem(ctx, index, "value", value ?? ""),
    }));
    head.push(numberField({
      key: "item.maxLength", label: t("menus.field.maxLength"), value: item.max_length, step: 1, digits: 0,
      change: (value) => setItem(ctx, index, "max_length", value === null ? null : Math.max(1, Math.round(value))),
    }));
  }
  if (item.kind === "slider") {
    head.push(numberField({ key: "item.min", label: t("menus.field.min"), value: item.min, change: (value) => { if (value !== null) setItem(ctx, index, "min", value); } }));
    head.push(numberField({ key: "item.max", label: t("menus.field.max"), value: item.max, change: (value) => { if (value !== null) setItem(ctx, index, "max", value); } }));
    head.push(numberField({ key: "item.step", label: t("menus.field.step"), value: item.step, change: (value) => { if (value !== null) setItem(ctx, index, "step", value); } }));
    head.push(numberField({ key: "item.value", label: t("menus.field.value"), value: typeof item.value === "number" ? item.value : undefined, change: (value) => { if (value !== null) setItem(ctx, index, "value", value); } }));
    head.push(textField({ key: "item.unit", label: t("menus.field.unit"), value: item.unit, change: (value) => setItem(ctx, index, "unit", value) }));
  }
  if (item.kind === "progress") {
    head.push(numberField({ key: "item.value", label: t("menus.field.value"), value: typeof item.value === "number" ? item.value : 0, change: (value) => { if (value !== null) setItem(ctx, index, "value", value); } }));
    head.push(numberField({ key: "item.max", label: t("menus.field.max"), value: item.max, change: (value) => { if (value !== null) setItem(ctx, index, "max", value); } }));
  }
  if (item.kind === "picture") {
    if (!item.picture) {
      head.push(h("div.field", {}, h("span", {}, t("menus.field.picture")),
        button(t("menus.picture.choose"), () => choosePictureDialog(ctx, (name) => setItem(ctx, index, "picture", name)), { icon: "image", key: "item.picture.choose" })));
    } else {
      head.push(pictureField(ctx, "item.picture", t("menus.field.picture"), item.picture, false, (value) => setItem(ctx, index, "picture", value)));
    }
    head.push(scalarNumber(ctx, index, "width", t("menus.field.width"), item.width, { optional: true, step: 1, digits: 0 }));
    head.push(scalarNumber(ctx, index, "height", t("menus.field.height"), item.height, { optional: true, step: 1, digits: 0 }));
    const rect = ctx.entry.layout.find((one) => one.item === index && one.part === "picture");
    if (rect) head.push(h("p.note", {}, t("menus.picture.size", { width: Math.round(rect.width), height: Math.round(rect.height) })));
  }
  if (item.kind === "seek") {
    head.push(numberField({ key: "item.value", label: t("menus.field.value"), value: typeof item.value === "number" ? item.value : 0, change: (value) => { if (value !== null) setItem(ctx, index, "value", value); } }));
    head.push(numberField({ key: "item.max", label: t("menus.field.max"), value: item.max, change: (value) => { if (value !== null) setItem(ctx, index, "max", value); } }));
    head.push(scalarNumber(ctx, index, "step", t("menus.field.step"), item.step, { optional: true, step: 1, digits: 0 }));
    head.push(textField({ key: "item.left", label: t("menus.field.left"), value: item.left, change: (value) => setItem(ctx, index, "left", value) }));
    head.push(textField({ key: "item.right", label: t("menus.field.right"), value: item.right, change: (value) => setItem(ctx, index, "right", value) }));
  }
  if (item.kind === "canvas") {
    head.push(numberField({ key: "item.width", label: t("menus.field.width"), value: item.width, step: 1, digits: 0, change: (value) => { if (value !== null) setItem(ctx, index, "width", Math.round(value)); } }));
    head.push(numberField({ key: "item.height", label: t("menus.field.height"), value: item.height, step: 1, digits: 0, change: (value) => { if (value !== null) setItem(ctx, index, "height", Math.round(value)); } }));
  }
  if (DISABLEABLE.has(item.kind)) {
    head.push(checkField({ key: "item.disabled", label: t("menus.field.disabled"), value: !!item.disabled, change: (on) => setItem(ctx, index, "disabled", on || null) }));
  }
  head.push(checkField({ key: "item.hidden", label: t("menus.field.hidden"), value: !!item.hidden, change: (on) => setItem(ctx, index, "hidden", on || null) }));
  out.push(group(t("menus.item"), ...head));

  if (item.kind === "choice") out.push(...choicePanels(item, save));
  if (item.kind === "table") out.push(...tablePanels(item, save));
  if (item.kind === "cars") out.push(...carsPanels(ctx, item, save));
  if (item.kind === "canvas") out.push(...canvasPanels(ctx, item, save));
  if (item.kind === "icons") out.push(...iconsPanels(ctx, index, item, save));
  if (ACTION_FOR_KIND.has(item.kind)) out.push(actionPanel(ctx, item, save));
  return out;
}

function choicePanels(item: Item, save: (next: Item) => void): HTMLElement[] {
  const options = item.options ?? [];
  const setOptions = (next: string[], index?: number): void => {
    const clamped = Math.max(0, Math.min(next.length - 1, index ?? (item.index ?? 0)));
    save({ ...item, options: next, index: next.length ? clamped : 0 });
  };
  const rows = options.map((option, at) => h("div.with-button", {},
    textField({
      key: `options.${at}`, label: t("menus.field.option", { n: at + 1 }), value: option,
      change: (value) => setOptions(options.map((old, n) => (n === at ? value ?? "" : old))),
    }),
    removeButton(t("menus.remove"), () => setOptions(options.filter((_, n) => n !== at), item.index && item.index > at ? item.index - 1 : item.index), options.length <= 1)));
  const current: [string, string][] = options.map((option, at) => [String(at), option || `#${at + 1}`]);
  return [group(t("menus.field.options"),
    ...rows,
    buttons(
      button(t("menus.item.addOption"), () => setOptions([...options, ""]), { icon: "plus", disabled: options.length >= 100, key: "add-option" }),
    ),
    chooseField({
      key: "item.index", label: t("menus.field.index"), value: String(item.index ?? 0),
      choices: current.length ? current : [["0", ""]],
      change: (value) => save({ ...item, index: Number(value) }),
    }))];
}

function tablePanels(item: Item, save: (next: Item) => void): HTMLElement[] {
  const head = item.head ?? [];
  const rows = item.rows ?? [];
  const columns = Math.max(1, head.length || rows[0]?.length || 1);
  const out: HTMLElement[] = [];
  if (head.length) {
    out.push(group(t("menus.field.head"),
      ...head.map((column, at) => h("div.with-button", {},
        textField({
          key: `head.${at}`, label: t("menus.field.column", { n: at + 1 }), value: column,
          change: (value) => save({ ...item, head: head.map((old, n) => (n === at ? value ?? "" : old)) }),
        }),
        removeButton(t("menus.remove"), () => {
          const nextHead = head.filter((_, n) => n !== at);
          const nextRows = rows.map((row) => row.filter((_, n) => n !== at));
          save({ ...item, head: nextHead.length ? nextHead : undefined, rows: nextRows.map((row) => row.length ? row : [""]) });
        }, head.length <= 1))),
      buttons(button(t("menus.item.addColumn"), () => {
        const nextHead = [...head, t("menus.field.newColumn", { n: head.length + 1 })];
        save({ ...item, head: nextHead, rows: rows.map((row) => [...row, ""]) });
      }, { icon: "plus", disabled: head.length >= 8, key: "add-column" }))));
  }
  const rowElements = rows.map((row, r) => h("div.table-row-edit", {},
    h("div.row-head", {}, h("span", {}, t("menus.field.row", { n: r + 1 })),
      item.marked === r ? h("em", {}, t("menus.field.markedRow")) : null,
      removeButton(t("menus.remove"), () => {
        const next = rows.filter((_, n) => n !== r);
        const marked = item.marked === undefined ? undefined : item.marked === r ? undefined : item.marked > r ? item.marked - 1 : item.marked;
        save({ ...item, rows: next, marked });
      })),
    h("div.cells", { style: `grid-template-columns:repeat(${columns},1fr)` },
      ...Array.from({ length: columns }, (_, c) => textField({
        key: `rows.${r}.${c}`, label: head[c] ?? t("menus.field.column", { n: c + 1 }), value: row[c] ?? "",
        change: (value) => save({
          ...item,
          rows: rows.map((oldRow, rr) => (rr === r ? Array.from({ length: columns }, (_, cc) => (cc === c ? value ?? "" : oldRow[cc] ?? "")) : oldRow)),
        }),
      })))));
  out.push(group(t("menus.field.rows"),
    ...rowElements,
    buttons(button(t("menus.item.addRow"), () => save({ ...item, rows: [...rows, Array.from({ length: columns }, () => "")] }), { icon: "plus", disabled: rows.length >= 1000, key: "add-row" })),
    chooseField({
      key: "item.marked", label: t("menus.field.marked"), value: item.marked !== undefined && item.marked >= 0 ? String(item.marked) : "",
      choices: [["", t("menus.field.none")], ...rows.map((_, r) => [String(r), t("menus.field.row", { n: r + 1 })] as [string, string])],
      change: (value) => save({ ...item, marked: value === "" ? undefined : Number(value) }),
    })));
  return out;
}

function carsPanels(ctx: PanelContext, item: Item, save: (next: Item) => void): HTMLElement[] {
  const cars = item.cars ?? [];
  const out: HTMLElement[] = [];
  if (ctx.app.project.cars.length) {
    out.push(group(t("menus.field.carsFromMod"), h("ul.picks", {}, ...ctx.app.project.cars.map((car) => {
      const chosen = cars.includes(car.id);
      return h("li", {}, h(`button.pick${chosen ? ".selected" : ""}`, {
        type: "button", "aria-pressed": String(chosen), "data-key": `car.${car.id}`,
        onclick: () => save({ ...item, cars: chosen ? cars.filter((id) => id !== car.id) : [...cars, car.id] }),
      }, icon("car"), h("span", {}, car.car?.car.name ?? car.id), chosen ? icon("check") : null));
    }))));
  }
  out.push(group(t("menus.field.cars"),
    ...cars.map((car, at) => h("div.with-button", {},
      textField({
        key: `cars.${at}`, label: t("menus.field.car", { n: at + 1 }), value: car,
        change: (value) => save({ ...item, cars: cars.map((old, n) => (n === at ? value ?? "" : old)) }),
      }),
      removeButton(t("menus.remove"), () => save({ ...item, cars: cars.filter((_, n) => n !== at) })))),
    buttons(button(t("menus.item.addCar"), () => save({ ...item, cars: [...cars, ""] }), { icon: "plus", disabled: cars.length >= 500, key: "add-car" }))));
  return out;
}

function canvasPanels(ctx: PanelContext, item: Item, save: (next: Item) => void): HTMLElement[] {
  const shapes = item.draw ?? [];
  const replaceShape = (at: number, shape: Shape): void => save({ ...item, draw: shapes.map((old, n) => (n === at ? shape : old)) });
  const blocks = shapes.map((shape, at) => {
    const header = h("div.row-head", {}, h("span", {}, t(`menus.shape.${shape.shape}`)),
      removeButton(t("menus.remove"), () => save({ ...item, draw: shapes.filter((_, n) => n !== at) })));
    const fields: Child[] = [
      chooseField({
        key: `shape.${at}.shape`, label: t("menus.field.shape"), value: shape.shape,
        choices: [["text", t("menus.shape.text")], ["rect", t("menus.shape.rect")], ["picture", t("menus.shape.picture")]],
        change: (value) => replaceShape(at, emptyShape(value, ctx.pictures[0]?.name)),
      }),
      h("div.pair", {},
        numberField({ key: `shape.${at}.x`, label: t("menus.field.x"), value: shape.x, change: (value) => { if (value !== null) replaceShape(at, { ...shape, x: value }); } }),
        numberField({ key: `shape.${at}.y`, label: t("menus.field.y"), value: shape.y, change: (value) => { if (value !== null) replaceShape(at, { ...shape, y: value }); } })),
    ];
    if (shape.shape === "text") {
      fields.push(
        textField({ key: `shape.${at}.text`, label: t("menus.field.text"), value: shape.text, change: (value) => replaceShape(at, { ...shape, text: value ?? "" }) }),
        numberField({ key: `shape.${at}.size`, label: t("menus.field.size"), value: shape.size, step: 1, digits: 0, change: (value) => replaceShape(at, { ...shape, size: value === null ? undefined : Math.round(value) }) }),
        colourField({ key: `shape.${at}.colour`, label: t("menus.field.colour"), value: shape.colour ?? "#ffffff", change: (value) => replaceShape(at, { ...shape, colour: value }) }),
        chooseField({
          key: `shape.${at}.align`, label: t("menus.field.align"), value: shape.align ?? "left",
          choices: [["left", t("menus.align.left")], ["centre", t("menus.align.centre")], ["right", t("menus.align.right")]],
          change: (value) => replaceShape(at, { ...shape, align: value }),
        }),
      );
    } else if (shape.shape === "rect") {
      fields.push(
        h("div.pair", {},
          numberField({ key: `shape.${at}.width`, label: t("menus.field.width"), value: shape.width, change: (value) => { if (value !== null) replaceShape(at, { ...shape, width: value }); } }),
          numberField({ key: `shape.${at}.height`, label: t("menus.field.height"), value: shape.height, change: (value) => { if (value !== null) replaceShape(at, { ...shape, height: value }); } })),
        colourField({ key: `shape.${at}.colour`, label: t("menus.field.colour"), value: shape.colour ?? "#f08a1d", change: (value) => replaceShape(at, { ...shape, colour: value }) }),
      );
    } else {
      fields.push(
        h("div.pair", {},
          numberField({ key: `shape.${at}.width`, label: t("menus.field.width"), value: shape.width, change: (value) => { if (value !== null) replaceShape(at, { ...shape, width: value }); } }),
          numberField({ key: `shape.${at}.height`, label: t("menus.field.height"), value: shape.height, change: (value) => { if (value !== null) replaceShape(at, { ...shape, height: value }); } })),
        pictureField(ctx, `shape.${at}.picture`, t("menus.field.picture"), shape.picture, true, (value) => { if (value) replaceShape(at, { ...shape, picture: value }); }),
        numberField({ key: `shape.${at}.opacity`, label: t("menus.field.opacity"), value: shape.opacity, step: 0.05, digits: 2, change: (value) => replaceShape(at, { ...shape, opacity: value === null ? undefined : value }) }),
      );
    }
    return h("div.shape-edit", {}, header, ...fields);
  });
  return [group(t("menus.item.shapes"),
    ...blocks,
    buttons(
      button(t("menus.canvas.addText"), () => save({ ...item, draw: [...shapes, emptyShape("text")] }), { icon: "file", disabled: shapes.length >= 64, key: "add-text" }),
      button(t("menus.canvas.addRect"), () => save({ ...item, draw: [...shapes, emptyShape("rect")] }), { icon: "square", disabled: shapes.length >= 64, key: "add-rect" }),
      button(t("menus.canvas.addPicture"), () => save({ ...item, draw: [...shapes, emptyShape("picture", ctx.pictures[0]?.name)] }), { icon: "image", disabled: shapes.length >= 64, key: "add-picture" })))];
}

function iconsPanels(ctx: PanelContext, index: number, item: Item, save: (next: Item) => void): HTMLElement[] {
  const buttonsList = item.buttons ?? [];
  const replace = (at: number, button: IconButton): void => save({ ...item, buttons: buttonsList.map((old, n) => (n === at ? button : old)) });
  const blocks = buttonsList.map((one, at) => h("div.shape-edit", {},
    h("div.row-head", {}, h("span", {}, t("menus.field.iconButton", { n: at + 1 })),
      removeButton(t("menus.remove"), () => save({ ...item, buttons: buttonsList.filter((_, n) => n !== at) }), buttonsList.length <= 1)),
    pictureField(ctx, `buttons.${at}.picture`, t("menus.field.picture"), one.picture, true, (value) => { if (value) replace(at, { ...one, picture: value }); }),
    textField({ key: `buttons.${at}.help`, label: t("menus.field.help"), value: one.help, change: (value) => replace(at, { ...one, help: value ?? undefined }) })));
  return [group(t("menus.field.iconButtons"),
    checkField({ key: "item.large", label: t("menus.field.large"), value: !!item.large, change: (on) => setItem(ctx, index, "large", on || null) }),
    ...blocks,
    buttons(button(t("menus.item.addIcon"), () => save({ ...item, buttons: [...buttonsList, emptyIconButton(buttonsList.length, ctx.pictures[0]?.name)] }), { icon: "plus", disabled: buttonsList.length >= 8, key: "add-icon" })))];
}

function actionPanel(ctx: PanelContext, item: Item, save: (next: Item) => void): HTMLElement {
  const action = item.action;
  const kind = action?.kind ?? "none";
  const choices: [string, string][] = [["none", t("menus.action.none")], ...ACTION_KINDS.map((one) => [one, t(`menus.action.${one}`)] as [string, string])];
  const fields: Child[] = [
    chooseField({
      key: "action.kind", label: t("menus.action.kind"), value: kind, choices,
      change: (value) => save({ ...item, action: value === "none" ? undefined : emptyAction(value, item.kind, ctx.pages, ctx.page.name) }),
    }),
  ];
  if (action && action.kind === "open_page") {
    const pages = ctx.pages.map((page) => [page.name, page.title] as [string, string]);
    if (action.page && !pages.some(([name]) => name === action.page)) pages.push([action.page, action.page]);
    fields.push(chooseField({
      key: "action.page", label: t("menus.action.page"), value: action.page ?? "",
      choices: pages, change: (value) => save({ ...item, action: { ...action, page: value } }),
    }));
  } else if (action && action.kind === "race") {
    fields.push(
      textField({ key: "action.car", label: t("menus.action.car"), value: action.car, change: (value) => save({ ...item, action: { ...action, car: value ?? "" } }) }),
      textField({ key: "action.course", label: t("menus.action.course"), value: action.course, change: (value) => save({ ...item, action: { ...action, course: value ?? "" } }) }),
      numberField({ key: "action.laps", label: t("menus.action.laps"), value: action.laps, step: 1, digits: 0, change: (value) => save({ ...item, action: { ...action, laps: value === null ? undefined : Math.round(value) } }) }),
    );
  } else if (action && action.kind === "sound") {
    fields.push(
      textField({ key: "action.name", label: t("menus.action.soundName"), value: action.name, change: (value) => save({ ...item, action: { ...action, name: value ?? "" } }) }),
      numberField({ key: "action.volume", label: t("menus.action.volume"), value: action.volume, step: 0.05, digits: 2, change: (value) => save({ ...item, action: { ...action, volume: value === null ? undefined : value } }) }),
    );
  } else if (action && action.kind === "message") {
    fields.push(textField({ key: "action.text", label: t("menus.action.text"), value: action.text, change: (value) => save({ ...item, action: { ...action, text: value ?? "" } }) }));
  } else if (action && action.kind === "set_switch") {
    const follows = item.kind === "toggle";
    const values: [string, string][] = follows
      ? [["", t("menus.action.follow")], ["true", t("menus.action.on")], ["false", t("menus.action.off")]]
      : [["true", t("menus.action.on")], ["false", t("menus.action.off")]];
    fields.push(
      textField({ key: "action.key", label: t("menus.action.switch"), value: action.key, change: (value) => save({ ...item, action: { ...action, key: value ?? "" } }) }),
      chooseField({
        key: "action.value", label: t("menus.action.value"), value: action.value === undefined ? "" : String(action.value), choices: values,
        change: (value) => save({ ...item, action: { ...action, value: value === "" ? undefined : value === "true" } }),
      }));
  } else if (action && action.kind === "set_number") {
    const optional = ["slider", "seek", "choice", "table"].includes(item.kind);
    fields.push(textField({ key: "action.key", label: t("menus.action.number"), value: action.key, change: (value) => save({ ...item, action: { ...action, key: value ?? "" } }) }));
    fields.push(numberField({
      key: "action.value", label: t("menus.action.value"), value: typeof action.value === "number" ? action.value : undefined,
      absent: optional ? t("menus.action.followItem") : undefined, step: 1, digits: 0,
      change: (value) => {
        if (value === null) {
          if (optional) save({ ...item, action: { ...action, value: undefined } });
          return;
        }
        save({ ...item, action: { ...action, value: Math.round(value) } });
      },
    }));
  }
  return group(t("menus.action"), ...fields);
}
