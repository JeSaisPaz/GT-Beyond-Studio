// The page in the middle: 480x272 dots as the game shows it, drawn from the layout rectangles of `read_pages`.
// Mouse picks and drags blocks; the palette drops new ones; the keys work on the chosen block.

import type { App } from "../../app.js";
import { h, icon } from "../../dom.js";
import { t } from "../../i18n.js";
import { itemLabel, partArg, partName, type Item, type LayoutRect, type Page, type PageEntry } from "./model.js";
import { pictureImage, pictureUrl } from "./pictures.js";

const SCREEN_WIDTH = 480;
const SCREEN_HEIGHT = 272;
const PAGE_LEFT = 20;
const PAGE_TOP = 44;
const PAGE_WIDTH = 440;
const PAGE_HEIGHT = 200;
const ROW_KINDS = new Set(["button", "toggle", "choice", "slider", "input"]);
const FOCUSABLE_KINDS = new Set(["button", "toggle", "choice", "slider", "input", "seek", "table", "cars", "icons"]);

export interface PreviewActions {
  pick(page: string, item: number | null): void;
  enter(page: string, item: number): void;
  add(page: string, kind: string, index: number | null): void;
  move(page: string, from: number, to: number): void;
  remove(page: string, index: number): void;
}

interface Press {
  page: Page;
  index: number;
  startX: number;
  startY: number;
  moved: boolean;
  target: number | null;
}

export class Preview {
  private readonly canvas: HTMLElement;
  private readonly app: App;
  private readonly actions: PreviewActions;
  private entry: PageEntry | null = null;
  private picked: number | null = null;
  private scale = 1.5;
  private scroll = 0;
  private maxScroll = 0;
  private viewport = PAGE_HEIGHT;
  private pageName = "";
  private inner: HTMLElement | null = null;
  private content: HTMLElement | null = null;
  private dropLine: HTMLElement | null = null;
  private press: Press | null = null;
  private dropAt: number | null = null;
  private lastPointerAt = 0;
  private draggingKind: string | null = null;
  private readonly resize: ResizeObserver;
  private readonly moveHandler = (event: PointerEvent) => this.onMove(event);
  private readonly upHandler = (event: PointerEvent) => this.onUp(event);

  constructor(canvas: HTMLElement, app: App, actions: PreviewActions) {
    this.canvas = canvas;
    this.app = app;
    this.actions = actions;
    this.canvas.classList.add("menu-canvas");
    this.canvas.addEventListener("dragover", (event) => {
      if (!this.entry?.page || !this.draggingKind) return;
      event.preventDefault();
      this.setDrop(this.indexAt(event.clientY));
    });
    this.canvas.addEventListener("dragleave", (event) => {
      if (event.target === this.canvas) this.clearDrop();
    });
    this.canvas.addEventListener("drop", (event) => {
      const page = this.entry?.page;
      if (!page) return;
      event.preventDefault();
      const kind = event.dataTransfer?.getData("text/plain") || this.draggingKind;
      const at = this.dropAt ?? this.indexAt(event.clientY);
      this.clearDrop();
      if (kind) this.actions.add(page.name, kind, at);
    });
    this.resize = new ResizeObserver(() => this.measure());
    this.resize.observe(this.canvas);
  }

  close(): void {
    this.resize.disconnect();
    window.removeEventListener("pointermove", this.moveHandler);
    window.removeEventListener("pointerup", this.upHandler);
  }

  /** Tells the preview a palette block is being dragged over it. */
  dragKind(kind: string | null): void {
    this.draggingKind = kind;
    if (!kind) this.clearDrop();
  }

  show(entry: PageEntry | null, picked: number | null): void {
    this.entry = entry;
    this.picked = picked;
    if (!entry?.page) {
      this.canvas.replaceChildren();
      this.inner = this.content = null;
      return;
    }
    if (entry.name !== this.pageName) {
      this.pageName = entry.name;
      this.scroll = 0;
    }
    this.measure();
    this.draw();
  }

