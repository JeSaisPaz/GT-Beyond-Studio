// Data: the game's own cars, changed. A table of all of them, search, maker filter, sorting,
// values changed in the table, parts taken over whole from another car, and the picture on the right.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon, type Child } from "../../dom.js";
import { button, buttons, chooseField, fact, group, numberField } from "../../fields.js";
import { number, t } from "../../i18n.js";

interface GameCar {
  id: string;
  name: string;
  maker: string;
  maker_id: string;
  year: number;
  price: number;
  power: number;
  weight: number;
  drive: string;
}

interface Field {
  key: string;
  name: string;
  unit: string;
  min?: number;
  max?: number;
  choices?: string[];
}

interface Part {
  key: string;
  table: string;
  name: string;
}

interface CarChange {
  price?: number;
  year?: number;
  power?: number;
  weight?: number;
  drive?: string;
  take?: Record<string, string>;
}

type ChangesMap = Record<string, CarChange>;

interface ChangesReply {
  changes: ChangesMap;
  problems: Problem[];
}

interface ListReply {
  cars: GameCar[];
  total: number;
  makers: string[];
  fields: Field[];
  parts: Part[];
  drives: string[];
}

const COLS = ["name", "maker", "year", "price", "power", "weight", "drive"] as const;
type Col = (typeof COLS)[number];
type EditCol = "year" | "price" | "power" | "weight" | "drive";
const UNITS: Partial<Record<Col, string>> = {
  price: "data.unit.price",
  power: "data.unit.power",
  weight: "data.unit.weight",
};
const ROW_HEIGHT = 32;
const OVERSCAN = 8;

const isEdit = (col: Col): col is EditCol => col !== "name" && col !== "maker";

interface CarView {
  car: GameCar;
  lowName: string;
  lowMaker: string;
  lowId: string;
}

/** How many cars of the game are changed in the open project, for the tree. */
let changedCount = 0;

function tree(): TreeNode[] {
  return [{ id: "", label: t("data.title"), icon: "table", note: changedCount ? String(changedCount) : undefined }];
}

function hasChange(changes: ChangesMap, id: string): boolean {
  const c = changes[id];
  if (!c) return false;
  return c.price !== undefined || c.year !== undefined || c.power !== undefined || c.weight !== undefined
    || c.drive !== undefined || !!c.take && Object.keys(c.take).length > 0;
}

function changedField(c: CarChange | undefined, col: EditCol): boolean {
  if (!c) return false;
  if (col === "drive") return c.drive !== undefined;
  return c[col] !== undefined;
}

function effectiveNumber(car: GameCar, c: CarChange | undefined, col: EditCol): number {
  if (col === "year") return c?.year ?? car.year;
  if (col === "price") return c?.price ?? car.price;
  if (col === "power") return c?.power ?? car.power;
  return c?.weight ?? car.weight;
}

function originalNumber(car: GameCar, col: EditCol): number {
  if (col === "year") return car.year;
  if (col === "price") return car.price;
  if (col === "power") return car.power;
  return car.weight;
}

