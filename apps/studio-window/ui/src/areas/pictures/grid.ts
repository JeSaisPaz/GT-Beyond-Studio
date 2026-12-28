// A grid of picture tiles that draws only the rows in view, so a thousand pictures stay quick.

import { h, icon } from "../../dom.js";

export interface GridItem {
  id: string;
  title: string;
  sub: string;
  badge?: string;
  missing?: boolean;
}

const TILE_W = 150;
const TILE_H = 166;
const GAP = 8;
const PAD = 12;
const ROW_H = TILE_H + GAP;

export class ThumbGrid {
  readonly element = h("div.grid-scroll", { tabindex: 0, role: "listbox" });
  private rows = h("div.grid-rows");
  private items: GridItem[] = [];
  private selected = "";
  private columns = 1;
  private frame = 0;
  private observer: ResizeObserver;

  constructor(
    private label: () => string,
    private load: (id: string) => Promise<string | null>,
    private pick: (id: string, index: number) => void,
    private erase: (id: string) => void,
  ) {
    this.element.append(this.rows);
    this.element.addEventListener("scroll", () => this.schedule());
    this.observer = new ResizeObserver(() => {
      const columns = this.countColumns();
      if (columns !== this.columns) {
        this.columns = columns;
        this.rows.replaceChildren();
        this.draw();
      }
    });
    this.observer.observe(this.element);
    this.element.addEventListener("keydown", (event: KeyboardEvent) => {
      if (!this.items.length) return;
      const at = Math.max(0, this.items.findIndex((item) => item.id === this.selected));
      let next = at;
      if (event.key === "ArrowRight") next = Math.min(this.items.length - 1, at + 1);
      else if (event.key === "ArrowLeft") next = Math.max(0, at - 1);
      else if (event.key === "ArrowDown") next = Math.min(this.items.length - 1, at + this.columns);
      else if (event.key === "ArrowUp") next = Math.max(0, at - this.columns);
      else if (event.key === "Enter") next = at;
      else if (event.key === "Delete" || event.key === "Backspace") {
        if (this.selected) this.erase(this.selected);
        event.preventDefault();
        return;
      } else if (event.key === "Escape") {
        this.pick("", -1);
        event.preventDefault();
        return;
      } else return;
      event.preventDefault();
      const item = this.items[next]!;
      if (event.key !== "Enter") this.reveal(next);
      if (item.id !== this.selected || event.key === "Enter") this.pick(item.id, next);
    });
  }

  close(): void {
    this.observer.disconnect();
    cancelAnimationFrame(this.frame);
  }

  set(items: GridItem[], selected: string): void {
    this.items = items;
    this.selected = selected;
    this.element.setAttribute("aria-label", this.label());
    this.columns = this.countColumns();
    this.rows.style.height = `${PAD * 2 + Math.ceil(items.length / this.columns) * ROW_H}px`;
    this.rows.replaceChildren();
    this.draw();
  }

  focus(): void {
    this.element.focus({ preventScroll: true });
  }

  private countColumns(): number {
    const width = this.element.clientWidth || 800;
    return Math.max(1, Math.floor((width - PAD * 2 + GAP) / (TILE_W + GAP)));
  }

  private reveal(index: number): void {
    const row = Math.floor(index / this.columns);
    const top = PAD + row * ROW_H;
    const height = this.element.clientHeight || 500;
    if (top < this.element.scrollTop + PAD) this.element.scrollTop = Math.max(0, top - PAD);
    else if (top + TILE_H > this.element.scrollTop + height - PAD) this.element.scrollTop = top + TILE_H + PAD - height;
  }

  private schedule(): void {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.draw();
    });
  }

  private draw(): void {
    const columns = this.countColumns();
    this.columns = columns;
    const height = this.element.clientHeight || 500;
    const first = Math.max(0, Math.floor((this.element.scrollTop - PAD) / ROW_H) - 1);
    const last = Math.min(this.items.length, Math.ceil((this.element.scrollTop + height) / ROW_H) * columns + columns * 2);
    const startIndex = first * columns;
    const endIndex = Math.min(this.items.length, last + columns * 2);
    this.rows.replaceChildren(...this.items.slice(startIndex, endIndex).map((item, offset) => {
      const index = startIndex + offset;
      const row = Math.floor(index / columns);
      const column = index % columns;
      const chosen = item.id === this.selected;
      const image = h("img", { alt: "", loading: "lazy", draggable: "false" });
      const thumb = h("span.picture-thumb", {}, item.missing ? icon("triangle-alert") : image);
      const tile = h("button.picture-tile", {
        type: "button", role: "option", tabindex: -1, "data-id": item.id, "aria-selected": String(chosen), "aria-label": `${item.title} ${item.sub}`,
        onclick: () => {
          this.focus();
          this.pick(item.id, index);
        },
      },
      thumb,
      h("span.tile-name", {}, item.title),
      h("span.tile-sub", {}, item.sub),
      item.badge ? h("em.badge", {}, item.badge) : null);
      if (item.missing) tile.classList.add("wrong");
      tile.style.left = `${PAD + column * (TILE_W + GAP)}px`;
      tile.style.top = `${PAD + row * ROW_H}px`;
      if (!item.missing) {
        void this.load(item.id).then((url) => {
          if (!tile.isConnected) return;
          if (url) {
            image.onload = () => image.classList.add("on");
            image.src = url;
          } else {
            thumb.replaceChildren(icon("triangle-alert"));
          }
        }).catch(() => {
          if (tile.isConnected) thumb.replaceChildren(icon("triangle-alert"));
        });
      }
      return tile;
    }));
  }
}