  private measure(): void {
    const width = this.canvas.clientWidth || 800;
    const height = this.canvas.clientHeight || 600;
    const fit = Math.min((width - 24) / SCREEN_WIDTH, (height - 24) / SCREEN_HEIGHT);
    const scale = Math.max(0.5, Math.min(3, Math.floor(fit * 20) / 20));
    if (scale === this.scale || this.canvas.clientWidth === 0) return;
    this.scale = scale;
    if (this.entry?.page) this.draw();
  }

  private draw(): void {
    const entry = this.entry;
    const page = entry?.page;
    if (!entry || !page) return;
    const s = this.scale;
    const screen = h("div.menu-screen", { style: `--s:${s};width:${SCREEN_WIDTH * s}px;height:${SCREEN_HEIGHT * s}px` });
    const backdrop = h("div.screen-backdrop");
    backdrop.style.background = page.background === "menu" ? "#171b1e" : "#0f1214";
    if (page.background && page.background !== "dark" && page.background !== "menu") {
      backdrop.classList.add("picture");
      const box = h("div.backdrop-pic.loading", {}, h("img", { alt: "", draggable: "false" }));
      const img = box.querySelector<HTMLImageElement>("img")!;
      void pictureUrl(this.app, page.background).then((url) => {
        if (!box.isConnected) return;
        if (!url) {
          box.classList.add("missing");
          return;
        }
        img.src = url;
        box.classList.remove("loading");
      });
      backdrop.append(box);
    }
    screen.append(backdrop);

    const title = h("div.screen-title", { style: `left:${PAGE_LEFT * s}px;top:${10 * s}px;width:${PAGE_WIDTH * s}px` },
      h("b", { style: `font-size:${16 * s}px;line-height:${19 * s}px` }, page.title),
      page.subtitle ? h("em", { style: `font-size:${11 * s}px;line-height:${14 * s}px` }, page.subtitle) : null);
    screen.append(title);
    if (page.help) {
      screen.append(h("div.screen-help", { style: `left:${PAGE_LEFT * s}px;top:${246 * s}px;width:${PAGE_WIDTH * s}px;font-size:${10 * s}px` }, page.help));
    }

    this.viewport = PAGE_HEIGHT + (page.help ? 0 : 28);
    const content = h("div.screen-content", {
      style: `left:${PAGE_LEFT * s}px;top:${PAGE_TOP * s}px;width:${PAGE_WIDTH * s}px;height:${this.viewport * s}px`,
    });
    const inner = h("div.screen-scroll");
    content.append(inner);
    screen.append(content);
    this.content = content;
    this.inner = inner;

    const active = this.picked ?? gameFocus(page);
    const briefs = entry.problems.filter((problem) => problem.key?.includes(".items["));
    const wrongItems = new Set<number>();
    for (const problem of briefs) {
      const match = /\.items\[(\d+)\]/.exec(problem.key ?? "");
      if (match) wrongItems.add(Number(match[1]));
    }
    const itemRects = new Map<number, LayoutRect[]>();
    for (const rect of entry.layout) {
      const list = itemRects.get(rect.item) ?? [];
      list.push(rect);
      itemRects.set(rect.item, list);
    }
    const gapPlaces = this.gapPlaces(page, itemRects);
    let contentBottom = this.viewport;

    for (const rect of entry.layout) {
      const item = page.items[rect.item];
      if (!item) continue;
      const part = partName(rect.part);
      if (part === "seek_segment") continue;
      const element = this.part(rect, item, page, entry, s, active, wrongItems.has(rect.item));
      element.style.left = `${(rect.x - PAGE_LEFT) * s}px`;
      element.style.top = `${(rect.y - PAGE_TOP) * s}px`;
      element.style.width = `${rect.width * s}px`;
      element.style.height = `${rect.height * s}px`;
      this.stylePart(element, rect, item, s);
      if (part === "canvas" || part === "picture") contentBottom = Math.max(contentBottom, rect.y - PAGE_TOP + rect.height + 4);
      else contentBottom = Math.max(contentBottom, rect.y - PAGE_TOP + rect.height + 4);
      element.dataset.item = String(rect.item);
      element.addEventListener("pointerdown", (event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        element.focus({ preventScroll: true });
        this.startPress(event, page, rect.item);
      });
      element.addEventListener("click", (event) => {
        event.stopPropagation();
        if (!this.press && performance.now() - this.lastPointerAt > 250) this.actions.pick(page.name, rect.item);
      });
      if (!inner.querySelector(`[data-primary="${rect.item}"]`)) {
        element.dataset.primary = String(rect.item);
        element.tabIndex = 0;
        element.setAttribute("aria-label", `${t(`menus.kind.${item.kind}`)}: ${itemLabel(item, rect.item)}`);
        element.addEventListener("keydown", (event) => this.key(event, page, rect.item));
      }
      inner.append(element);
    }

    for (const [index, place] of gapPlaces) {
      const item = page.items[index];
      if (!item || item.hidden) continue;
      const marker = h("div.gap-marker", {
        style: `left:0;top:${place * s}px;width:${PAGE_WIDTH * s}px;height:${10 * s}px`,
        tabindex: 0, "aria-label": t("menus.kind.gap"), "data-item": index,
      }, icon("arrow-down-to-line"));
      if (this.picked === index) marker.classList.add("picked");
      if (active === index) marker.classList.add("focus");
      if (wrongItems.has(index)) marker.classList.add("wrong");
      marker.addEventListener("pointerdown", (event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        this.startPress(event, page as Page, index);
      });
      marker.addEventListener("click", (event) => {
        event.stopPropagation();
        if (!this.press && performance.now() - this.lastPointerAt > 250) this.actions.pick(page.name as string, index);
      });
      marker.addEventListener("keydown", (event) => this.key(event, page as Page, index));
      inner.append(marker);
      contentBottom = Math.max(contentBottom, place + 14);
    }

    inner.style.height = `${contentBottom * s}px`;
    this.maxScroll = Math.max(0, contentBottom - this.viewport);
    this.scrollToPicked(page, itemRects, gapPlaces);
    inner.style.transform = `translateY(${-this.scroll * s}px)`;
    content.addEventListener("wheel", (event) => {
      if (this.maxScroll <= 0) return;
      event.preventDefault();
      this.scroll = Math.max(0, Math.min(this.maxScroll, this.scroll + event.deltaY / s));
      inner.style.transform = `translateY(${-this.scroll * s}px)`;
    }, { passive: false });

    screen.addEventListener("click", () => {
      if (this.press?.moved) return;
      this.actions.pick(page.name, null);
    });
    this.canvas.replaceChildren(screen);
  }

