import { native } from "../bridge.js";
import { button } from "../fields.js";
import { language, t } from "../i18n.js";

/** The lessons on the web, in the language of the Studio, in the user's browser. */
export function openTutorials(): void {
  void native("open_tutorials", { language: language() }).catch(() => {}); // a browser with this page has no such command
}

/** Our Discord and website, to stand beside the way to the tutorials; the window knows the addresses. */
export const communityButtons = (): HTMLButtonElement[] =>
  (["discord", "website"] as const).map((place) =>
    button(t(place), () => void native("open_community", { place }).catch(() => {}), { icon: "external-link", key: place }));
