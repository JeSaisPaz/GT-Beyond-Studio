// What the properties show for the championship, a round, an opponent, a prize or a place.

import type { App } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { h, icon } from "../../dom.js";
import { button, buttons, chooseField, group, numberField, textField } from "../../fields.js";
import { has, t } from "../../i18n.js";
import { pickCar, pickCourse, pickMaker, roundCourseId, courseName, reasonText } from "./pickers.js";
import type { Catalogue, Championship, Course, CoursesInfo, EntryInfo, Selection } from "./types.js";

export interface PanelContext {
  app: App;
  entry: EntryInfo;
  data: Championship;
  sel: Selection;
  courses: Course[] | null;
  catalogue: Catalogue | null;
  loadCourses(): Promise<CoursesInfo>;
  loadCatalogue(): Promise<Catalogue>;
  carName(id: string | undefined): string;
  makerName(id: string | undefined): string;
  problems(match: (key: string | undefined) => boolean): Problem[];
  run(name: string, fields: object): Promise<boolean>;
}

export const placeName = (at: number): string => t(`championships.place${Math.min(at + 1, 4)}`);

export function problemText(problem: Problem): string {
  if (has(`problem.${problem.code}`)) return t(`problem.${problem.code}`);
  if (problem.code === "E_CHAMP_VALID" && problem.message.startsWith("car list:")) return t("championships.noCarList");
  return problem.message;
}

function problems(ctx: PanelContext, match: (key: string | undefined) => boolean): HTMLElement[] {
  return ctx.problems(match).map((problem) => h(`p.problem-inline.${problem.severity === "warning" ? "warning" : "error"}`, {},
    icon(problem.severity === "warning" ? "triangle-alert" : "circle-alert"), h("span", {}, problemText(problem))));
}

function atKey(ctx: PanelContext, key: string): HTMLElement[] {
  return problems(ctx, (one) => one === key);
}

function underKey(ctx: PanelContext, prefix: string): HTMLElement[] {
  return problems(ctx, (one) => !!one && (one === prefix || one.startsWith(`${prefix}.`)));
}

/** A row of a list in the properties: a name and a button to take it out. */
function pickRow(label: string, key: string, remove: () => void, removeLabel: string): HTMLElement {
  return h("li.pick-row", {}, h("span", {}, label), h("button.plain", { type: "button", "data-key": key, title: removeLabel, "aria-label": removeLabel, onclick: remove }, icon("x")));
}

