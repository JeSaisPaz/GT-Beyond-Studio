// A document for the parts of the window, and the English texts of the areas named.
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { Window } from "happy-dom";

// The sources import each other as the compiled page does, by `.js`.
register(`data:text/javascript,export async function resolve(name, context, next) {
  if (name.startsWith(".") && name.endsWith(".js")) {
    try { return await next(name.slice(0, -3) + ".ts", context); } catch {}
  }
  return next(name, context);
}`);

const src = new URL("../src/", import.meta.url);

export async function page(...areas) {
  const window = new Window();
  for (const name of ["document", "HTMLElement", "HTMLInputElement", "HTMLTextAreaElement", "Event", "KeyboardEvent", "CSS"]) globalThis[name] = window[name];
  globalThis.window = window;
  globalThis.fetch = async (path) => ({ json: async () => JSON.parse(readFileSync(new URL(`.${path}`, src), "utf8")) });
  const { setLanguage, t } = await import("../src/i18n.ts");
  await setLanguage("en", ["texts", ...areas.map((area) => `areas/${area}/texts`)]);
  return { window, t };
}

export const settle = (time = 0) => new Promise((done) => setTimeout(done, time));
export const reply = (value) => ({ ok: true, value, problems: [] });
export const refused = (code) => ({ ok: false, value: null, problems: [{ code, message: code }] });
