// A new version of the Studio: said once at the start, installed with one click, never by itself.

import { native, onNative } from "../bridge.js";
import { h, icon } from "../dom.js";
import { button } from "../fields.js";
import { t } from "../i18n.js";

/** Looks for a new version and lays the notice over the page's lower edge. Nothing in a browser or a developer's build. */
export async function lookForUpdate(mayLeave: () => Promise<boolean>): Promise<void> {
  const found = await native<{ version: string; notes: string } | null>("update_look").catch(() => null);
  if (!found) return;
  const said = h("span", { title: found.notes }, t("update.there", { version: found.version }));
  const now = button(t("update.now"), () => void install(), { kind: "main", icon: "download" });
  const later = button(t("update.later"), () => notice.remove());
  const notice = h("aside.update", { role: "status" }, icon("download"), said, later, now);
  document.body.parentElement!.append(notice);

  async function install(): Promise<void> {
    if (!(await mayLeave())) return;
    // The Studio starts again at the end, so nothing new may be typed meanwhile; the notice is outside the body.
    document.body.inert = true;
    now.disabled = later.disabled = true;
    said.textContent = t("update.loading", { percent: 0 });
    void onNative<{ done: number; total: number | null }>("update-progress", ({ done, total }) => {
      if (total) said.textContent = t("update.loading", { percent: Math.floor((done / total) * 100) });
    });
    try {
      // The Studio starts again by itself when it is done.
      await native("update_install");
    } catch (error) {
      const { message } = error as { message?: string };
      said.textContent = t("update.failed", { why: message ?? String(error) });
      now.disabled = later.disabled = false;
      document.body.inert = false;
    }
  }
}
