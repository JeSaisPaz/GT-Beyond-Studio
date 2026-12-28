// Searchable lists for a course, a car or a brand: by name, never by id where the game gives one.

import type { App } from "../../app.js";
import { h, icon } from "../../dom.js";
import { button } from "../../fields.js";
import { has, t } from "../../i18n.js";
import type { Catalogue, Course, CoursesInfo } from "./types.js";

export const roundCourseId = (round: { course: string; reverse: boolean }): string => (round.reverse ? `r_${round.course}` : round.course);

/** The name of a course for people; the reverse layout says so in their language. */
export function courseName(courses: Course[] | null, id: string): string {
  if (!courses) return id;
  const found = courses.find((one) => one.id === id) ?? courses.find((one) => one.id === `r_${id}`) ?? courses.find((one) => one.id === id.replace(/^r_/, ""));
  if (!found) return id;
  if (!found.reverse) return found.name;
  const base = courses.find((one) => one.id === found.id.replace(/^r_/, "") && !one.reverse);
  return `${base?.name ?? found.name.replace(/ \([^)]*\)$/, "")} (${t("championships.reverse")})`;
}

export function reasonText(reason: { code: string; message: string }): string {
  return has(`problem.${reason.code}`) ? t(`problem.${reason.code}`) : reason.message;
}

function searchDialog<T>(options: {
  title: string;
  placeholder: string;
  items: T[];
  label(one: T): string;
  note(one: T): string;
  search(one: T, text: string): boolean;
  id(one: T): string;
  symbol: string;
  picture?(one: T): string;
  paint?(courseId: string, img: HTMLImageElement): void;
  current?: string | null;
  reason?: { code: string; message: string } | null;
  empty: string;
  typed: string;
  pick(item: T): string;
}): Promise<string | null> {
  return new Promise((resolve) => {
    let answer: string | null = null;
    let active = Math.max(0, options.current ? options.items.findIndex((one) => options.id(one) === options.current) : 0);
    let shown: T[] = [];
    const list = h("ul.picks", { role: "listbox" });
    const empty = h("p.note", {}, options.empty);
    const reason = options.reason ? h("p.note.reason", {}, reasonText(options.reason)) : null;
    const input = h("input", {
      type: "search", spellcheck: "false", placeholder: options.reason ? options.typed : options.placeholder, "aria-label": options.placeholder,
    });
    const typedButton = button(t("choose"), () => {
      const typed = input.value.trim();
      if (typed) finish(typed);
    }, { kind: "main", icon: "check" });
    const typedRow = options.reason
      ? h("div.typed", {}, h("div.buttons", {}, typedButton, button(t("cancel"), () => dialog.close())))
      : null;

    function finish(value: string): void {
      answer = value;
      dialog.close();
    }

    function draw(): void {
      const text = input.value.trim().toLowerCase();
      shown = options.items.filter((one) => !text || options.search(one, text));
      if (active >= shown.length) active = Math.max(0, shown.length - 1);
      list.replaceChildren(...shown.map((one, at) => {
        const row = h("button.pick", {
          type: "button", role: "option", "aria-selected": String(at === active), "data-key": `pick.${options.id(one)}`,
          onclick: () => finish(options.pick(one)),
          onmousemove: () => { if (active !== at) { active = at; mark(); } },
        },
          options.picture ? h("figure.track", {}, h("span.track-none", {}, icon(options.symbol)), h("img.track-img", { alt: "" })) : icon(options.symbol),
          h("span", {}, options.label(one)), h("em", {}, options.note(one)));
        if (options.picture) {
          const img = row.querySelector<HTMLImageElement>("img.track-img")!;
          options.paint?.(options.picture(one), img);
        }
        return row;
      }));
      empty.hidden = shown.length > 0 || !!options.reason;
      empty.textContent = options.empty;
      list.hidden = shown.length === 0;
      mark();
    }

    function mark(): void {
      [...list.children].forEach((child, at) => child.setAttribute("aria-selected", String(at === active)));
      list.children[active]?.scrollIntoView({ block: "nearest" });
    }

    input.addEventListener("input", () => {
      active = 0;
      draw();
    });
    input.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        if (shown.length) { active = (active + 1) % shown.length; mark(); }
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        if (shown.length) { active = (active - 1 + shown.length) % shown.length; mark(); }
      } else if (event.key === "Enter") {
        event.preventDefault();
        if (options.reason) {
          const typed = input.value.trim();
          if (typed) finish(typed);
          else if (shown.length) finish(options.pick(shown[active]!));
        } else if (shown[active]) {
          finish(options.pick(shown[active]!));
        }
      }
    });

    const dialog = h("dialog.picker", {},
      h("h2", {}, options.title),
      h("label.search", {}, icon("search"), input),
      reason,
      typedRow,
      list,
      empty);
    dialog.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        dialog.close();
      }
    });
    dialog.addEventListener("close", () => {
      resolve(answer);
      dialog.remove();
    });
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    draw();
  });
}