export function championshipPanel(ctx: PanelContext): HTMLElement[] {
  const { data, entry } = ctx;
  const id = entry.id;
  const set = (fields: object) => ctx.run("change_championship", { championship: id, ...fields });
  const setEntry = (fields: object) => ctx.run("change_entry", { championship: id, ...fields });
  const drivers = data.drivers ?? [];
  const allowedCars = data.entry.cars ?? [];
  const allowedMakers = data.entry.makers ?? [];

  return [
    group(t("championships.championship"),
      textField({ key: "champ.name", label: t("championships.name"), value: data.name, change: (value) => void set({ name: value ?? "" }) }),
      ...atKey(ctx, "name"),
      textField({ key: "champ.description", label: t("championships.description"), value: data.description ?? "", absent: t("championships.noDescription"), change: (value) => void set({ description: value ?? "" }) }),
      ...atKey(ctx, "description")),
    group(t("championships.entry"),
      numberField({ key: "champ.entry_fee", label: t("championships.entryFee"), value: data.entry_fee ?? undefined, unit: t("championships.unitCredits"), absent: t("championships.free"), step: 100, digits: 0, change: (value) => void set({ entry_fee: value ?? -1 }) }),
      ...atKey(ctx, "entry_fee"),
      chooseField({
        key: "champ.repeat", label: t("championships.repeat"), value: data.repeat,
        choices: [["once", t("championships.repeatOnce")], ["always", t("championships.repeatAlways")]],
        change: (value) => void set({ repeat: value }),
      }),
      ...atKey(ctx, "repeat"),
      h("div.field", {}, h("span", {}, t("championships.drivers")),
        drivers.length === 0 ? h("p.note", {}, "—") : h("ul.picks", {}, ...drivers.map((name, at) => h("li.edit-row", {},
          textField({ key: `driver.${at}`, label: t("championships.driver", { n: at + 1 }), value: name, change: (value) => {
            void set({ drivers: drivers.map((old, place) => (place === at ? value ?? "" : old)) });
          } }),
          h("button.plain", {
            type: "button", "data-key": `driver.remove.${at}`, title: t("championships.removeDriver"), "aria-label": t("championships.removeDriver"),
            onclick: () => void set({ drivers: drivers.filter((_, place) => place !== at) }),
          }, icon("x"))))),
        ...underKey(ctx, "drivers"),
        drivers.length < 3 ? button(t("championships.addDriver"), () => void set({ drivers: [...drivers, ""] }), { icon: "plus", key: "add-driver" }) : null),
      h("div.field", {}, h("span", {}, t("championships.allowedCars")),
        h("ul.picks", {}, ...allowedCars.map((car, at) => pickRow(ctx.carName(car), `allowed.car.${at}`, () => {
          const next = allowedCars.filter((_, place) => place !== at);
          void setEntry({ cars: next });
        }, t("championships.removeItem")))),
        allowedCars.length === 0 && allowedMakers.length === 0 ? h("p.note", {}, t("championships.anyEntry")) : null,
        ...underKey(ctx, "entry.cars"),
        button(t("championships.addAllowedCar"), () => void (async () => {
          const car = await pickCar(ctx.app, ctx.loadCatalogue, null);
          if (car) await setEntry({ cars: [...allowedCars, car] });
        })(), { icon: "plus", key: "add-allowed-car" })),
      h("div.field", {}, h("span", {}, t("championships.allowedBrands")),
        h("ul.picks", {}, ...allowedMakers.map((maker, at) => pickRow(ctx.makerName(maker), `allowed.maker.${at}`, () => {
          const next = allowedMakers.filter((_, place) => place !== at);
          void setEntry({ makers: next });
        }, t("championships.removeItem")))),
        ...underKey(ctx, "entry.makers"),
        button(t("championships.addAllowedBrand"), () => void (async () => {
          const maker = await pickMaker(ctx.app, ctx.loadCatalogue, null);
          if (maker) await setEntry({ makers: [...allowedMakers, maker] });
        })(), { icon: "plus", key: "add-allowed-brand" })),
      numberField({ key: "entry.max_power_ps", label: t("championships.maxPower"), value: data.entry.max_power_ps ?? undefined, unit: t("championships.unitPs"), absent: t("championships.noLimit"), step: 10, digits: 0, change: (value) => void setEntry({ max_power_ps: value ?? 0 }) }),
      ...underKey(ctx, "entry.max_power_ps"),
      ...problems(ctx, (key) => key === "entry" || key === "car list")),
  ];
}