  private stylePart(element: HTMLElement, rect: LayoutRect, item: Item, s: number): void {
    const part = partName(rect.part);
    if (part === "item") {
      if (item.kind === "progress") {
        element.classList.add("row", "progress");
      } else {
        element.classList.add("row", `kind-${item.kind}`);
      }
      if (item.disabled) element.classList.add("disabled");
      return;
    }
    if (part === "label") element.classList.add("label");
    if (part === "heading") element.classList.add("heading");
    if (part === "picture") element.classList.add("picture");
    if (part === "canvas") element.classList.add("canvas");
    if (part === "seek") element.classList.add("seek");
    if (part === "icon") element.classList.add("icon-button");
    if (part === "table_title" || part === "cars_title") element.classList.add("section-title");
    if (part === "table_head") element.classList.add("table-head");
    if (part === "table_row") element.classList.add("table-row");
    if (part === "car") element.classList.add("car-card");
    void s;
  }

  private part(rect: LayoutRect, item: Item, page: Page, entry: PageEntry, s: number, active: number | null, wrong: boolean): HTMLElement {
    const part = partName(rect.part);
    const arg = partArg(rect.part);
    const element = h("div.part", { "data-part": part });
    if (this.picked === rect.item) element.classList.add("picked");
    if (active === rect.item && (ROW_KINDS.has(item.kind) || item.kind === "table" || item.kind === "seek" || item.kind === "icons")) {
      element.classList.add("selected");
    }
    if (wrong) element.classList.add("wrong");
    const fontSize = (part === "label" || part === "heading" ? 12 : 11) * s;
    element.style.fontSize = `${fontSize}px`;

    if (part === "item") {
      switch (item.kind) {
        case "button":
          if (item.picture) element.append(pictureImage(this.app, item.picture, "row-pic"));
          element.append(h("span.row-text", {}, item.text ?? ""));
          if (typeof item.value === "string" && item.value) element.append(h("span.row-value", { style: `font-size:${11 * s}px` }, item.value));
          break;
        case "toggle":
          element.append(h("span.row-text", {}, item.text ?? ""));
          element.append(h("span.switch", { style: `width:${30 * s}px;height:${16 * s}px;border-radius:${8 * s}px` }, h("span.knob", { style: `width:${12 * s}px;height:${12 * s}px` })));
          if (item.on) element.querySelector(".switch")?.classList.add("on");
          break;
        case "choice": {
          element.append(h("span.row-text", {}, item.text ?? ""));
          const choice = item.options?.[item.index ?? 0] ?? "";
          element.append(h("span.row-value", {}, choice));
          break;
        }
        case "slider": {
          element.append(h("span.row-text", {}, item.text ?? ""));
          const min = item.min ?? 0;
          const max = item.max ?? 1;
          const value = typeof item.value === "number" ? item.value : min;
          const ratio = max === min ? 0 : Math.max(0, Math.min(1, (value - min) / (max - min)));
          const track = h("span.slider-track", { style: `height:${4 * s}px` }, h("span.slider-fill", { style: `width:${ratio * 100}%` }));
          element.append(track, h("span.row-value", {}, `${value}${item.unit ?? ""}`));
          break;
        }
        case "input":
          element.append(h("span.row-text", {}, item.text ?? ""));
          element.append(h("span.input-box", { style: `height:${20 * s}px;line-height:${20 * s}px;padding:0 ${6 * s}px` }, String(item.value ?? "")));
          break;
        case "progress": {
          element.append(h("span.row-text", {}, item.text ?? ""));
          const value = typeof item.value === "number" ? item.value : 0;
          const max = item.max ?? 100;
          const ratio = max <= 0 ? 0 : Math.max(0, Math.min(1, value / max));
          element.append(h("span.progress-track", { style: `height:${6 * s}px` }, h("span.progress-fill", { style: `width:${ratio * 100}%` })));
          element.append(h("span.row-value", {}, `${value}/${max}`));
          break;
        }
        default:
          break;
      }
      return element;
    }
    if (part === "label") {
      element.style.lineHeight = `${18 * s}px`;
      element.textContent = item.text ?? "";
      return element;
    }
    if (part === "heading") {
      element.style.lineHeight = `${rect.height * s}px`;
      element.textContent = item.text ?? "";
      return element;
    }
    if (part === "picture") {
      element.append(this.pictureBox(item.picture, "fill-pic", s));
      if (this.picked === rect.item) {
        element.append(h("span.picture-size", {}, t("menus.picture.sizeBadge", { width: Math.round(rect.width), height: Math.round(rect.height) })));
      }
      return element;
    }
    if (part === "canvas") {
      for (const shape of item.draw ?? []) {
        const at = `left:${shape.x * s}px;top:${shape.y * s}px`;
        if (shape.shape === "text") {
          const size = (shape.size ?? 12) * s;
          const align = shape.align === "centre" ? "translateX(-50%)" : shape.align === "right" ? "translateX(-100%)" : "";
          element.append(h("span.canvas-text", {
            style: `${at};font-size:${size}px;line-height:${size * 1.25}px;color:${shape.colour ?? "#eceded"};transform:${align}`,
          }, shape.text ?? ""));
        } else if (shape.shape === "rect") {
          element.append(h("span", { style: `${at};width:${(shape.width ?? 0) * s}px;height:${(shape.height ?? 0) * s}px;background:${shape.colour ?? "#ffffff"}` }));
        } else if (shape.shape === "picture") {
          const box = this.pictureBox(shape.picture, "fill-pic", s);
          box.style.position = "absolute";
          box.style.left = `${shape.x * s}px`;
          box.style.top = `${shape.y * s}px`;
          box.style.width = `${(shape.width ?? 40) * s}px`;
          box.style.height = `${(shape.height ?? 40) * s}px`;
          if (shape.opacity !== undefined) box.style.opacity = String(shape.opacity);
          element.append(box);
        }
      }
      return element;
    }
    if (part === "seek") {
      const value = typeof item.value === "number" ? item.value : 0;
      const max = item.max ?? 1;
      const ratio = max <= 0 ? 0 : Math.max(0, Math.min(1, value / max));
      const width = (PAGE_WIDTH - 104) * s;
      element.append(h("span.seek-label", { style: `left:0;font-size:${10 * s}px` }, item.left ?? ""));
      element.append(h("span.seek-label", { style: `right:0;font-size:${10 * s}px` }, item.right ?? ""));
      element.append(h("span.seek-track", { style: `left:${52 * s}px;width:${width}px;height:${4 * s}px` },
        h("span.seek-fill", { style: `width:${ratio * 100}%` }),
        h("span.seek-thumb", { style: `left:${ratio * 100}%` })));
      return element;
    }
    if (part === "icon") {
      const button = item.buttons?.[arg];
      element.title = button?.help ?? "";
      element.append(this.pictureBox(button?.picture, "fill-pic", s));
      return element;
    }
    if (part === "table_title" || part === "cars_title") {
      element.textContent = item.text ?? "";
      element.style.lineHeight = `${rect.height * s}px`;
      return element;
    }
    if (part === "table_head") {
      const columns = item.head ?? [];
      element.style.display = "grid";
      element.style.gridTemplateColumns = `repeat(${Math.max(1, columns.length)}, 1fr)`;
      element.style.gap = `${4 * s}px`;
      element.style.padding = `0 ${6 * s}px`;
      element.style.fontSize = `${10 * s}px`;
      for (const column of columns) element.append(h("span.menu-cell", {}, column));
      return element;
    }
    if (part === "table_row") {
      const row = item.rows?.[arg] ?? [];
      const columns = Math.max(1, item.head?.length ?? row.length);
      element.style.display = "grid";
      element.style.gridTemplateColumns = `repeat(${columns}, 1fr)`;
      element.style.gap = `${4 * s}px`;
      element.style.padding = `0 ${6 * s}px`;
      element.style.fontSize = `${10 * s}px`;
      if (item.marked === arg) element.classList.add("marked");
      if (item.disabled) element.classList.add("disabled");
      for (const cell of row) element.append(h("span.menu-cell", {}, cell));
      return element;
    }
    if (part === "car") {
      const car = item.cars?.[arg] ?? "";
      const named = this.app.project.cars.find((entry) => entry.id === car)?.car?.car.name ?? car;
      element.append(h("span.car-icon", {}, icon("car")), h("span.car-name", {}, named));
      if (item.disabled) element.classList.add("disabled");
      return element;
    }
    return element;
  }

