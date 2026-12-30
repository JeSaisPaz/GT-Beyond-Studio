// `cars/<id>/car.toml` as `project_info` gives it (crates/studio-core/src/car.rs).

import type { WheelName } from "../../view3d/view.js";

export const KINDS = [
  "body", "wheel", "glass", "head_light", "tail_light", "brake_light", "reverse_light", "indicator", "plate",
  "interior", "steering_wheel", "needle_speed", "needle_rpm", "hidden",
] as const;
export type Kind = (typeof KINDS)[number];

export const FINISHES = ["paint", "metal", "chrome", "glass", "rubber", "plastic", "light"] as const;
export type Finish = (typeof FINISHES)[number];

export type Triple = [number, number, number];

export interface Wheel {
  centre: Triple;
  radius: number;
  width: number;
  parts: string[];
}

/** How a steering wheel or needle turns: `angles` in degrees at the two `values`. */
export interface Turn {
  pivot?: Triple;
  axis: Triple;
  angles: [number, number];
  values: [number, number];
}

export interface Material {
  kind?: Finish;
  colour?: string;
  rough?: number;
  metal?: number;
  glow?: number;
  picture?: string;
}

/** One layer of a paint design, as `carpaint` sees it. */
export interface Layer {
  kind: "base" | "stripes" | "picture" | "text" | "shape";
  colour?: string;
  file?: string;
  text?: string;
  shape?: "square" | "circle" | "ring" | "triangle" | "star";
  position?: Triple;
  direction?: Triple;
  size?: [number, number];
  turn?: number;
  mirror?: boolean;
  /** Its name in old files. */
  mirrored?: boolean;
  opacity?: number;
  count?: number;
}

export interface Colour {
  name: string;
  colour: string;
  metallic: number;
  pearl_colour?: string;
  pearl: number;
  /** Material = picture beside car.toml that lies over the paint in this colour. */
  design?: Record<string, string>;
  /** Stickers, stripes and text over the colour, in the finished space. */
  layers?: Layer[];
}

/** The "Standard" colour a set-up car starts with, before the author changes anything about it. */
export function isUntouchedStandard(colour: Colour): boolean {
  return colour.name === "Standard"
    && !colour.pearl_colour
    && !(colour.pearl > 0)
    && Object.keys(colour.design ?? {}).length === 0
    && (colour.layers ?? []).length === 0;
}

/** Where the next own colour goes: in place of the untouched Standard, or at the end of the row. */
export function firstOwnColourIndex(colours: Colour[]): number {
  return colours.length === 1 && isUntouchedStandard(colours[0]!) ? 0 : colours.length;
}

/** One recording of an engine, as `gtts:data` has it. */
export interface Loop {
  rpm: number;
  file: string;
}

export interface Loops {
  on?: Loop[];
  off?: Loop[];
}

/** An engine of the game, changed (`like`), or the mod's own recordings (`on`). */
export interface Engine extends Loops {
  like?: string;
  pitch?: number;
  exhaust?: number;
  shiftRpm?: number;
  volume?: number;
  /** How loud it is on a game's engine; a recording on an own one. */
  turbo?: number | string;
  gears?: Record<string, Loops>;
  shift?: string;
  blowOff?: string;
}

export const DRIVES = ["FF", "FR", "MR", "RR", "4WD"];
export const COUNTRIES = ["JP", "US", "GB", "DE", "FR", "IT", "AU", "KR", "BE", "NL", "SE", "ES"];
/** What a car can take from another car of the game (crates/studio-data/src/fields.rs). */
export const TAKES = [
  "engine", "turbo", "muffler", "drivetrain", "clutch", "gearbox", "lsd", "chassis", "racing_modifications", "suspension", "steering",
  "brakes", "brake_controller", "front_tyres", "rear_tyres", "traction_control", "stability_control",
];

export interface CarFile {
  format: number;
  car: { name: string; like: string; replaces: boolean; maker?: string; price?: number; year?: number };
  data?: { power?: number; weight?: number; drive?: string; take?: Record<string, string> };
  engine?: Engine;
  fit: { scale: number; turn: Triple; move: Triple };
  wheels: Partial<Record<WheelName, Wheel>>;
  /** The driver's eyes. */
  eye?: Triple;
  parts: Record<string, Kind>;
  turns: Record<string, Turn>;
  materials: Record<string, Material>;
  colours: Colour[];
}