export function roundPanel(ctx: PanelContext): HTMLElement[] {
  const { data, entry, sel } = ctx;
  if (sel.at !== "round") return [];
  const round = sel.round;
  const one = data.rounds[round];
  if (!one) return [];
  const id = entry.id;
  const change = (fields: object) => ctx.run("change_round", { championship: id, round, ...fields });
  const courseId = roundCourseId(one);
  const player = one.player_car;
  const move = async (to: number) => {
    if (await ctx.run("move_round", { championship: id, from: round, to })) ctx.app.select("championships", `${id}/round/${to}`);
  };
  return [
    group(t("championships.roundTitle", { n: round + 1 }),
      h("div.field", {}, h("span", {}, t("championships.course")),
        h("button.pick", {
          type: "button", "data-key": "round.course",
          onclick: () => void (async () => {
            const picked = await pickCourse(ctx.app, ctx.loadCourses, courseId);
            if (!picked) return;
            const reverse = picked.id.startsWith("r_");
            await change({ course: reverse ? picked.id.slice(2) : picked.id, reverse });
          })(),
        }, icon("flag"), h("span", {}, courseName(ctx.courses, courseId)))),
      ...atKey(ctx, `rounds.${round}.course`),
      numberField({ key: "round.laps", label: t("championships.lapsField"), value: one.laps, step: 1, digits: 0, change: (value) => void change({ laps: value ?? 0 }) }),
      ...atKey(ctx, `rounds.${round}.laps`),
      h("div.field", {}, h("span", {}, t("championships.playerCar")),
        h("div.pick-line", {},
          h("button.pick", {
            type: "button", "data-key": "round.player_car",
            onclick: () => void (async () => {
              const car = await pickCar(ctx.app, ctx.loadCatalogue, player ?? null);
              if (car) await change({ player_car: car });
            })(),
          }, icon("car"), h("span", {}, player ? ctx.carName(player) : t("championships.anyCar"))),
          player ? h("button.plain", {
            type: "button", "data-key": "round.player_car.clear", title: t("championships.clearCar"), "aria-label": t("championships.clearCar"),
            onclick: () => void change({ player_car: "" }),
          }, icon("x")) : null)),
      ...atKey(ctx, `rounds.${round}.player_car`),
      buttons(
        button(t("championships.backToEntry"), () => ctx.app.select("championships", id), { icon: "chevron-right", key: "back-to-entry" }),
        button(t("championships.moveUp"), () => void move(round - 1), { icon: "arrow-up", disabled: round === 0, key: "move-round-up" }),
        button(t("championships.moveDown"), () => void move(round + 1), { icon: "arrow-down", disabled: round + 1 >= data.rounds.length, key: "move-round-down" }),
        button(t("championships.removeRound"), () => void (async () => {
          if (await ctx.run("remove_round", { championship: id, round })) {
            const left = data.rounds.length - 1;
            ctx.app.select("championships", left > 0 ? `${id}/round/${Math.min(round, left - 1)}` : id);
          }
        })(), { icon: "trash-2", key: "remove-round" })),
      ...problems(ctx, (key) => key === `rounds.${round}`)),
    group(t("championships.opponents"),
      ...one.opponents.map((opponent, at) => h("button.pick", {
        type: "button", "data-key": `round.opponent.${at}`, "aria-selected": String(ctx.sel.at === "opponent" && ctx.sel.round === round && ctx.sel.opponent === at),
        onclick: () => ctx.app.select("championships", `${id}/round/${round}/opponent/${at}`),
      }, icon("car"), h("span", {}, ctx.carName(opponent.car)), h("em", {}, String(opponent.skill)))),
      button(t("championships.addOpponent"), () => void (async () => {
        const car = await pickCar(ctx.app, ctx.loadCatalogue, null);
        if (!car) return;
        if (await ctx.run("add_opponent", { championship: id, round, car })) ctx.app.select("championships", `${id}/round/${round}/opponent/${one.opponents.length}`);
      })(), { icon: "plus", key: "add-opponent" }),
      ...underKey(ctx, `rounds.${round}.opponents`)),
  ];
}