  private pictureBox(name: string | undefined, className: string, s: number): HTMLElement {
    const box = h("div.pic-box", {});
    const image = pictureImage(this.app, name, className);
    image.style.padding = `${6 * s}px`;
    box.append(image);
    return box;
  }

  private gapPlaces(page: Page, itemRects: Map<number, LayoutRect[]>): Map<number, number> {
    const places = new Map<number, number>();
    const pending: number[] = [];
    const trailing: number[] = [];
    let nextTop: number | null = null;
    let lastBottom: number | null = null;
    for (let index = page.items.length - 1; index >= 0; index--) {
      const item = page.items[index]!;
      if (item.hidden) continue;
      if (item.kind === "gap") {
        (nextTop === null ? trailing : pending).push(index);
        continue;
      }
      const rects = itemRects.get(index);
      if (!rects?.length) continue;
      const top = Math.min(...rects.map((rect) => rect.y - PAGE_TOP));
      const bottom = Math.max(...rects.map((rect) => rect.y - PAGE_TOP + rect.height));
      if (nextTop === null) lastBottom = bottom;
      if (pending.length && nextTop !== null) {
        pending.forEach((gap, k) => places.set(gap, nextTop! - 12 * (k + 1)));
        pending.length = 0;
      }
      nextTop = top;
    }
    if (pending.length && nextTop !== null) {
      pending.forEach((gap, k) => places.set(gap, nextTop! - 12 * (k + 1)));
    }
    const base = lastBottom === null ? 0 : lastBottom + 2;
    trailing.reverse().forEach((gap, k) => places.set(gap, base + 12 * k));
    return places;
  }

