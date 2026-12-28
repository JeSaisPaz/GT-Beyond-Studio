// `menus/<page>.toml` as `read_pages` gives it, with the game's layout rectangles (crates/studio-menus).

import type { App, FileEntry } from "../../app.js";

export interface Tile {
  id: string;
  title: string;
  subtitle?: string;
  picture?: string;
}

export interface Action {
  kind: string;
  page?: string;
  car?: string;
  course?: string;
  laps?: number;
  name?: string;
  volume?: number;
  text?: string;
  key?: string;
  value?: boolean | number;
}

export interface Shape {
  shape: string;
  x: number;
  y: number;
  width?: number;
  height?: number;
  text?: string;
  size?: number;
  colour?: string;
  align?: string;
  picture?: string;
  opacity?: number;
}

export interface IconButton {
  id: string;
  picture: string;
  help?: string;
}

export interface Item {
  kind: string;
  id?: string;
  text?: string;
  help?: string;
  disabled?: boolean;
  hidden?: boolean;
  value?: string | number;
  picture?: string;
  on?: boolean;
  options?: string[];
  index?: number;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  max_length?: number;
  width?: number;
  height?: number;
  head?: string[];
  rows?: string[][];
  marked?: number;
  cars?: string[];
  draw?: Shape[];
  buttons?: IconButton[];
  large?: boolean;
  left?: string;
  right?: string;
  action?: Action;
}

export interface Page {
  name: string;
  title: string;
  subtitle?: string;
  background?: string;
  columns?: number;
  focus?: string;
  help?: string;
  tile: Tile;
  items: Item[];
}

export interface LayoutRect {
  item: number;
  part: string | Record<string, number>;
  line: number;
  focusable: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface MenuProblem {
  code: string;
  message: string;
  file?: string;
  line?: number;
  column?: number;
  key?: string;
  severity?: string;
}

export interface PageEntry {
  name: string;
  file: string;
  page: Page | null;
  layout: LayoutRect[];
  problems: MenuProblem[];
}

export interface PagesInfo {
  pages: PageEntry[];
  problems: MenuProblem[];
}

export const KINDS = [
  "button", "toggle", "choice", "slider", "input", "label", "heading", "gap",
  "picture", "progress", "table", "cars", "canvas", "seek", "icons",
] as const;

export const KIND_ICONS: Record<string, string> = {
  button: "mouse-pointer-click", toggle: "check", choice: "chevron-down", slider: "scaling",
  input: "pencil", label: "file", heading: "menu", gap: "arrow-down-to-line", picture: "image",
  progress: "grid-3x3", table: "table", cars: "car", canvas: "paintbrush", seek: "play", icons: "layers",
};

export const ACTION_KINDS = ["open_page", "close", "race", "sound", "message", "set_switch", "set_number"] as const;

export const ACTION_FOR_KIND = new Set([
  "button", "toggle", "choice", "slider", "input", "table", "cars", "seek", "icons",
]);

export const DISABLEABLE = new Set([
  "button", "toggle", "choice", "slider", "input", "table", "cars", "seek", "icons",
]);

export const HAS_HELP = DISABLEABLE;
export const HAS_TEXT = new Set([
  "button", "toggle", "choice", "slider", "input", "label", "heading", "progress", "table", "cars",
]);

export function partName(part: LayoutRect["part"]): string {
  return typeof part === "string" ? part : Object.keys(part)[0] ?? "";
}

export function partArg(part: LayoutRect["part"]): number {
  return typeof part === "string" ? -1 : Object.values(part)[0] ?? -1;
}

export function itemLabel(item: Item, index: number): string {
  if (item.text) return item.text.split("\n")[0] || item.text;
  if (item.kind === "picture" && item.picture) return item.picture;
  return `#${index + 1}`;
}

export function itemId(item: Item, index: number): string {
  return item.id ?? `item${index + 1}`;
}

/** The selection id of an item inside the menus area: `<page>/item/<index>`. */
export function itemSelection(page: string, index: number): string {
  return `${page}/item/${index}`;
}

export function selectionOf(id: string | null): { page: string; item: number | null } {
  if (!id) return { page: "", item: null };
  const at = id.indexOf("/item/");
  if (at < 0) return { page: id, item: null };
  const item = Number(id.slice(at + 6));
  return { page: id.slice(0, at), item: Number.isInteger(item) && item >= 0 ? item : null };
}

export interface Picture {
  name: string;
  file: string;
  entry: FileEntry;
}

/** Own pictures of the mod (`pictures/<name>.png`), by name. */
export function projectPictures(app: App): Picture[] {
  return app.project.files
    .filter((entry) => entry.file.startsWith("pictures/") && entry.file.endsWith(".png"))
    .map((entry) => ({ name: entry.file.slice(9, -4), file: entry.file, entry }))
    .filter((picture) => !picture.name.includes("/") && /^[a-z0-9][a-z0-9_.-]{0,31}$/.test(picture.name))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** JSON without undefined values, as the commands take it. */
export function plain<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function clipBytes(text: string, most: number): string {
  let out = "";
  let size = 0;
  for (const char of text) {
    const bytes = new TextEncoder().encode(char).length;
    if (size + bytes > most) break;
    out += char;
    size += bytes;
  }
  return out;
}

/** The items a page needs before the game can show it. */
export function emptyAction(kind: string, itemKind: string, pages: Page[], current: string): Action {
  switch (kind) {
    case "open_page":
      return { kind, page: (pages.find((page) => page.name !== current) ?? pages[0])?.name ?? "" };
    case "close":
      return { kind };
    case "race":
      return { kind, car: "s2000_99", course: "autumn_ps2", laps: 2 };
    case "sound":
      return { kind, name: "ok" };
    case "message":
      return { kind, text: "Hello" };
    case "set_switch":
      return itemKind === "toggle" ? { kind, key: "switch" } : { kind, key: "switch", value: true };
    default:
      return ["slider", "seek", "choice", "table"].includes(itemKind)
        ? { kind: "set_number", key: "number" }
        : { kind: "set_number", key: "number", value: 0 };
  }
}

export function emptyShape(kind: string, picture?: string): Shape {
  if (kind === "rect") return { shape: "rect", x: 0, y: 0, width: 100, height: 20, colour: "#f08a1dcc" };
  if (kind === "picture") return { shape: "picture", x: 0, y: 0, width: 40, height: 40, picture: picture ?? "logo" };
  return { shape: "text", x: 8, y: 24, text: "Text", size: 14, colour: "#ffffff", align: "left" };
}

export function emptyIconButton(index: number, picture?: string): IconButton {
  return { id: `button_${index + 1}`, picture: picture ?? "logo" };
}
