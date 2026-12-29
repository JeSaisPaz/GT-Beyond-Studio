// Every visible text is a key of a texts/<lang>.json: the shell's in src/texts, an area's in its own folder.
// test/texts.test.mjs checks that each language has every key.

export const LANGUAGES = { en: "English", es: "Español", fr: "Français", zh: "中文" } as const;
export type Lang = keyof typeof LANGUAGES;

let lang: Lang = "en";
let table: Record<string, string> = {};

export const language = (): Lang => lang;

export function systemLanguage(): Lang {
  const known = navigator.languages.map((name) => name.slice(0, 2).toLowerCase()).find((name) => name in LANGUAGES);
  return (known as Lang | undefined) ?? "en";
}

/** Loads the texts of `next` from every folder in `folders`; English stands in for what is missing. */
export async function setLanguage(next: Lang, folders: string[]): Promise<void> {
  const load = async (folder: string, code: Lang) =>
    (await (await fetch(`/${folder}/${code}.json`)).json()) as Record<string, string>;
  const all = await Promise.all([...new Set<Lang>(["en", next])].flatMap((code) => folders.map((folder) => load(folder, code))));
  table = Object.assign({}, ...all) as Record<string, string>;
  lang = next;
  document.documentElement.lang = next;
}

/** The text of `key` with `{name}` replaced from `values`. */
export function t(key: string, values: Record<string, string | number> = {}): string {
  return (table[key] ?? key).replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole));
}

/** Whether there is a text for `key`. */
export const has = (key: string): boolean => key in table;

/** What a problem says, once: English as the Studio wrote it, else the text of this language, with the Studio's words behind it
 * where they name a file or a value. */
export function problemText(p: { code: string; message: string; file?: string; key?: string }): string {
  if (lang === "en" || !has(`problem.${p.code}`)) return p.message;
  // A text may name the versions the Studio's words hold, in their order: {0}, {1}.
  const versions = Object.fromEntries((p.message.match(/\d+\.\d+\.\d+/g) ?? []).entries());
  return t(`problem.${p.code}`, versions) + (p.file || p.key ? ` ${p.message}` : "");
}

/** A number as people of this language write it, with at most `digits` after the point. */
export const number = (value: number, digits = 0): string =>
  new Intl.NumberFormat(lang, { maximumFractionDigits: digits }).format(value);