export function pickCourse(app: App, loadCourses: () => Promise<CoursesInfo>, current?: string | null): Promise<Course | null> {
  return loadCourses().then((info) => searchDialog<Course>({
    title: t("championships.chooseCourse"),
    placeholder: t("championships.searchCourses"),
    items: info.courses,
    label: (one) => courseName(info.courses, one.id),
    note: (one) => one.id,
    search: (one, text) => courseName(info.courses, one.id).toLowerCase().includes(text) || one.id.includes(text),
    id: (one) => one.id,
    symbol: "flag",
    picture: info.pictures ? (one) => one.id : undefined,
    paint: (courseId, img) => paintCourse(app, courseId, img, info),
    current: current ?? null,
    empty: t("championships.noCourse"),
    typed: "",
    pick: (one) => one.id,
  }).then((id) => (id ? info.courses.find((one) => one.id === id) ?? null : null)));
}

/** Small outline pictures from the installed game, fetched once for each course. */
const pictures = new Map<string, string | null>();
const loading = new Set<string>();
function paintCourse(app: App, courseId: string, img: HTMLImageElement, info: CoursesInfo): void {
  if (!info.pictures) return;
  const key = courseId.replace(/^r_/, "");
  img.dataset.course = key;
  const cached = pictures.get(key);
  const show = (data: string) => {
    const apply = (one: HTMLImageElement) => {
      one.src = data;
      one.classList.add("there");
    };
    apply(img);
    for (const one of document.querySelectorAll<HTMLImageElement>(`img.track-img[data-course="${CSS.escape(key)}"]`)) {
      if (one.isConnected) apply(one);
    }
  };
  if (cached === undefined) {
    if (!loading.has(key)) {
      loading.add(key);
      void app.ask<{ data: string } | null>("championship_course_picture", { course: key }).then((reply) => {
        loading.delete(key);
        const data = reply.ok && reply.value?.data ? `data:image/png;base64,${reply.value.data}` : null;
        pictures.set(key, data);
        if (data) show(data);
      });
    }
    return;
  }
  if (cached) show(cached);
}

export { paintCourse };

export function loadCatalogue(app: App): Promise<Catalogue> {
  return app.ask<Catalogue>("championship_cars").then((reply) => {
    if (reply.ok && reply.value) return reply.value;
    return { cars: [], makers: [], reason: reply.problems[0] ?? { code: "E_DATA_GAME", message: "The car list could not be read." } };
  });
}

export function pickCar(app: App, load: () => Promise<Catalogue>, current?: string | null): Promise<string | null> {
  return load().then((catalogue) => searchDialog({
    title: t("championships.chooseCar"),
    placeholder: t("championships.searchCars"),
    items: catalogue.cars,
    label: (car) => car.name,
    note: (car) => car.maker,
    search: (car, text) => `${car.name} ${car.maker} ${car.id}`.toLowerCase().includes(text),
    id: (car) => car.id,
    symbol: "car",
    current: current ?? null,
    reason: catalogue.reason,
    empty: t("championships.noCars"),
    typed: t("championships.typeCarId"),
    pick: (car) => car.id,
  }));
}

export function pickMaker(app: App, load: () => Promise<Catalogue>, current?: string | null): Promise<string | null> {
  return load().then((catalogue) => searchDialog({
    title: t("championships.chooseMaker"),
    placeholder: t("championships.searchMakers"),
    items: catalogue.makers,
    label: (maker) => maker.name,
    note: () => "",
    search: (maker, text) => `${maker.name} ${maker.id}`.toLowerCase().includes(text),
    id: (maker) => maker.id,
    symbol: "circle-dot",
    current: current ?? null,
    reason: catalogue.reason,
    empty: t("championships.noMakers"),
    typed: t("championships.typeMakerId"),
    pick: (maker) => maker.id,
  }));
}
