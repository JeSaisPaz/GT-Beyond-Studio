// What the window knows, and what an area of it is. An area is one folder in areas/ and one line in areas/index.ts.

import { bytes, call, choose, chooseFiles, type Choice, type Problem, type Reply } from "./bridge.js";

export interface FileEntry {
  file: string;
  size: number;
  modified: number;
}

export interface CarEntry {
  id: string;
  car: import("./areas/cars/car.js").CarFile | null;
  problems: Problem[];
  model: FileEntry | null;
}

export interface BrandEntry {
  id: string;
  brand: { name: string; country: string; logo: string; every_days: number } | null;
  problems: Problem[];
}

/** `liveries/<id>.toml`: gtcore's `livery.rs` in GT-PSP-Decomp has the format. */
export interface LiveryEntry {
  id: string;
  livery: {
    name: string;
    car: string;
    car_sha256: string;
    base: string;
    /** Absent = true. */
    over_original?: boolean;
    layer?: import("./areas/cars/car.js").Layer[];
  } | null;
  problems: Problem[];
}

/** `tracks/<id>/track.toml` and its model. */
export interface TrackEntry {
  id: string;
  name: string;
  has_model: boolean;
}

export interface Manifest {
  id: string;
  name: string;
  version: string;
  author: string;
  description?: string;
  permissions: string[];
}

/** The answer of `project_info`. */
export interface Project {
  folder: string;
  revision: string;
  id: string;
  manifest: Manifest | null;
  problems: Problem[];
  cars: CarEntry[];
  brands: BrandEntry[];
  liveries: LiveryEntry[];
  tracks: TrackEntry[];
  files: FileEntry[];
  can_undo: boolean;
  can_redo: boolean;
}

/** What is selected: an area's own thing, by a name the area understands. */
export interface Selection {
  area: string;
  id: string;
}

export interface TreeNode {
  id: string;
  label: string;
  icon: string;
  /** Said at the end of the row, quietly. */
  note?: string;
  wrong?: boolean;
  children?: TreeNode[];
  /** Closed until the user opens it. */
  closed?: boolean;
}

export interface Tool {
  id: string;
  icon: string;
  label: string;
  run(event: MouseEvent): void;
  /** Lit: a mode that is on. */
  on?: boolean;
  disabled?: boolean;
  /** Begins a new group of tools. */
  apart?: boolean;
}

/** An open area. It lives as long as the project is open and is hidden while another one shows. */
export interface OpenArea {
  /** The project, the selection or the language changed, or the area is shown again. */
  update(): void;
  /** The buttons above the view. */
  tools(): Tool[];
  /** Names of what was typed and is in no file yet; the window asks before it closes. */
  unsaved?(): string[];
  /** Puts all of that into its files; false when something could not be saved. */
  save?(): Promise<boolean>;
  close?(): void;
}

export interface Area {
  /** Its folder, the first part of its texts, and its name in a selection. `texts` holds `<id>.title`. */
  id: string;
  icon: string;
  /** Its part of the project tree. */
  tree?(app: App): TreeNode[];
  /** Reads what `tree` needs beyond the project itself; called while the area is not open. */
  look?(app: App): Promise<void>;
  open(app: App, view: HTMLElement, properties: HTMLElement): OpenArea;
  /** Files let go over the window while the area shows. */
  drop?(app: App, paths: string[]): void;
}

/** What an area may use of the window. */
export interface App {
  readonly project: Project;
  /** The selection if it is this area's. */
  selected(area: string): string | null;
  select(area: string, id: string | null): void;
  /**
   * Runs a command that changes the project, reads the project again and shows what went wrong.
   * Null when it failed.
   */
  run<T = unknown>(name: string, fields?: object): Promise<T | null>;
  /** Sets one value of a .toml file; null takes it out. */
  set(file: string, key: (string | number)[], value: unknown): Promise<unknown>;
  /** Runs a command that only reads; nothing is shown when it fails. */
  ask<T>(name: string, fields?: object): Promise<Reply<T>>;
  bytes(file: string): Promise<ArrayBuffer>;
  choose(choice: Choice): Promise<string | null>;
  /** Shows problems until the user or the next success closes them; an empty list closes them. */
  problems(all: Problem[]): void;
  /** Says in the status line what happens. */
  say(text: string): void;
  /** Draws tools and tree again: a mode changed. */
  refresh(): void;
}

export { bytes, call, choose, chooseFiles };