function effectiveDrive(car: GameCar, c: CarChange | undefined): string {
  return c?.drive ?? car.drive;
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  changedCount = 0;
  const S = {
    cars: null as GameCar[] | null,
    total: 0,
    makers: [] as string[],
    fields: [] as Field[],
    fieldByKey: new Map<string, Field>(),
    parts: [] as Part[],
    drives: [] as string[],
    byId: new Map<string, CarView>(),
    all: [] as CarView[],
    view: [] as CarView[],
    changes: {} as ChangesMap,
    problems: [] as Problem[],
    query: "",
    maker: "",
    onlyChanged: false,
    sort: "name" as Col,
    desc: false,
    selected: new Set<string>(),
    primary: null as string | null,
    anchor: null as string | null,
    active: null as { car: string; col: Col } | null,
    editing: null as { car: string; col: EditCol; initial?: string } | null,
    editEl: null as HTMLInputElement | HTMLSelectElement | null,
    editFresh: false,
    focusPriority: false,
    localError: "",
    loading: false,
    gameError: null as { code: string; message: string } | null,
    revision: "",
  };
  let changeToken = 0;
  let scrollFrame = 0;
  const pictures = new Map<string, string | null>();
  const pendingPictures = new Map<string, Promise<string | null>>();
  const donorCache = new Map<string, GameCar[]>();

  // --- the fixed page ---
  const search = h("input", {
    type: "text", spellcheck: "false", autocomplete: "off", "data-key": "search",
    placeholder: t("data.searchPlaceholder"),
  });
  const searchBox = h("label.data-search", {}, icon("search"), search);
  const makerAll = h("option", { value: "" }, t("data.allMakers"));
  const makerSelect = h("select", { "data-key": "maker", "aria-label": t("data.allMakers") }, makerAll);
  const count = h("span.data-count");
  const bar = h("div.data-bar", {}, searchBox, h("label.data-maker", {}, makerSelect), count);

  const errorBar = h("div.data-error", { role: "alert", hidden: true });

  const heads = new Map<Col, { button: HTMLButtonElement; label: HTMLSpanElement; unit: HTMLElement }>();
  const headRow = h("div.table-head", { role: "row" }, ...COLS.map((col) => {
    const label = h("span.label");
    const unit = h("em.u");
    const mark = h("span.sortmark", {}, icon("chevron-down"));
    const button = h("button.th", {
      type: "button", role: "columnheader", "data-sort": col, onclick: () => sortBy(col),
    }, label, unit, mark);
    heads.set(col, { button, label, unit });
    return button;
  }));

  const canvas = h("div.table-canvas");
  const rowsLayer = h("div.table-rows");
  canvas.append(rowsLayer);
  const body = h("div.table-body", {
    role: "rowgroup", tabindex: 0, "aria-label": t("data.title"),
    onscroll: () => {
      if (scrollFrame) return;
      scrollFrame = requestAnimationFrame(() => {
        scrollFrame = 0;
        renderRows();
      });
    },
    onkeydown: (event: KeyboardEvent) => onTableKey(event),
  }, canvas);
  const overlay = h("div.data-overlay", { hidden: true });
  const table = h("div.data-table", { role: "grid" }, headRow, body, overlay);
  const main = h("div.data-main", {}, bar, errorBar, table);
  const empty = h("div.data-empty", { hidden: true });
  const root = h("div.data", {}, main, empty);
  holder.append(root);

  // --- trying the game, and the project's changes ---
  function renderPlace(): void {
    if (S.loading && !S.cars) {
      main.hidden = true;
      empty.hidden = false;
      empty.replaceChildren(h("div.empty", {}, h("p.note", {}, t("data.loading"))));
      panel.replaceChildren();
      return;
    }
    if (S.gameError || !S.cars) {
      main.hidden = true;
      empty.hidden = false;
      const p = S.gameError;
      const generic = !p || p.code === "E_NO_GAME" || p.code === "E_DATA_GAME";
      const text = generic ? t("data.noGame") : p.message;
      empty.replaceChildren(h("div.empty", {},
        h("p", {}, text),
        button(t("data.chooseGame"), () => void chooseGame(), { kind: "main", icon: "folder-open", key: "chooseGame" })));
      panel.replaceChildren();
      return;
    }
    empty.hidden = true;
    main.hidden = false;
  }

  async function chooseGame(): Promise<void> {
    const folder = await app.choose({ kind: "folder", title: t("data.chooseGame") });
    if (!folder) return;
    pictures.clear();
    pendingPictures.clear();
    donorCache.clear();
    S.gameError = null;
    S.cars = null;
    S.loading = false;
    await app.run("set_setting", { name: "game", value: folder });
    if (!S.loading && !S.cars) void loadAll();
  }

  async function loadAll(force = false): Promise<void> {
    if (S.loading && !force) return;
    changeToken++;
    S.loading = true;
    S.gameError = null;
    S.localError = "";
    renderPlace();
    const reply = await app.ask<ListReply>("list_cars", {});
    if (!reply.ok || !reply.value) {
      const p = reply.problems[0];
      S.gameError = { code: p?.code ?? "E_NO_GAME", message: p?.message ?? t("data.noGame") };
      S.loading = false;
      S.cars = null;
      renderPlace();
      return;
    }
    const value = reply.value;
    S.cars = value.cars;
    S.total = value.total;
    S.makers = value.makers;
    S.fields = value.fields;
    S.fieldByKey = new Map(value.fields.map((f) => [f.key, f]));
    S.parts = value.parts;
    S.drives = value.drives;
    S.byId = new Map();
    S.all = value.cars.map((car) => {
      const view: CarView = { car, lowName: car.name.toLowerCase(), lowMaker: car.maker.toLowerCase(), lowId: car.id.toLowerCase() };
      S.byId.set(car.id, view);
      return view;
    });
    updateMakers();
    const replyChanges = await app.ask<ChangesReply>("data_changes", {});
    if (replyChanges.ok && replyChanges.value) {
      S.changes = replyChanges.value.changes ?? {};
      S.problems = replyChanges.value.problems ?? [];
    } else {
      S.changes = {};
      S.problems = replyChanges.problems;
    }
    changedCount = Object.keys(S.changes).length;
    S.loading = false;
    S.revision = app.project.revision;
    S.selected.clear();
    S.primary = null;
    S.active = null;
    computeView();
    if (!S.primary && S.view[0]) {
      S.selected.add(S.view[0].car.id);
      S.primary = S.view[0].car.id;
      S.active = { car: S.primary, col: "price" };
      app.select("data", S.primary);
    } else {
      renderAll();
    }
    app.refresh();
  }

  async function reloadChanges(revision: string): Promise<void> {
    const token = ++changeToken;
    const reply = await app.ask<ChangesReply>("data_changes", {});
    if (token !== changeToken) return;
    S.revision = revision;
    S.localError = "";
    if (reply.ok && reply.value) {
      S.changes = reply.value.changes ?? {};
      S.problems = reply.value.problems ?? [];
    } else {
      S.changes = {};
      S.problems = reply.problems;
    }
    changedCount = Object.keys(S.changes).length;
    app.refresh();
    renderAll();
  }

  function updateMakers(): void {
    makerSelect.replaceChildren(makerAll, ...S.makers.map((maker) => h("option", { value: maker }, maker)));
    makerAll.textContent = t("data.allMakers");
    makerSelect.value = S.maker;
  }

  function syncSelection(): void {
    const selected = app.selected("data");
    if (selected === "") {
      if (S.selected.size) {
        S.selected.clear();
        S.primary = null;
        S.anchor = null;
        S.active = null;
        S.editing = null;
        S.editEl = null;
      }
      return;
    }
    if (selected && S.byId.has(selected) && selected !== S.primary) {
      S.selected = new Set([selected]);
      S.primary = selected;
      S.anchor = selected;
      S.active = { car: selected, col: S.active?.col ?? "price" };
    }
  }

  // --- the table ---
  function computeView(): void {
    const q = S.query.trim().toLowerCase();
    const out: CarView[] = [];
    for (const view of S.all) {
      const car = view.car;
      if (q && !view.lowName.includes(q) && !view.lowMaker.includes(q) && !String(car.year).includes(q) && !view.lowId.includes(q)) continue;
      if (S.maker && car.maker !== S.maker) continue;
      if (S.onlyChanged && !hasChange(S.changes, car.id)) continue;
      out.push(view);
    }
    const col = S.sort;
    const text = (view: CarView): string => col === "name" ? view.lowName : col === "maker" ? view.lowMaker : effectiveDrive(view.car, S.changes[view.car.id]).toLowerCase();
    const num = (view: CarView): number => {
      if (col === "year" || col === "price" || col === "power" || col === "weight") {
        return effectiveNumber(view.car, S.changes[view.car.id], col);
      }
      return 0;
    };
    out.sort((a, b) => {
      const cmp = col === "name" || col === "maker" || col === "drive"
        ? text(a) < text(b) ? -1 : text(a) > text(b) ? 1 : 0
        : num(a) - num(b);
      const tied = cmp !== 0 ? cmp : a.lowId < b.lowId ? -1 : a.lowId > b.lowId ? 1 : 0;
      return S.desc ? -tied : tied;
    });
    S.view = out;
    if (S.active && !out.some((v) => v.car.id === S.active!.car)) S.active = null;
    if (S.editing && !out.some((v) => v.car.id === S.editing!.car)) {
      S.editing = null;
      S.editEl = null;
    }
  }

  function updateChrome(): void {
    search.placeholder = t("data.searchPlaceholder");
    search.setAttribute("aria-label", t("data.searchPlaceholder"));
    makerAll.textContent = t("data.allMakers");
    const shown = S.view.length;
    count.textContent = shown === S.total ? t("data.countAll", { n: shown }) : t("data.countSome", { shown, total: S.total });
  }

  function renderHeader(): void {
    for (const col of COLS) {
      const head = heads.get(col)!;
      const label = t(`data.col.${col}`);
      head.label.textContent = label;
      head.unit.textContent = UNITS[col] ? t(UNITS[col]!) : "";
      head.button.title = t("data.sortBy", { name: label });
      head.button.setAttribute("aria-label", t("data.sortBy", { name: label }));
      if (S.sort === col) head.button.setAttribute("aria-sort", S.desc ? "descending" : "ascending");
      else head.button.removeAttribute("aria-sort");
    }
  }

  function renderErrorBar(): void {
    const messages: string[] = [];
    if (S.localError) messages.push(S.localError);
    for (const p of S.problems) messages.push(p.message);
    if (!messages.length) {
      errorBar.hidden = true;
      errorBar.replaceChildren();
      return;
    }
    errorBar.hidden = false;
    errorBar.replaceChildren(...[
      icon("circle-alert"),
      h("span", {}, messages[0]),
      ...(messages.length > 1 ? [h("em", {}, t("data.moreProblems", { n: messages.length - 1 }))] : []),
    ]);
  }

  function renderRows(): void {
    const total = S.view.length;
    canvas.style.height = `${total * ROW_HEIGHT}px`;
    renderOverlay();
    if (!total) {
      rowsLayer.replaceChildren();
      return;
    }
    const height = body.clientHeight || 600;
    const first = Math.max(0, Math.floor(body.scrollTop / ROW_HEIGHT) - OVERSCAN);
    const last = Math.min(total, Math.ceil((body.scrollTop + height) / ROW_HEIGHT) + OVERSCAN);
    const indices: number[] = [];
    for (let i = first; i < last; i++) indices.push(i);
    if (S.editing) {
      const at = S.view.findIndex((v) => v.car.id === S.editing!.car);
      if (at >= 0 && !indices.includes(at)) indices.push(at);
    }
    const focusInside = body.contains(document.activeElement);
    S.editEl = null;
    rowsLayer.replaceChildren(...indices.map((index) => buildRow(S.view[index]!, index)));
    if (S.editing && S.editEl) {
      const el = S.editEl as HTMLInputElement | HTMLSelectElement;
      el.focus({ preventScroll: true });
      if (S.editFresh) {
        S.editFresh = false;
        if (el instanceof HTMLInputElement) {
          if (S.editing?.initial !== undefined) el.setSelectionRange(el.value.length, el.value.length);
          else el.select();
        }
      }
    } else if ((focusInside || S.focusPriority) && S.active) {
      S.focusPriority = false;
      focusCell(S.active.car, S.active.col);
    } else {
      S.focusPriority = false;
    }
  }

  function renderOverlay(): void {
    if (S.view.length) {
      overlay.hidden = true;
      return;
    }
    overlay.hidden = false;
    if (S.total === 0) {
      overlay.replaceChildren(h("p.note", {}, t("data.noCars")));
    } else if (S.query.trim() || S.maker) {
      overlay.replaceChildren(h("p", {}, t("data.noMatch")), button(t("data.clearSearch"), () => clearFilters(), { kind: "main", icon: "x" }));
    } else if (S.onlyChanged) {
      overlay.replaceChildren(h("p", {}, t("data.noneChanged")), button(t("data.showAll"), () => setOnly(false), { kind: "main", icon: "eye" }));
    } else {
      overlay.replaceChildren(h("p", {}, t("data.noMatch")), button(t("data.clearSearch"), () => clearFilters(), { kind: "main", icon: "x" }));
    }
  }

  function focusCell(carId: string, col: Col): void {
    const cell = rowsLayer.querySelector<HTMLElement>(`.table-row[data-car="${CSS.escape(carId)}"] [data-col="${col}"]`);
    if (cell) cell.focus({ preventScroll: true });
    else body.focus({ preventScroll: true });
  }

  function fieldLabel(key: string): string {
    return t(`data.field.${key}`);
  }

  function unitShort(key: string): string {
    if (key === "price") return t("data.unit.price");
    if (key === "power") return t("data.unit.power");
    if (key === "weight") return t("data.unit.weight");
    return "";
  }

  function buildRow(view: CarView, index: number): HTMLElement {
    const car = view.car;
    const change = S.changes[car.id];
    const selected = S.selected.has(car.id);
    const row = h("div.table-row", {
      role: "row", "data-car": car.id, "aria-selected": String(selected),
    });
    row.style.top = `${index * ROW_HEIGHT}px`;
    if (hasChange(S.changes, car.id)) row.classList.add("changed");
    for (const col of COLS) {
      const cell = h("div.cell", { role: "gridcell", "data-col": col, tabindex: "-1" });
      cell.classList.add(`col-${col}`);
      const active = S.active?.car === car.id && S.active.col === col;
      if (active) cell.classList.add("active");
      const problem = S.problems.find((p) => p.key === `change.${car.id}.${col}` || (col === "name" && p.key === `change.${car.id}`));
      if (problem) {
        cell.classList.add("wrong");
        cell.title = problem.message;
      }
      if (S.editing?.car === car.id && S.editing.col === col) {
        cell.classList.add("editing");
        cell.append(editor(car, col));
      } else {
        cell.append(...displayCell(car, change, col));
      }
      row.append(cell);
    }
    row.onclick = (event: MouseEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest("input, select")) return;
      const cell = target.closest<HTMLElement>("[data-col]");
      const col = (cell?.dataset.col ?? "name") as Col;
      selectRow(car.id, col, event);
    };
    row.ondblclick = (event: MouseEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest("input, select")) return;
      const col = (target.closest<HTMLElement>("[data-col]")?.dataset.col ?? "") as Col;
      if (isEdit(col)) startEdit(car.id, col);
    };
    return row;
  }

  function displayCell(car: GameCar, change: CarChange | undefined, col: Col): (string | HTMLElement)[] {
    if (col === "name") return [h("span.car-name", { title: car.name }, car.name)];
    if (col === "maker") return [h("span.maker-name", { title: car.maker }, car.maker)];
    if (col === "drive") {
      const now = effectiveDrive(car, change);
      const changed = changedField(change, "drive");
      return changed
        ? [h("span.val", {}, now || "—"), h("span.was", {}, t("data.was", { value: car.drive || "—" }))]
        : [h("span.val", {}, now || "—")];
    }
    const now = effectiveNumber(car, change, col);
    const changed = changedField(change, col);
    const show = (value: number): string => col === "year" ? String(value) : number(value);
    return changed
      ? [h("span.val", { title: show(now) }, show(now)), h("span.was", {}, t("data.was", { value: show(originalNumber(car, col)) }))]
      : [h("span.val", {}, show(now))];
  }

  function editor(car: GameCar, col: EditCol): HTMLElement {
    const change = S.changes[car.id];
    const edit = S.editing!;
    if (col === "drive") {
      const select = h("select.cell-edit", { "data-key": `edit.${car.id}.${col}`, "aria-label": fieldLabel(col) },
        h("option", { value: "" }, t("data.asGame")),
        ...S.drives.map((d) => h("option", { value: d }, d)));
      select.value = effectiveDrive(car, change);
      select.addEventListener("keydown", (event: KeyboardEvent) => {
        if (event.key === "Escape") {
          event.preventDefault();
          cancelEdit();
        } else if (event.key === "Enter") {
          event.preventDefault();
          commitEdit(event.shiftKey ? "up" : "down");
        } else if (event.key === "Tab") {
          event.preventDefault();
          commitEdit(event.shiftKey ? "left" : "right");
        }
      });
      select.addEventListener("change", () => {
        if (S.editing?.car === car.id && S.editing.col === col) commitEdit("none");
      });
      select.addEventListener("blur", () => {
        window.setTimeout(() => {
          if (S.editing?.car === car.id && S.editing.col === col && S.editEl === select) commitEdit("none");
        }, 0);
      });
      S.editEl = select;
      return select;
    }
    const current = effectiveNumber(car, change, col);
    const initial = edit.initial !== undefined ? edit.initial : String(current);
    const input = h("input.cell-edit", {
      type: "text", inputmode: "numeric", spellcheck: "false", "data-key": `edit.${car.id}.${col}`,
      "aria-label": fieldLabel(col), value: initial,
    });
    input.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Enter") {
        event.preventDefault();
        commitEdit(event.shiftKey ? "up" : "down");
      } else if (event.key === "Escape") {
        event.preventDefault();
        cancelEdit();
      } else if (event.key === "Tab") {
        event.preventDefault();
        commitEdit(event.shiftKey ? "left" : "right");
      }
    });
    input.addEventListener("blur", () => {
      window.setTimeout(() => {
        if (S.editing?.car === car.id && S.editing.col === col && S.editEl === input) commitEdit("none");
      }, 0);
    });
    S.editEl = input;
    return input;
  }

  function moveActive(fromCar: string, fromCol: Col, direction: "up" | "down" | "left" | "right"): { car: string; col: Col } | null {
    const at = S.view.findIndex((v) => v.car.id === fromCar);
    const colAt = COLS.indexOf(fromCol);
    if (direction === "up" || direction === "down") {
      if (at < 0) return null;
      const next = Math.max(0, Math.min(S.view.length - 1, at + (direction === "down" ? 1 : -1)));
      if (next === at) return { car: fromCar, col: fromCol };
      return { car: S.view[next]!.car.id, col: fromCol };
    }
    if (direction === "left" || direction === "right") {
      const step = direction === "right" ? 1 : -1;
      let nextCol = colAt + step;
      let nextRow = at;
      if (nextCol >= COLS.length) {
        nextCol = 0;
        nextRow = at + 1;
      } else if (nextCol < 0) {
        nextCol = COLS.length - 1;
        nextRow = at - 1;
      }
      if (nextRow < 0 || nextRow >= S.view.length) return null;
      let col = COLS[nextCol]!;
      // Tabs and Shift+Tab stop on the values, not on the name and maker.
      if (isEdit(fromCol)) {
        while (!isEdit(col)) {
          nextCol += step;
          if (nextCol >= COLS.length) { nextCol = 0; nextRow += 1; }
          if (nextCol < 0) { nextCol = COLS.length - 1; nextRow -= 1; }
          if (nextRow < 0 || nextRow >= S.view.length) return null;
          col = COLS[nextCol]!;
        }
      }
      return { car: S.view[nextRow]!.car.id, col };
    }
    return null;
  }

  function ensureVisible(carId: string): void {
    const at = S.view.findIndex((v) => v.car.id === carId);
    if (at < 0) return;
    const top = at * ROW_HEIGHT;
    const height = body.clientHeight || 600;
    if (top < body.scrollTop) body.scrollTop = top;
    else if (top + ROW_HEIGHT > body.scrollTop + height) body.scrollTop = top + ROW_HEIGHT - height;
  }

  function localInvalid(message: string, el: HTMLElement): void {
    S.localError = message;
    el.classList.add("wrong");
    el.title = message;
    renderErrorBar();
  }

  function cancelEdit(): void {
    S.editing = null;
    S.editEl = null;
    S.editFresh = false;
    S.localError = "";
    S.focusPriority = true;
    renderErrorBar();
    renderRows();
  }

  function startEdit(carId: string, col: EditCol, initial?: string): void {
    if (S.editing && !commitEdit("none")) return;
    S.selected = new Set([carId]);
    S.primary = carId;
    S.anchor = carId;
    S.active = { car: carId, col };
    S.editing = { car: carId, col, initial };
    S.editEl = null;
    S.editFresh = true;
    S.focusPriority = true;
    S.localError = "";
    ensureVisible(carId);
    renderAll();
  }

  function commitEdit(direction: "up" | "down" | "left" | "right" | "none"): boolean {
    const edit = S.editing;
    if (!edit) return true;
    const el = S.editEl;
    if (!el) {
      S.editing = null;
      return true;
    }
    const cv = S.byId.get(edit.car);
    if (!cv) {
      S.editing = null;
      S.editEl = null;
      return true;
    }
    const car = cv.car;
    const change = S.changes[car.id];
    if (edit.col === "drive") {
      const raw = el.value;
      const value = raw === "" ? null : raw;
      const current = effectiveDrive(car, change);
      if ((value ?? car.drive ?? "") === current) {
        finishEdit(edit, direction);
        return true;
      }
      S.localError = "";
      finishEdit(edit, direction);
      void app.run("change_car", { car: car.id, field: "drive", value });
      return true;
    }
    const raw = el.value.trim();
    const meta = S.fieldByKey.get(edit.col);
    const label = fieldLabel(edit.col);
    if (raw === "") {
      if (!changedField(change, edit.col)) {
        finishEdit(edit, direction);
        return true;
      }
      S.localError = "";
      finishEdit(edit, direction);
      void app.run("change_car", { car: car.id, field: edit.col, value: null });
      return true;
    }
    const value = Number(raw);
    if (!Number.isFinite(value) || !Number.isInteger(value)) {
      localInvalid(t("data.mustNumber", { name: label }), el);
      return false;
    }
    if (meta) {
      const min = meta.min ?? null;
      const max = meta.max ?? null;
      if ((min !== null && value < min) || (max !== null && value > max)) {
        const unit = unitShort(edit.col).replace(/\.$/, "");
        const message = t("data.mustRange", {
          name: label, min: number(min ?? 0), max: number(max ?? 0), unit: unit ? ` ${unit}` : "",
        });
        localInvalid(message, el);
        return false;
      }
    }
    if (value === effectiveNumber(car, change, edit.col)) {
      finishEdit(edit, direction);
      return true;
    }
    S.localError = "";
    finishEdit(edit, direction);
    void app.run("change_car", { car: car.id, field: edit.col, value });
    return true;
  }

  function finishEdit(edit: { car: string; col: EditCol }, direction: "up" | "down" | "left" | "right" | "none"): void {
    S.editing = null;
    S.editEl = null;
    S.editFresh = false;
    S.localError = "";
    renderErrorBar();
    if (direction === "none") {
      S.active = { car: edit.car, col: edit.col };
      renderRows();
      return;
    }
    const target = moveActive(edit.car, edit.col, direction);
    if (!target) {
      S.active = { car: edit.car, col: edit.col };
      S.focusPriority = true;
      renderRows();
      return;
    }
    S.active = { car: target.car, col: target.col };
    S.selected = new Set([target.car]);
    S.primary = target.car;
    S.anchor = target.car;
    S.focusPriority = true;
    ensureVisible(target.car);
    if (app.selected("data") !== target.car) app.select("data", target.car);
    else renderAll();
  }

  function selectRow(carId: string, col: Col, event: MouseEvent): void {
    if (S.editing) {
      if (!commitEdit("none")) return;
    }
    if (!event.shiftKey && !event.ctrlKey && !event.metaKey && S.selected.size === 1 && S.selected.has(carId)
      && S.primary === carId && S.active?.car === carId && S.active.col === col && isEdit(col)) {
      startEdit(carId, col);
      return;
    }
    if (event.shiftKey && S.anchor && S.byId.has(S.anchor)) {
      const ids = S.view.map((v) => v.car.id);
      const a = ids.indexOf(S.anchor);
      const b = ids.indexOf(carId);
      if (a >= 0 && b >= 0) {
        const [low, high] = a < b ? [a, b] : [b, a];
        S.selected = new Set(ids.slice(low, high + 1));
        S.primary = carId;
        S.active = { car: carId, col };
        S.focusPriority = true;
        if (app.selected("data") !== carId) app.select("data", carId);
        else renderAll();
        return;
      }
    }
    if (event.ctrlKey || event.metaKey) {
      if (S.selected.has(carId)) {
        S.selected.delete(carId);
        if (!S.selected.size) {
          S.primary = null;
          S.active = null;
          S.focusPriority = true;
          app.select("data", null);
        } else {
          const last = [...S.selected].at(-1)!;
          S.primary = last;
          S.active = { car: last, col };
          S.focusPriority = true;
          if (app.selected("data") !== last) app.select("data", last);
          else renderAll();
        }
      } else {
        S.selected.add(carId);
        S.primary = carId;
        S.active = { car: carId, col };
        S.focusPriority = true;
        if (app.selected("data") !== carId) app.select("data", carId);
        else renderAll();
      }
      return;
    }
    S.anchor = carId;
    S.selected = new Set([carId]);
    S.primary = carId;
    S.active = { car: carId, col };
    S.focusPriority = true;
    if (app.selected("data") !== carId) app.select("data", carId);
    else renderAll();
  }

  function onTableKey(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if ((event.target as HTMLElement).closest("input, select")) return;
    if (S.editing) return;
    const active = S.active;
    if (event.key === "Escape") {
      event.preventDefault();
      S.selected.clear();
      S.primary = null;
      S.active = null;
      S.focusPriority = true;
      app.select("data", null);
      return;
    }
    if (!active) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Enter" || event.key === "Tab") {
        if (!S.view.length) return;
        event.preventDefault();
        const first = event.key === "ArrowUp" ? S.view.at(-1)! : S.view[0]!;
        const col: Col = event.key === "Enter" || event.key === "Tab" ? "price" : (S.sort === "name" || S.sort === "maker" || S.sort === "drive" ? "price" : S.sort);
        S.active = { car: first.car.id, col };
        S.selected = new Set([first.car.id]);
        S.primary = first.car.id;
        S.focusPriority = true;
        ensureVisible(first.car.id);
        if (app.selected("data") !== first.car.id) app.select("data", first.car.id);
        else renderAll();
      }
      return;
    }
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      moveTo(moveActive(active.car, active.col, event.key === "ArrowDown" ? "down" : "up"));
      return;
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      const colAt = COLS.indexOf(active.col) + (event.key === "ArrowRight" ? 1 : -1);
      if (colAt < 0 || colAt >= COLS.length) return;
      moveTo({ car: active.car, col: COLS[colAt]! });
      return;
    }
    if (event.key === "Tab") {
      event.preventDefault();
      const target = moveActive(active.car, active.col, event.shiftKey ? "left" : "right");
      if (target) moveTo(target);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      if (isEdit(active.col)) startEdit(active.car, active.col);
      return;
    }
    if (event.key === "Delete" || event.key === "Backspace") {
      if (!isEdit(active.col)) return;
      event.preventDefault();
      const change = S.changes[active.car];
      if (!changedField(change, active.col)) return;
      S.localError = "";
      void app.run("change_car", { car: active.car, field: active.col, value: null });
      return;
    }
    if (event.key.length === 1 && isEdit(active.col) && /[0-9.+\-]/.test(event.key)) {
      event.preventDefault();
      startEdit(active.car, active.col, event.key);
    }
  }

  function moveTo(target: { car: string; col: Col } | null): void {
    if (!target) return;
    S.active = target;
    const single = S.selected.size === 1 && S.selected.has(target.car);
    if (!single) {
      S.selected = new Set([target.car]);
      S.primary = target.car;
      S.anchor = target.car;
    }
    S.focusPriority = true;
    ensureVisible(target.car);
    if (app.selected("data") !== target.car) app.select("data", target.car);
    else renderAll();
  }

  function sortBy(col: Col): void {
    if (S.editing && !commitEdit("none")) return;
    if (S.sort === col) S.desc = !S.desc;
    else {
      S.sort = col;
      S.desc = false;
    }
    S.focusPriority = false;
    renderTable();
  }

  function setOnly(on: boolean): void {
    if (S.editing && !commitEdit("none")) return;
    S.onlyChanged = on;
    S.focusPriority = false;
    renderTable();
    app.refresh();
  }

  function clearFilters(): void {
    if (S.editing && !commitEdit("none")) return;
    S.query = "";
    S.maker = "";
    search.value = "";
    makerSelect.value = "";
    S.localError = "";
    S.focusPriority = false;
    renderTable();
  }

  function renderTable(): void {
    computeView();
    updateChrome();
    renderErrorBar();
    renderHeader();
    renderRows();
  }

  function renderAll(): void {
    renderPlace();
    if (!S.cars || S.gameError) return;
    computeView();
    updateChrome();
    renderErrorBar();
    renderHeader();
    renderRows();
    renderPanel();
  }

  // --- the picture of a selected car ---
  function pictureFor(id: string): string | null | undefined {
    if (pictures.has(id)) return pictures.get(id);
    if (!pendingPictures.has(id)) {
      const promise = app.ask<{ data: string }>("car_picture", { car: id })
        .then((reply) => {
          const url = reply.ok && reply.value ? `data:image/png;base64,${reply.value.data}` : null;
          pictures.set(id, url);
          pendingPictures.delete(id);
          return url;
        })
        .catch(() => {
          pictures.set(id, null);
          pendingPictures.delete(id);
          return null;
        });
      pendingPictures.set(id, promise);
    }
    return undefined;
  }

  function pictureBox(car: GameCar): HTMLElement {
    const box = h("div.car-shot");
    const show = (url: string | null): void => {
      if (url) box.replaceChildren(h("img", { src: url, alt: car.name }));
      else box.replaceChildren(h("div.no-pic", {}, icon("car"), h("span", {}, t("data.noPicture"))));
    };
    const url = pictureFor(car.id);
    if (url === undefined) {
      box.append(icon("car"));
      void pendingPictures.get(car.id)?.then((loaded) => {
        if (box.isConnected) show(loaded);
      });
    } else {
      show(url);
    }
    return box;
  }

  // --- the properties panel ---
  let batchField = "price";
  let batchValue: number | null = 0;
  let batchDrive = "";
  let batchPercent: number | null = 10;

  function renderPanel(): void {
    let nodes: Child[] = [];
    if (!S.cars || S.gameError) {
      nodes = [];
    } else if (S.selected.size > 1) {
      nodes = batchPanel();
    } else if (S.primary) {
      const cv = S.byId.get(S.primary);
      if (cv) nodes = singlePanel(cv.car);
      else {
        S.selected.clear();
        S.primary = null;
        nodes = [h("section.group", {}, h("p.note", {}, t("data.pickCar")))];
      }
    } else {
      nodes = [h("section.group", {}, h("p.note", {}, t("data.pickCar")))];
    }
    fill(panel, ...nodes);
  }

  function singlePanel(car: GameCar): Child[] {
    const change = S.changes[car.id];
    const changed = hasChange(S.changes, car.id);
    const nowYear = effectiveNumber(car, change, "year");
    const nowPrice = effectiveNumber(car, change, "price");
    const nowPower = effectiveNumber(car, change, "power");
    const nowWeight = effectiveNumber(car, change, "weight");
    const nowDrive = effectiveDrive(car, change);
    const parts = S.parts.map((part) => {
      const label = t(`data.part.${part.key}`);
      const donorId = change?.take?.[part.key];
      const donor = donorId ? S.byId.get(donorId)?.car : undefined;
      const problem = S.problems.find((p) => p.key === `change.${car.id}.take.${part.key}`);
      const donorName = donorId ? donor?.name ?? donorId : "";
      const valueButton = h(`button.part-val${donorId ? ".taken" : ".absent"}${problem ? ".wrong" : ""}`, {
        type: "button", "data-key": `part.${part.key}`,
        title: problem ? problem.message : donorId ? `${label}: ${donorName}` : t("data.pickTitle", { part: label }),
        onclick: () => openPicker(car, part, label),
      }, h("span", {}, donorId ? donorName : t("data.ownPart")));
      const back = donorId
        ? h("button.plain.part-x", {
            type: "button", title: t("data.putBackPart", { part: label }), "aria-label": t("data.putBackPart", { part: label }),
            "data-key": `clear.${part.key}`,
            onclick: () => void app.run("take_part", { car: car.id, part: part.key, donor: null }),
          }, icon("x"))
        : null;
      return h("li", {}, h("div.part-row", {}, h("span.part-name", { title: label }, label), valueButton, back));
    });
    return [
      group(car.name,
        pictureBox(car),
        h("div.pair", {}, fact(t("data.maker"), car.maker || "—"), fact(t("data.year"), String(nowYear))),
        h("div.pair", {},
          fact(t("data.price"), `${number(nowPrice)} ${t("data.unit.price")}`),
          fact(t("data.power"), `${number(nowPower)} ${t("data.unit.power")}`)),
        h("div.pair", {},
          fact(t("data.weight"), `${number(nowWeight)} ${t("data.unit.weight")}`),
          fact(t("data.drive"), nowDrive || "—")),
        changed ? buttons(button(t("data.resetCar"), () => void app.run("reset_car", { car: car.id }), { icon: "undo-2", key: "reset" })) : null),
      group(t("data.partsTaken"), h("ul.part-list", {}, ...parts)),
    ];
  }

  function batchPanel(): Child[] {
    const selected = [...S.selected].map((id) => S.byId.get(id)?.car).filter((c): c is GameCar => !!c);
    const field = batchField;
    const fieldChoices: [string, string][] = S.fields.map((f) => [f.key, fieldLabel(f.key)]);
    const isDrive = field === "drive";
    const changedIds = [...S.selected].filter((id) => hasChange(S.changes, id));
    return [
      group(t("data.chosenCars", { n: selected.length }),
        h("p.note", {}, t("data.selectedNote")),
        chooseField({ key: "batch.field", label: t("data.field"), value: field, choices: fieldChoices, change: (value) => {
          batchField = value;
          renderPanel();
        } }),
        isDrive
          ? chooseField({
              key: "batch.value", label: t("data.value"), value: batchDrive,
              choices: [["", t("data.asGame")], ...S.drives.map((d) => [d, d] as [string, string])],
              change: (value) => (batchDrive = value),
            })
          : numberField({
              key: "batch.value", label: t("data.value"), value: batchValue ?? undefined, step: 1, digits: 0,
              change: (value) => (batchValue = value),
            }),
        !isDrive && numberField({
          key: "batch.percent", label: t("data.percent"), unit: "%", value: batchPercent ?? undefined, step: 1, digits: 0,
          change: (value) => {
            batchPercent = value;
            renderPanel();
          },
        }),
        buttons(
          button(t("data.setValue"), () => applyBatch("set"), { icon: "check", key: "batch.set" }),
          !isDrive ? button(t("data.plusPercent", { percent: number(batchPercent ?? 0) }), () => applyBatch("percent"), { icon: "plus", key: "batch.plus" }) : null),
        changedIds.length
          ? buttons(button(t("data.resetChosen"), () => void resetMany(changedIds), { icon: "undo-2", key: "batch.reset" }))
          : null),
    ];
  }

  async function resetMany(ids: string[]): Promise<void> {
    for (const id of ids) await app.run("reset_car", { car: id });
  }

  function applyBatch(mode: "set" | "percent"): void {
    if (S.editing && !commitEdit("none")) return;
    const field = batchField;
    let value: number | string | null;
    if (field === "drive") {
      if (mode === "percent") return;
      value = batchDrive || null;
    } else if (mode === "set") {
      if (batchValue !== null && !Number.isInteger(batchValue)) {
        S.localError = t("data.mustNumber", { name: fieldLabel(field) });
        renderErrorBar();
        return;
      }
      const meta = S.fieldByKey.get(field);
      if (meta && batchValue !== null) {
        const min = meta.min ?? null;
        const max = meta.max ?? null;
        if ((min !== null && batchValue < min) || (max !== null && batchValue > max)) {
          const unit = unitShort(field).replace(/\.$/, "");
          S.localError = t("data.mustRange", {
            name: fieldLabel(field), min: number(min ?? 0), max: number(max ?? 0), unit: unit ? ` ${unit}` : "",
          });
          renderErrorBar();
          return;
        }
      }
      value = batchValue;
    } else {
      if (batchPercent === null || !Number.isInteger(batchPercent)) {
        S.localError = t("data.mustNumber", { name: t("data.percent") });
        renderErrorBar();
        return;
      }
      value = batchPercent;
    }
    S.localError = "";
    renderErrorBar();
    void app.run("change_cars", { cars: [...S.selected], field, mode, value });
  }

  // --- taking a part over: the searchable list of cars ---
  function openPicker(car: GameCar, part: Part, label: string): void {
    if (S.editing && !commitEdit("none")) return;
    const input = h("input", {
      type: "text", spellcheck: "false", "data-key": "picker.search",
      placeholder: t("data.findCar"), "aria-label": t("data.findCar"),
    });
    const list = h("ul.picker-list");
    let donors: GameCar[] | null = donorCache.get(part.key) ?? null;
    const draw = (): void => {
      const q = input.value.trim().toLowerCase();
      const all = donors ?? [];
      const found = all.filter((c) => !q || c.name.toLowerCase().includes(q) || c.maker.toLowerCase().includes(q)
        || String(c.year).includes(q) || c.id.toLowerCase().includes(q));
      if (!found.length) {
        list.replaceChildren(h("li.picker-empty", {},
          h("p.note", {}, t("data.noCarFound")),
          button(t("data.clearSearch"), () => {
            input.value = "";
            draw();
            input.focus();
          })));
        return;
      }
      list.replaceChildren(...found.map((c) => h("li", {},
        h("button.pick", {
          type: "button", "data-car": c.id,
          onclick: () => void (async () => {
            const done = await app.run("take_part", { car: car.id, part: part.key, donor: c.id });
            if (done) dialog.close();
          })(),
        }, h("span", {}, c.name), h("em", {}, [c.maker, String(c.year)].filter(Boolean).join(" · "))))));
    };
    const dialog = h("dialog.data-picker", {
      onclick: (event: MouseEvent) => {
        if (event.target === dialog) dialog.close();
      },
    },
    h("div.picker-head", {},
      h("h2", {}, icon("car"), t("data.pickTitle", { part: label })),
      h("button.plain", { type: "button", title: t("close"), "aria-label": t("close"), onclick: () => dialog.close() }, icon("x"))),
    h("label.data-search", {}, icon("search"), input),
    h("div.picker-scroll", {}, list));
    input.addEventListener("input", draw);
    input.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Enter") {
        event.preventDefault();
        list.querySelector<HTMLButtonElement>("button.pick")?.click();
      }
    });
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    if (donors) draw();
    else {
      list.replaceChildren(h("li.picker-empty", {}, h("p.note", {}, t("data.loading"))));
      void app.ask<ListReply>("list_cars", { part: part.key, sort: "name" }).then((reply) => {
        if (donors) return;
        donors = reply.ok && reply.value ? reply.value.cars : S.cars ?? [];
        donorCache.set(part.key, donors);
        if (dialog.isConnected) draw();
      });
    }
  }

  // --- events of the fixed page ---
  search.addEventListener("input", () => {
    S.query = search.value;
    renderTable();
  });
  search.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && search.value) {
      event.preventDefault();
      search.value = "";
      S.query = "";
      renderTable();
    }
  });
  makerSelect.addEventListener("change", () => {
    S.maker = makerSelect.value;
    renderTable();
  });

  void loadAll();

  return {
    update() {
      if (!S.cars) syncSelection();
      const revision = app.project.revision;
      if (!S.cars) {
        if (!S.loading) void loadAll();
        renderPlace();
        return;
      }
      if (S.loading) return;
      syncSelection();
      if (S.revision !== revision) {
        void reloadChanges(revision);
        return;
      }
      renderAll();
    },
    tools(): Tool[] {
      return [
        {
          id: "only", icon: "eye", label: t("data.onlyChanged"), on: S.onlyChanged,
          disabled: !S.cars || !!S.gameError,
          run: () => setOnly(!S.onlyChanged),
        },
      ];
    },
    close() {
      if (scrollFrame) cancelAnimationFrame(scrollFrame);
      scrollFrame = 0;
      changeToken++;
      changedCount = 0;
    },
  };
}

export const data: Area = {
  id: "data",
  icon: "table",
  tree,
  open,
};