export function opponentPanel(ctx: PanelContext): HTMLElement[] {
  const { data, entry, sel } = ctx;
  if (sel.at !== "opponent") return [];
  const { round, opponent } = sel;
  const one = data.rounds[round]?.opponents[opponent];
  if (!one) return [];
  const id = entry.id;
  const change = (fields: object) => ctx.run("change_opponent", { championship: id, round, opponent, ...fields });
  const prefix = `rounds.${round}.opponents.${opponent}`;
  return [
    group(t("championships.opponentTitle", { n: opponent + 1 }),
      h("div.field", {}, h("span", {}, t("championships.car")),
        h("button.pick", {
          type: "button", "data-key": "opponent.car",
          onclick: () => void (async () => {
            const car = await pickCar(ctx.app, ctx.loadCatalogue, one.car);
            if (car) await change({ car });
          })(),
        }, icon("car"), h("span", {}, ctx.carName(one.car))),
        ...atKey(ctx, `${prefix}.car`)),
      numberField({ key: "opponent.skill", label: t("championships.skill"), value: one.skill, step: 1, digits: 0, change: (value) => void change({ skill: value ?? 0 }) }),
      ...atKey(ctx, `${prefix}.skill`),
      numberField({ key: "opponent.colour", label: t("championships.colour"), value: one.colour ?? undefined, absent: t("championships.firstColour"), step: 1, digits: 0, change: (value) => void change({ colour: value ?? -1 }) }),
      ...atKey(ctx, `${prefix}.colour`),
      buttons(
        button(t("championships.backToRound"), () => ctx.app.select("championships", `${id}/round/${round}`), { icon: "chevron-right", key: "back-to-round" }),
        button(t("championships.removeOpponent"), () => void (async () => {
          if (await ctx.run("remove_opponent", { championship: id, round, opponent })) ctx.app.select("championships", `${id}/round/${round}`);
        })(), { icon: "trash-2", key: "remove-opponent" }))),
  ];
}

export function prizePanel(ctx: PanelContext): HTMLElement[] {
  const { data, entry, sel } = ctx;
  if (sel.at !== "prize") return [];
  const place = sel.place;
  const one = data.prizes[place];
  if (!one) return [];
  const id = entry.id;
  const change = (fields: object) => ctx.run("change_prize", { championship: id, place, ...fields });
  const prefix = `prizes.${place}`;
  return [
    group(t("championships.prizeTitle", { place: placeName(place) }),
      numberField({ key: "prize.credits", label: t("championships.credits"), value: one.credits ?? undefined, unit: t("championships.unitCredits"), step: 100, digits: 0, change: (value) => void change({ credits: value ?? -1 }) }),
      ...atKey(ctx, `${prefix}.credits`),
      h("div.field", {}, h("span", {}, t("championships.prizeCar")),
        h("div.pick-line", {},
          h("button.pick", {
            type: "button", "data-key": "prize.car",
            onclick: () => void (async () => {
              const car = await pickCar(ctx.app, ctx.loadCatalogue, one.car ?? null);
              if (car) await change({ car });
            })(),
          }, icon("car"), h("span", {}, one.car ? ctx.carName(one.car) : "—")),
          one.car ? h("button.plain", {
            type: "button", "data-key": "prize.car.clear", title: t("championships.removeItem"), "aria-label": t("championships.removeItem"),
            onclick: () => void change({ car: "" }),
          }, icon("x")) : null)),
      ...atKey(ctx, `${prefix}.car`),
      buttons(button(t("championships.removePrize"), () => void (async () => {
        if (await ctx.run("remove_prize", { championship: id, place })) ctx.app.select("championships", id);
      })(), { icon: "trash-2", key: "remove-prize" }))),
  ];
}

export function pointsPanel(ctx: PanelContext): HTMLElement[] {
  const { data, entry, sel } = ctx;
  if (sel.at !== "points") return [];
  const place = sel.place;
  if (place >= data.points.length) return [];
  const id = entry.id;
  const points = data.points;
  return [
    group(t("championships.pointsTitle", { place: placeName(place) }),
      numberField({ key: "points.value", label: t("championships.points"), value: points[place], step: 1, digits: 0, change: (value) => {
        void ctx.run("change_championship", { championship: id, points: points.map((old, at) => (at === place ? value ?? 0 : old)) });
      } }),
      ...atKey(ctx, `points.${place}`),
      buttons(button(t("championships.removePlace"), () => void (async () => {
        if (points.length <= 1) return;
        if (await ctx.run("change_championship", { championship: id, points: points.filter((_, at) => at !== place) })) ctx.app.select("championships", id);
      })(), { icon: "trash-2", disabled: points.length <= 1, key: "remove-place" }))),
  ];
}

export function statusText(reason: { code: string; message: string }): string {
  return reasonText(reason);
}