  private scrollToPicked(page: Page, itemRects: Map<number, LayoutRect[]>, gaps: Map<number, number>): void {
    if (this.picked === null) {
      this.scroll = 0;
      return;
    }
    const rects = itemRects.get(this.picked);
    let top: number;
    let bottom: number;
    if (rects?.length) {
      top = Math.min(...rects.map((rect) => rect.y - PAGE_TOP));
      bottom = Math.max(...rects.map((rect) => rect.y - PAGE_TOP + rect.height));
    } else if (gaps.has(this.picked)) {
      top = gaps.get(this.picked)!;
      bottom = top + 10;
    } else return;
    if (top < this.scroll) this.scroll = top;
    else if (bottom > this.scroll + this.viewport) this.scroll = bottom - this.viewport;
    this.scroll = Math.max(0, Math.min(this.maxScroll, this.scroll));
    void page;
  }

  private key(event: KeyboardEvent, page: Page, index: number): void {
    if (event.key === "Enter") {
      event.preventDefault();
      this.actions.enter(page.name, index);
    } else if (event.key === "Escape") {
      event.preventDefault();
      this.actions.pick(page.name, null);
    } else if (event.key === "Delete") {
      event.preventDefault();
      this.actions.remove(page.name, index);
    } else if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const visible = page.items.flatMap((item, at) => (item.hidden ? [] : [at]));
      if (event.ctrlKey || event.metaKey || event.altKey) {
        const position = visible.indexOf(index);
        const next = visible[position + delta];
        if (position >= 0 && next !== undefined) this.actions.move(page.name, index, next);
      } else {
        const position = visible.indexOf(index);
        this.actions.pick(page.name, visible[Math.max(0, Math.min(visible.length - 1, position + delta))] ?? null);
      }
    }
  }

  private startPress(event: PointerEvent, page: Page, index: number): void {
    this.press = { page, index, startX: event.clientX, startY: event.clientY, moved: false, target: null };
    window.addEventListener("pointermove", this.moveHandler);
    window.addEventListener("pointerup", this.upHandler);
  }

  private onMove(event: PointerEvent): void {
    const press = this.press;
    if (!press) return;
    if (!press.moved && Math.hypot(event.clientX - press.startX, event.clientY - press.startY) < 6) return;
    press.moved = true;
    press.target = this.indexAt(event.clientY, press.index);
    this.setDrop(press.target);
  }

  private onUp(event: PointerEvent): void {
    const press = this.press;
    this.press = null;
    this.lastPointerAt = performance.now();
    window.removeEventListener("pointermove", this.moveHandler);
    window.removeEventListener("pointerup", this.upHandler);
    this.clearDrop();
    if (!press) return;
    if (press.moved) {
      const target = press.target;
      if (target !== null && target !== press.index) this.actions.move(press.page.name, press.index, target);
    } else {
      this.actions.pick(press.page.name, press.index);
    }
    void event;
  }

  /** Where a block dropped at this pointer height goes among the other blocks. */
  private indexAt(clientY: number, moving: number | null = null): number {
    const entry = this.entry;
    const page = entry?.page;
    if (!entry || !page) return 0;
    const content = this.content;
    if (!content) return page.items.length;
    const y = (clientY - content.getBoundingClientRect().top) / this.scale + this.scroll;
    const centers: { index: number; center: number }[] = [];
    for (const [index] of page.items.entries()) {
      if (index === moving) continue;
      const rects = entry.layout.filter((rect) => rect.item === index);
      const item = page.items[index]!;
      if (item.hidden) continue;
      if (!rects.length && item.kind === "gap") {
        const gap = this.gapPlaces(page, groupRects(entry.layout)).get(index);
        if (gap !== undefined) centers.push({ index, center: gap + 5 });
        continue;
      }
      if (!rects.length) continue;
      const top = Math.min(...rects.map((rect) => rect.y - PAGE_TOP));
      const bottom = Math.max(...rects.map((rect) => rect.y - PAGE_TOP + rect.height));
      centers.push({ index, center: (top + bottom) / 2 });
    }
    centers.sort((a, b) => a.center - b.center);
    const before = centers.filter((one) => one.center < y).length;
    if (moving === null) return Math.min(page.items.length, before);
    return Math.max(0, Math.min(page.items.length - 1, before));
  }

  private setDrop(target: number): void {
    this.dropAt = target;
    if (!this.inner) return;
    if (!this.dropLine) {
      this.dropLine = h("div.drop-line");
      this.inner.append(this.dropLine);
    }
    const s = this.scale;
    const page = this.entry?.page;
    const y = this.dropY(target, page);
    this.dropLine.style.left = `0`;
    this.dropLine.style.top = `${Math.max(0, y) * s}px`;
    this.dropLine.style.width = `${PAGE_WIDTH * s}px`;
    this.dropLine.style.height = `${2 * s}px`;
  }

  private dropY(target: number, page: Page | null | undefined): number {
    const entry = this.entry;
    if (!entry || !page) return 0;
    const rectsFor = (index: number) => entry.layout.filter((rect) => rect.item === index);
    const gaps = this.gapPlaces(page, groupRects(entry.layout));
    const center = (index: number): number | null => {
      const rects = rectsFor(index);
      if (rects.length) {
        const top = Math.min(...rects.map((rect) => rect.y - PAGE_TOP));
        const bottom = Math.max(...rects.map((rect) => rect.y - PAGE_TOP + rect.height));
        return (top + bottom) / 2;
      }
      const gap = gaps.get(index);
      return gap === undefined ? null : gap + 5;
    };
    const shown: number[] = [];
    for (let index = 0; index < page.items.length; index++) if (!page.items[index]!.hidden && center(index) !== null) shown.push(index);
    if (!shown.length) return 0;
    if (target <= 0) return 0;
    if (target >= shown.length) {
      const last = shown[shown.length - 1]!;
      const rects = rectsFor(last);
      if (rects.length) return Math.max(...rects.map((rect) => rect.y - PAGE_TOP + rect.height)) + 2;
      return (gaps.get(last) ?? 0) + 12;
    }
    const above = center(shown[target - 1]!);
    const below = center(shown[target]!);
    return ((above ?? 0) + (below ?? 0)) / 2;
  }

  private clearDrop(): void {
    this.dropAt = null;
    this.dropLine?.remove();
    this.dropLine = null;
  }
}

function groupRects(rects: LayoutRect[]): Map<number, LayoutRect[]> {
  const map = new Map<number, LayoutRect[]>();
  for (const rect of rects) {
    const list = map.get(rect.item) ?? [];
    list.push(rect);
    map.set(rect.item, list);
  }
  return map;
}

function gameFocus(page: Page): number | null {
  if (page.focus) {
    const found = page.items.findIndex((item, index) => (item.id ?? `item${index + 1}`) === page.focus);
    if (found >= 0) return found;
  }
  const found = page.items.findIndex((item) => !item.hidden && !item.disabled && FOCUSABLE_KINDS.has(item.kind));
  return found >= 0 ? found : null;
}
