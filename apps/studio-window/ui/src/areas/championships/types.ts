// The answer of `championship_list`, `championship_courses` and `championship_cars` (crates/studio-app/src/areas/champ.rs).

import type { Problem } from "../../bridge.js";

export interface Opponent {
  car: string;
  skill: number;
  colour?: number;
}

export interface Round {
  course: string;
  reverse: boolean;
  laps: number;
  player_car?: string;
  opponents: Opponent[];
}

export interface Prize {
  credits?: number;
  car?: string;
}

export interface Entry {
  cars?: string[];
  makers?: string[];
  max_power_ps?: number;
}

export interface Championship {
  id: string;
  name: string;
  description?: string;
  picture?: string;
  drivers: string[];
  entry_fee?: number;
  repeat: "once" | "always";
  points: number[];
  entry: Entry;
  rounds: Round[];
  prizes: Prize[];
}

export interface EntryInfo {
  id: string;
  name: string;
  data: Championship | null;
  problems: Problem[];
  file: string;
}

export interface Course {
  id: string;
  name: string;
  reverse: boolean;
}

export interface CoursesInfo {
  courses: Course[];
  pictures: boolean;
}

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
}

export interface Maker {
  id: string;
  name: string;
}

export interface Catalogue {
  cars: GameCar[];
  makers: Maker[];
  reason: Problem | null;
}

export type Selection =
  | { champ: string; at: "root" }
  | { champ: string; at: "round"; round: number }
  | { champ: string; at: "opponent"; round: number; opponent: number }
  | { champ: string; at: "prize"; place: number }
  | { champ: string; at: "points"; place: number };
