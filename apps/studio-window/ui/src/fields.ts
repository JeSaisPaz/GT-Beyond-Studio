// The rows of the properties panel, in the manner of the game's Options pages: name above, value in pale blue below.

import { h, icon, type Child } from "./dom.js";
import { t } from "./i18n.js";

/** A group with a name and a dotted line behind it. */
export function group(title: string, ...children: Child[]): HTMLElement {
  return h("section.group", {}, h("h3", {}, h("span", {}, title)), ...children);
}

interface Common {
  /** Names the field for the focus and for tests; the key it sets. */
  key: string;
  label: string;
  /** Shown in place of an absent value. */
  absent?: string;
}

export function textField(field: Common & { value?: string; list?: string; change(value: string | null): void }): HTMLElement {
  const input = h("input", {
    "data-key": field.key, type: "text", spellcheck: "false", list: field.list,
    value: field.value ?? "", placeholder: field.absent,
    onchange: () => field.change(input.value.trim() || null),
  });
  return h("label.field", {}, h("span", {}, field.label), input);
}

export interface NumberOptions {
  value?: number;
  unit?: string;
  step?: number;
  digits?: number;
  change(value: number | null): void;
}

function numberInput(key: string, options: NumberOptions, absent?: string): HTMLInputElement {
  const shown = options.value === undefined ? "" : String(Number(options.value.toFixed(options.digits ?? 3)));
  const input = h("input", {
    "data-key": key, type: "number", step: options.step ?? "any", value: shown, placeholder: absent,
    onchange: () => {
      if (input.validity.badInput) {
        input.value = shown;
        return;
      }
      if (input.value === "") options.change(null);
      else if (Number.isFinite(input.valueAsNumber)) options.change(input.valueAsNumber);
      else input.value = shown;
    },
  });
  return input;
}

export function numberField(field: Common & NumberOptions): HTMLElement {
  return h("label.field", {}, h("span", {}, field.label),
    h("span.with-unit", {}, numberInput(field.key, field, field.absent), field.unit ? h("em", {}, field.unit) : null));
}

/** Three numbers in one row: a place, a turn. */
export function tripleField(field: Common & { value: number[]; names?: string[]; unit?: string; step?: number; digits?: number; change(value: number[]): void }): HTMLElement {
  const names = field.names ?? ["X", "Y", "Z"];
  return h("div.field", { role: "group", "aria-label": field.label }, h("span", {}, field.unit ? `${field.label} (${field.unit})` : field.label),
    h("div.triple", {}, ...names.map((name, n) => {
      const input = numberInput(`${field.key}.${n}`, {
        value: field.value[n], step: field.step, digits: field.digits,
        change: (value) => field.change(field.value.map((old, at) => (at === n ? value ?? 0 : old))),
      });
      input.setAttribute("aria-label", `${field.label} ${name}`);
      return h("span.axis", { "data-axis": name }, input);
    })));
}

export function chooseField(field: Common & { value: string; choices: [value: string, label: string][]; change(value: string): void }): HTMLElement {
  const select = h("select", { "data-key": field.key, onchange: () => field.change(select.value) },
    ...field.choices.map(([value, label]) => h("option", { value }, label)));
  select.value = field.value;
  return h("label.field", {}, h("span", {}, field.label), select);
}

/** 0 to 1, or `least` to `most`. */
export function slideField(field: Common & { value: number; least?: number; most?: number; change(value: number): void; input?(value: number): void }): HTMLElement {
  const shown = h("output", {}, field.value.toFixed(2));
  const input = h("input", {
    "data-key": field.key, type: "range", min: field.least ?? 0, max: field.most ?? 1, step: 0.01, value: field.value,
    oninput: () => {
      shown.textContent = input.valueAsNumber.toFixed(2);
      field.input?.(input.valueAsNumber);
    },
    onchange: () => field.change(input.valueAsNumber),
  });
  return h("label.field", {}, h("span", {}, field.label), h("span.slide", {}, input, shown));
}

export function colourField(field: Common & { value: string; change(value: string): void; input?(value: string): void }): HTMLElement {
  const input = h("input", {
    "data-key": field.key, type: "color", value: field.value.slice(0, 7),
    oninput: () => field.input?.(input.value),
    onchange: () => field.change(input.value + field.value.slice(7)),
  });
  return h("label.field.colour", {}, h("span", {}, field.label), input);
}

export function checkField(field: Common & { value: boolean; change(value: boolean): void }): HTMLElement {
  const input = h("input", { "data-key": field.key, type: "checkbox", checked: field.value, onchange: () => field.change(input.checked) });
  return h("label.field.check", {}, h("span", {}, field.label), input);
}

/** A fact that cannot be changed here. */
export function fact(label: string, value: Child): HTMLElement {
  return h("div.field.fact", {}, h("span", {}, label), h("b", {}, value));
}

export function button(label: string, run: (event: MouseEvent) => void, options: { icon?: string; kind?: "main" | "small"; disabled?: boolean; key?: string; title?: string } = {}): HTMLButtonElement {
  return h(`button.${options.kind ?? "small"}`, { type: "button", onclick: run, disabled: options.disabled, "data-key": options.key, title: options.title },
    options.icon ? icon(options.icon) : null, label);
}

export const buttons = (...all: Child[]): HTMLElement => h("div.buttons", {}, ...all);

/** A path with a button for the system's dialog. */
export function pathField(field: Common & { value?: string; pick(): Promise<string | null>; change(value: string | null): void }): HTMLElement {
  const input = h("input", {
    "data-key": field.key, type: "text", spellcheck: "false", value: field.value ?? "", placeholder: field.absent,
    onchange: () => field.change(input.value.trim() || null),
  });
  const pick = async () => {
    const path = await field.pick();
    if (path) {
      input.value = path;
      field.change(path);
    }
  };
  return h("div.field.path", {}, h("label", {}, h("span", {}, field.label), input),
    button(t("choose"), () => void pick(), { icon: "folder-open" }));
}
