import { native } from "../bridge.js";
import { language } from "../i18n.js";

/** The lessons on the web, in the language of the Studio, in the user's browser. */
export function openTutorials(): void {
  void native("open_tutorials", { language: language() }).catch(() => {}); // a browser with this page has no such command
}
