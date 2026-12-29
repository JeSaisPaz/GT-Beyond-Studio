// Pictures: the mod's own pictures and the game's pictures that a mod may replace.
// Selections: `mine/<name>`, `game/<key>`.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import type { Reply } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, chooseField, fact, group, textField } from "../../fields.js";
import { number, problemText, t } from "../../i18n.js";
import { ThumbGrid, type GridItem } from "./grid.js";

interface MediaTarget {
  kind: string;
  name?: string;
  key?: string;
}

interface PictureOptions {
  width: number;
  height: number;
  replacement: boolean;
  fit: "crop" | "contain";
}

interface MediaDetail {
  kind: string;
  options?: PictureOptions;
  source_width?: number;
  source_height?: number;
}

interface MediaEntry {
  target: MediaTarget;
  generated: string;
  original?: string | null;
  settings?: string | null;
  detail: MediaDetail;
}

interface MediaProblem {
  code?: string;
  message: string;
  file?: string | null;
}

interface MediaList {
  entries: MediaEntry[];
  damaged?: MediaProblem[];
}

interface GamePicture {
  key: string;
  name: string;
  palette_key: string | null;
  width: number;
  height: number;
  replaced: boolean;
}

/** A picture at the place that was clicked in the game (`find_picture`), the topmost first. */
interface Found {
  /** What a replacement is called; without it no mod can replace the picture, and `why` says so. */
  name?: string;
  why?: "text" | "made" | "mod" | "mod_car";
  key: string;
  palette?: string;
  /** Of a mod's own picture: `<mod>/pictures/<name>.png`. */
  file?: string;
}

interface Selection {
  section: "mine" | "game" | null;
  id: string;
}

const IMAGE_TYPES = ["png", "jpg", "jpeg", "tga", "svg"];
const SHAPES = [
  { value: "auto", width: 0, height: 0 },
  { value: "480x272", width: 480, height: 272 },
  { value: "240x136", width: 240, height: 136 },
  { value: "120x68", width: 120, height: 68 },
  { value: "60x34", width: 60, height: 34 },
];

/** What the tree reads without an open window. */
const overview = { mine: 0, names: [] as string[], game: 0, replaced: [] as string[], gameWrong: false };
/** Files let go over the window while the area shows. */
let dropped: ((app: App, paths: string[]) => void) | null = null;

function read(id: string | null): Selection | null {
  if (!id) return null;
  if (id === "mine" || id === "game") return { section: id, id: "" };
  if (id.startsWith("mine/")) return { section: "mine", id: id.slice(5) };
  if (id.startsWith("game/")) return { section: "game", id: id.slice(5) };
  return null;
}

function tree(app: App): TreeNode[] {
  void app;
  return [{
    id: "pictures", label: t("pictures.title"), icon: "image",
    children: [
      {
        id: "mine", label: t("pictures.mine"), icon: "image", note: String(overview.mine), closed: true,
        children: overview.names.map((name) => ({ id: `mine/${name}`, label: name, icon: "file" })),
      },
      {
        id: "game", label: t("pictures.game"), icon: "grid-3x3", note: overview.game > 0 ? String(overview.game) : undefined,
        wrong: overview.gameWrong, closed: true,
        children: overview.replaced.map((key) => ({ id: `game/${key}`, label: key, icon: "file" })),
      },
    ],
  }];
}

/** How often the page looks for new pictures of the running game. */
const FOLLOW_EVERY = 2000;

function bytesText(bytes: number): string {
  if (bytes < 1024) return `${number(bytes)} B`;
  if (bytes < 1024 * 1024) return `${number(bytes / 1024)} KB`;
  return `${number(bytes / (1024 * 1024), 1)} MB`;
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  let revision = "";
  let token = 0;
  let active: "mine" | "game" = "mine";
  let own: MediaEntry[] = [];
  let replacements: MediaEntry[] = [];
  let damaged: MediaProblem[] = [];
  let ownError = "";
  let game: GamePicture[] = [];
  let gameError = "";
  let gameLoaded = false;
  /** Whether the game was seen running; asked while no picture is here. */
  let running = false;
  let starting = false;
  let search = "";
  let searchTimer = 0;
  let gameVersion = 0;
  let wishFit: "crop" | "contain" = "crop";
  let shownKey = "";
  let searchBox: HTMLInputElement;
  let clicked: Found[] = [];
  /** By the key of the game's picture, what the game calls its replacement: the list does not tell. */
  const names = new Map<string, string>();

  const thumbs = new Map<string, Promise<string | null>>();
  const mineDamaged = h("div.damaged");
  const mineEmpty = h("div.empty");
  const gameEmpty = h("div.empty");
  const mineCount = h("em.seg-count");
  const gameCount = h("em.seg-count");
  const mineTab = h("button.seg", { type: "button", role: "tab", "data-section": "mine", onclick: () => app.select("pictures", "mine") },
    icon("image"), h("span", {}, t("pictures.mine")), mineCount);
  const gameTab = h("button.seg", { type: "button", role: "tab", "data-section": "game", onclick: () => app.select("pictures", "game") },
    icon("grid-3x3"), h("span", {}, t("pictures.game")), gameCount);
  const segbar = h("div.segs", { role: "tablist", "aria-label": t("pictures.title") }, mineTab, gameTab);

  const mineGrid = new ThumbGrid(
    () => t("pictures.mine"), (id) => thumb("mine", id),
    (id) => app.select("pictures", id ? `mine/${id}` : null), (id) => void removeOwn(id),
  );
  const gameGrid = new ThumbGrid(
    () => t("pictures.game"), (id) => thumb("game", id),
    (id) => {
      if (id) { active = "game"; app.select("pictures", `game/${id}`); }
      else app.select("pictures", null);
    },
    (id) => void removeGame(id),
  );
  searchBox = h("input", {
    "data-key": "search", type: "search", spellcheck: "false", value: search, placeholder: t("pictures.search"),
    oninput: () => {
      search = searchBox.value;
      window.clearTimeout(searchTimer);
      searchTimer = window.setTimeout(() => void loadGame(), 140);
    },
  });
  const minePane = h("section.pane", {}, mineDamaged, mineGrid.element, mineEmpty);
  const gamePane = h("section.pane", {},
    h("div.pane-bar", {}, h("label.search-box", {}, icon("search"), searchBox)),
    gameGrid.element, gameEmpty);
  const view = h("div.pics", {}, segbar, minePane, gamePane);
  holder.append(view);

  const waiting = new Map<string, {
    kind: "mine" | "game"; side: number; files: string[]; ids: string[]; cacheKeys: string[];
    done: ((url: string | null) => void)[];
  }>();
  let flushing = false;

  function queueBatch(key: string, kind: "mine" | "game", side: number, file: string, cacheKey: string, done: (url: string | null) => void): void {
    let batch = waiting.get(key);
    if (!batch) {
      batch = { kind, side, files: [], ids: [], cacheKeys: [], done: [] };
      waiting.set(key, batch);
    }
    batch.files.push(file);
    batch.ids.push(file);
    batch.cacheKeys.push(cacheKey);
    batch.done.push(done);
    if (flushing) return;
    flushing = true;
    queueMicrotask(async () => {
      while (waiting.size) {
        const all = [...waiting.values()];
        waiting.clear();
        for (const one of all) {
          const reply = one.kind === "mine"
            ? await app.ask<(string | null)[]>("picture_thumbs", { files: one.files, side: one.side }).catch(() => null)
            : await app.ask<(string | null)[]>("game_picture_previews", { keys: one.ids, small: one.side <= 192 }).catch(() => null);
          const values = reply?.ok && Array.isArray(reply.value) ? reply.value : [];
          one.done.forEach((finish, index) => {
            const data = values[index];
            if (typeof data === "string" && data) finish(`data:image/png;base64,${data}`);
            else {
              thumbs.delete(one.cacheKeys[index]!);
              finish(null);
            }
          });
        }
      }
      flushing = false;
    });
  }

  function thumb(kind: "mine" | "game", id: string, side = 192): Promise<string | null> {
    let cacheKey = "";
    let file = id;
    let batchKey = "";
    if (kind === "mine") {
      const entry = own.find((e) => e.target.name === id);
      file = entry?.generated ?? "";
      const meta = app.project.files.find((f) => f.file === file);
      cacheKey = `mine:${file}:${meta?.modified ?? 0}:${meta?.size ?? 0}:${side}`;
      batchKey = `mine:${side}`;
    } else {
      cacheKey = `game:${gameVersion}:${id}:${side}`;
      batchKey = `game:${gameVersion}:${side}`;
    }
    const cached = thumbs.get(cacheKey);
    if (cached) return cached;
    if (!file) return Promise.resolve(null);
    const promise = new Promise<string | null>((resolve) => {
      queueBatch(batchKey, kind, side, file, cacheKey, resolve);
    });
    thumbs.set(cacheKey, promise);
    return promise;
  }

  async function loadGame(): Promise<void> {
    const mine = ++token;
    const reply = await app.ask<GamePicture[]>("game_pictures", { search });
    if (mine !== token) return;
    take(reply);
    draw();
    drawPanel();
    app.refresh();
  }

  function take(reply: Reply<GamePicture[]>): void {
    if (reply.ok && reply.value) {
      game = reply.value;
      gameError = "";
      gameLoaded = true;
    } else {
      game = [];
      gameLoaded = reply.problems[0]?.code === "E_NO_GAME_PICTURES";
      gameError = gameLoaded ? "" : reply.problems[0]?.message ?? t("pictures.gameError");
    }
    overview.game = gameLoaded ? game.length : 0;
    overview.replaced = game.filter((row) => row.replaced).map((row) => row.key);
    overview.gameWrong = !!gameError;
  }

  /** The pictures the running game shows come into the list by themselves, whoever started it. */
  async function follow(): Promise<void> {
    if (active !== "game" || gamePane.offsetParent === null || document.hidden) return;
    const mine = token;
    if (game.length === 0 && !starting) {
      const state = await app.ask<{ running: boolean }>("game_state", { from: Number.MAX_SAFE_INTEGER });
      if (running !== !!state.value?.running) {
        running = !running;
        draw();
      }
    }
    const reply = await app.ask<GamePicture[]>("game_pictures", { search });
    if (mine !== token || !reply.ok || !reply.value) return;
    if (reply.value.length === game.length && reply.value[0]?.key === game[0]?.key) return;
    take(reply);
    draw();
    app.refresh();
  }

  async function startGame(): Promise<void> {
    starting = true;
    draw();
    app.say(t("pictures.starting"));
    running = (await app.run("start_game")) !== null;
    app.say("");
    starting = false;
    draw();
  }

  async function load(force = false): Promise<void> {
    if (!force && revision === app.project.revision) {
      draw();
      return;
    }
    revision = app.project.revision;
    if (force) gameVersion++;
    const mine = ++token;
    const reply = await app.ask<MediaList>("picture_list");
    if (mine !== token) return;
    if (reply.ok && reply.value) {
      ownError = "";
      damaged = reply.value.damaged ?? [];
      own = reply.value.entries.filter((entry) => entry.target.kind === "picture");
      replacements = reply.value.entries.filter((entry) => entry.target.kind === "picture_replacement");
      own.sort((a, b) => (a.target.name ?? "").localeCompare(b.target.name ?? ""));
    } else {
      ownError = reply.problems[0]?.message ?? t("pictures.listError");
      damaged = [];
      own = [];
      replacements = [];
    }
    overview.mine = own.length;
    overview.names = own.map((entry) => entry.target.name ?? "");
    draw();
    drawPanel();
    await loadGame();
  }

  function draw(): void {
    mineTab.setAttribute("aria-current", active === "mine" ? "page" : "false");
    gameTab.setAttribute("aria-current", active === "game" ? "page" : "false");
    mineCount.textContent = ownError ? "" : String(own.length);
    gameCount.textContent = gameLoaded ? String(game.length) : "";
    segbar.classList.toggle("searching", gameLoaded && game.length === 0 && search !== "");
    minePane.hidden = active !== "mine";
    gamePane.hidden = active !== "game";
    fill(mineDamaged, ...damaged.map((problem) => h("p.wrong", {}, problem.file ? `${problem.file}: ${problem.message}` : problem.message)));
    mineDamaged.hidden = damaged.length === 0;

    const missingOwn = (entry: MediaEntry) => !app.project.files.some((f) => f.file === entry.generated);
    const mineItems: GridItem[] = own.map((entry) => {
      const name = entry.target.name ?? "";
      const detail = entry.detail.kind === "picture" ? entry.detail : null;
      const options = detail?.options;
      const sub = options ? `${options.width} × ${options.height}` : t("pictures.fromElsewhere");
      return { id: name, title: name, sub, missing: missingOwn(entry) };
    });
    const sel = read(app.selected("pictures"));
    const selectedOwn = sel?.section === "mine" ? sel.id : "";
    if (ownError) {
      mineGrid.element.hidden = true;
      mineEmpty.hidden = false;
      fill(mineEmpty, h("p.wrong", {}, ownError), buttons(button(t("pictures.reload"), () => void reloadLook(), { kind: "main", icon: "refresh-cw" })));
    } else if (own.length === 0) {
      mineGrid.element.hidden = true;
      mineEmpty.hidden = false;
      fill(mineEmpty,
        h("p", {}, t("pictures.none")),
        button(t("pictures.add"), () => void addOwn(), { kind: "main", icon: "plus" }),
        h("p.note", {}, t("pictures.dropHere")));
    } else {
      mineEmpty.hidden = true;
      mineGrid.element.hidden = false;
      mineGrid.set(mineItems, selectedOwn);
    }

    const gameItems: GridItem[] = game.map((row) => ({
      id: row.key, title: row.key, sub: `${row.width} × ${row.height}`,
      badge: row.replaced ? t("pictures.replaced") : undefined,
    }));
    const selectedGame = sel?.section === "game" ? sel.id : "";
    if (gameError) {
      gameGrid.element.hidden = true;
      gameEmpty.hidden = false;
      fill(gameEmpty,
        h("p.wrong", {}, gameError),
        button(t("pictures.reload"), () => void reloadLook(), { kind: "main", icon: "refresh-cw" }));
    } else if (!gameLoaded) {
      gameGrid.element.hidden = true;
      gameEmpty.hidden = false;
      fill(gameEmpty, h("p.note", {}, t("pictures.loadingGame")));
    } else if (game.length === 0) {
      gameGrid.element.hidden = true;
      gameEmpty.hidden = false;
      if (search) {
        fill(gameEmpty,
          h("p", {}, t("pictures.noMatch", { search })),
          button(t("pictures.clearSearch"), () => {
            search = "";
            searchBox.value = "";
            void loadGame();
          }, { kind: "main", icon: "x" }));
      } else {
        fill(gameEmpty,
          h("p", {}, t(running ? "pictures.gameWait" : "pictures.gameNone")),
          !running && button(t("pictures.start"), () => void startGame(), { kind: "main", icon: "play", disabled: starting }));
      }
    } else {
      gameEmpty.hidden = true;
      gameGrid.element.hidden = false;
      gameGrid.set(gameItems, selectedGame);
    }
  }

  function drawPanel(): void {
    const sel = read(app.selected("pictures"));
    if (!sel || !sel.id) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("pictures.choose"))));
      return;
    }
    if (sel.section === "mine") return drawOwnPanel(sel.id);
    return drawGamePanel(sel.id);
  }

  function previewInto(box: HTMLElement, url: Promise<string | null>, alt: string): void {
    const image = h("img", { alt, draggable: "false" });
    box.replaceChildren(image);
    void url.then((source) => {
      if (source && box.isConnected) {
        image.src = source;
        image.classList.add("on");
      } else if (box.isConnected) {
        box.replaceChildren(h("span.wrong", {}, icon("triangle-alert"), " ", t("pictures.cannotShow")));
      }
    }).catch(() => {
      if (box.isConnected) box.replaceChildren(h("span.wrong", {}, icon("triangle-alert"), " ", t("pictures.cannotShow")));
    });
  }

  function drawOwnPanel(name: string): void {
    const entry = own.find((e) => e.target.name === name);
    if (!entry) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("pictures.notFound"))));
      return;
    }
    const meta = app.project.files.find((f) => f.file === entry.generated);
    const detail = entry.detail.kind === "picture" ? entry.detail : null;
    const options = detail?.options;
    const hasOriginal = !!entry.original && !!entry.settings;
    const stage = h("div.stage", { "aria-label": name });
    if (!meta) {
      stage.append(h("div.missing-box", {}, icon("triangle-alert"), h("span", {}, t("pictures.missingFile"))));
    } else {
      previewInto(stage, thumb("mine", name, 512), name);
    }
    const rows = [
      h("div.stage-wrap", {}, stage),
      group(t("pictures.picture"),
        textField({ key: "name", label: t("pictures.name"), value: name, change: (value) => void renameOwn(name, value) }),
        options ? fact(t("pictures.size"), `${options.width} × ${options.height}`) : null,
        detail && options ? fact(t("pictures.original"), `${detail.source_width} × ${detail.source_height}`) : null,
        fact(t("pictures.fileSize"), meta ? bytesText(meta.size) : t("pictures.missingFile")),
        h("p.note.small", {}, t("pictures.clickToOpen"))),
    ];
    if (options && hasOriginal) {
      const shapeValue = SHAPES.find((shape) => shape.width !== 0 && shape.width === options.width && shape.height === options.height)?.value ?? "auto";
      const fitShape = (shape: typeof shapeValue, fit: "crop" | "contain") => {
        const chosen = SHAPES.find((s) => s.value === shape)!;
        void app.run("picture_fit", { name, width: chosen.width, height: chosen.height, fit });
      };
      rows.push(group(t("pictures.fit"),
        chooseField({
          key: "fit.shape", label: t("pictures.shape"), value: shapeValue,
          choices: SHAPES.map((shape) => [shape.value, t(`pictures.shape.${shape.value}`)] as [string, string]),
          change: (value) => fitShape(value, options.fit),
        }),
        chooseField({
          key: "fit.mode", label: t("pictures.mode"), value: options.fit,
          choices: [["crop", t("pictures.fit.crop")], ["contain", t("pictures.fit.contain")]],
          change: (value) => fitShape(shapeValue, value as "crop" | "contain"),
        }),
        h("p.note", {}, t("pictures.fitNote"))));
    } else {
      rows.push(h("div.group", {}, h("p.note", {}, t("pictures.noOriginal"))));
    }
    rows.push(group(t("pictures.actions"),
      buttons(button(t("pictures.remove"), () => void removeOwn(name), { icon: "trash-2" }))));
    fill(panel, ...rows);
  }

  function replacementOf(row: GamePicture): { key: string; generated: string; entry?: MediaEntry } | null {
    const anySize = row.palette_key?.replace(/-\d+x\d+$/, "");
    const candidates = [names.get(row.key), row.palette_key, anySize, row.key].filter((key): key is string => !!key);
    for (const key of candidates) {
      const entry = replacements.find((e) => e.target.key === key);
      if (entry) return { key, generated: entry.generated, entry };
    }
    for (const key of candidates) {
      const file = `pictures/replace/${key}.png`;
      if (app.project.files.some((f) => f.file === file)) return { key, generated: file };
    }
    return null;
  }

  /** The name under which this picture is replaced. */
  function nameFor(row: GamePicture): string {
    return replacementOf(row)?.key ?? names.get(row.key) ?? row.palette_key ?? row.key;
  }

  function drawGamePanel(key: string): void {
    const row = game.find((one) => one.key === key);
    if (!row) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("pictures.notFound")), gameError ? h("p.wrong", {}, gameError) : null));
      return;
    }
    if (shownKey !== key) {
      shownKey = key;
      wishFit = "crop";
    }
    const replaced = replacementOf(row);
    const entry = replaced?.entry;
    const options = entry?.detail.kind === "picture" ? entry.detail.options : null;
    const fit = options?.fit ?? wishFit;
    const ratio = `${row.width} / ${row.height}`;
    const oldBox = h("figure.picture-pair", { style: `aspect-ratio: ${ratio}` }, h("figcaption", {}, t("pictures.inTheGame")));
    const newBox = h("figure.picture-pair", { style: `aspect-ratio: ${ratio}` }, h("figcaption", {}, t("pictures.yourPicture")));
    const oldImage = h("img", { alt: t("pictures.inTheGame"), draggable: "false" });
    oldBox.append(oldImage);
    void thumb("game", row.key, 1024).then((url) => {
      if (!oldBox.isConnected) return;
      if (url) { oldImage.src = url; oldImage.classList.add("on"); }
      else oldBox.append(h("span.wrong", {}, icon("triangle-alert"), " ", t("pictures.cannotShow")));
    }).catch(() => { if (oldBox.isConnected) oldBox.append(h("span.wrong", {}, icon("triangle-alert"), " ", t("pictures.cannotShow"))); });
    if (replaced) {
      previewInto(newBox, thumbFinal(replaced.generated), row.key);
    } else {
      const drop = h("div.drop-zone", {}, icon("image"), h("span", {}, t("pictures.noReplacement")));
      newBox.append(drop);
    }
    const rows = [
      h("div.pair-shots", {}, oldBox, newBox),
      group(t("pictures.gamePicture"),
        fact(t("pictures.size"), `${row.width} × ${row.height}`),
        fact(t("pictures.replaced"), replaced ? t("pictures.yes") : t("pictures.no")),
        h("p.note.small.selectable", {}, `${t("pictures.gameName")}: ${nameFor(row)}`)),
      foundGroup(`game/${row.key}`),
      group(t("pictures.fit"),
        replaced && !(entry?.original && entry?.settings)
          ? h("p.note", {}, t("pictures.noOriginal"))
          : chooseField({
              key: "fit.mode", label: t("pictures.mode"), value: fit,
              choices: [["crop", t("pictures.fit.crop")], ["contain", t("pictures.fit.contain")]],
              change: (value) => {
                const mode = value as "crop" | "contain";
                if (replaced?.entry && entry?.original && entry?.settings) { void app.run("game_picture_fit", { key: replaced.key, fit: mode }); }
                else { wishFit = mode; drawPanel(); }
              },
            }),
        replaced && !(entry?.original && entry?.settings) ? null
          : h("p.note", {}, replaced?.entry ? t("pictures.fitNote") : t("pictures.fitBefore"))),
      group(t("pictures.actions"),
        buttons(
          button(replaced ? t("pictures.replaceAnother") : t("pictures.replaceChoose"), () => void replaceGame(row), {
            kind: "main", icon: "upload", disabled: !replaced && !row.key,
          }),
          replaced ? button(t("pictures.removeReplacement"), () => void removeGame(replaced.key), { icon: "trash-2" }) : null)),
    ];
    fill(panel, ...rows);
  }

  /** The finished replacement PNG in the mod, as a data URL. */
  async function thumbFinal(file: string): Promise<string | null> {
    const meta = app.project.files.find((f) => f.file === file);
    const key = `final:${file}:${meta?.modified ?? 0}:${meta?.size ?? 0}`;
    let pending = thumbs.get(key);
    if (!pending) {
      const png = await app.ask<{ data: string }>("picture_thumb", { file, side: 512 }).catch(() => null);
      pending = Promise.resolve(png?.ok && png.value ? `data:image/png;base64,${png.value.data}` : null);
      thumbs.set(key, pending);
    }
    return pending;
  }

  async function renameOwn(name: string, value: string | null): Promise<void> {
    if (!value || value === name) return;
    if (await app.run("picture_rename", { name, to: value })) app.select("pictures", `mine/${value}`);
  }

  async function removeOwn(name: string): Promise<void> {
    if (!(await app.run("picture_remove", { name }))) return;
    if (read(app.selected("pictures"))?.id === name) app.select("pictures", "mine");
  }

  async function removeGame(key: string): Promise<void> {
    if (!(await app.run("game_picture_remove", { key }))) return;
    app.select("pictures", "game");
  }

  async function addOwn(source?: string): Promise<void> {
    const file = source ?? await app.choose({ kind: "file", title: t("pictures.add"), types: IMAGE_TYPES });
    if (!file) return;
    const said = await app.run<{ name: string }>("picture_add", { source: file, fit: "contain" });
    if (said?.name) {
      active = "mine";
      app.select("pictures", `mine/${said.name}`);
    }
  }

  async function replaceGame(row: GamePicture, source?: string): Promise<void> {
    const file = source ?? await app.choose({ kind: "file", title: t("pictures.replaceChoose"), types: IMAGE_TYPES });
    if (!file) return;
    const key = nameFor(row);
    const fit = replacementOf(row)?.entry?.detail.options?.fit ?? wishFit;
    await app.run("game_picture_replace", { key, source: file, fit });
  }

  async function reloadLook(): Promise<void> {
    thumbs.clear();
    await load(true);
    draw();
  }

  /** What a found picture is here: `game/<key>` or `mine/<name>`; null when there is nothing to choose. */
  function rowOf(found: Found): string | null {
    const mine = /\/pictures\/(.+)\.png$/.exec(found.file ?? "")?.[1];
    if (mine) return own.some((entry) => entry.target.name === mine) ? `mine/${mine}` : null;
    if (!found.name) return null;
    // Under its own name a picture is only itself; a palette's name is of all that share it.
    const shared = found.name !== found.key && !!found.palette;
    const row = game.find((one) => one.key === found.key) ?? game.find((one) => shared && one.palette_key === found.palette);
    return row ? `game/${row.key}` : null;
  }

  function foundText(found: Found): string {
    if (found.name) return found.name;
    if (found.file && rowOf(found)) return found.file;
    return t(["text", "mod", "mod_car"].includes(found.why ?? "") ? `pictures.found.${found.why}` : "pictures.found.made");
  }

  /** Has the running game wait for a click and chooses the topmost picture there that a mod can replace. */
  async function findInGame(): Promise<void> {
    const dialog = h("dialog.picture-pick");
    const said = h("p", { role: "status" });
    const again = button(t("pictures.findAgain"), () => void look(), { kind: "main", icon: "crosshair" });
    let waits = false;
    const tell = (text: string, waiting = false) => {
      said.textContent = text;
      again.hidden = waiting;
    };
    const look = async (): Promise<void> => {
      tell(t("pictures.findNote"), true);
      waits = true;
      const reply = await app.ask<Found[]>("find_picture", { seconds: 600 });
      waits = false;
      if (!dialog.open) return;
      if (!reply.ok || !reply.value) {
        const problem = reply.problems[0];
        return tell(problem?.code === "E_NO_GAME_RUNS" ? t("pictures.notRunning") : problem ? problemText(problem) : t("pictures.findFailed"));
      }
      const found = reply.value;
      const wanted = found.find((one) => one.name || rowOf(one));
      if (!wanted) return tell(found[0] ? foundText(found[0]) : t("pictures.findNone"));
      // The game writes a picture into the list once it has stood still for a moment.
      for (let n = 0; n < 6 && !rowOf(wanted); n++) {
        if (n > 0) await new Promise((done) => window.setTimeout(done, 500));
        search = searchBox.value = "";
        token++;
        take(await app.ask<GamePicture[]>("game_pictures", { search }));
      }
      const id = rowOf(wanted);
      if (!dialog.open) return;
      if (!id) {
        draw();
        return tell(t("pictures.findNotListed", { name: foundText(wanted) }));
      }
      clicked = found;
      for (const one of found) {
        const row = rowOf(one);
        if (one.name && row) names.set(row.slice(5), one.name);
      }
      dialog.close();
      app.select("pictures", id);
      app.say(t("pictures.found", { name: foundText(wanted) }));
      update();
    };
    fill(dialog, h("h2", {}, icon("crosshair"), t("pictures.find")), said, buttons(again, button(t("cancel"), () => dialog.close())));
    dialog.addEventListener("close", () => {
      if (waits) void app.ask("find_picture_stop");
      dialog.remove();
    }, { once: true });
    document.body.append(dialog);
    dialog.showModal();
    await look();
  }

  /** The others at the place that was clicked, to choose one of them instead. */
  function foundGroup(id: string): HTMLElement | null {
    if (clicked.length < 2 || !clicked.some((one) => rowOf(one) === id)) return null;
    return group(t("pictures.foundThere"), ...clicked.map((one) => {
      const row = rowOf(one);
      const image = h("img", { alt: "", draggable: "false" });
      if (row) void thumb(row.startsWith("mine/") ? "mine" : "game", row.slice(5), 96).then((url) => { if (url) { image.src = url; image.classList.add("on"); } });
      return h("button.found-row", {
        type: "button", disabled: !row, "aria-current": row === id ? "true" : "false", onclick: () => app.select("pictures", row),
      }, h("span.found-thumb", {}, row ? image : icon("triangle-alert")), h("span", {}, foundText(one)));
    }));
  }

  dropped = (owner, paths) => {
    const images = paths.filter((path) => IMAGE_TYPES.some((type) => path.toLowerCase().endsWith(`.${type}`)));
    if (!images.length) return;
    const sel = read(owner.selected("pictures"));
    if (sel?.section === "game" && sel.id) {
      const row = game.find((one) => one.key === sel.id);
      const key = row ? nameFor(row) : sel.id;
      const mode = (row ? replacementOf(row)?.entry?.detail.options?.fit : undefined) ?? (row ? wishFit : "crop");
      void owner.run("game_picture_replace", { key, source: images[0], fit: mode });
      return;
    }
    void (async () => {
      let last = "";
      for (const source of images) {
        const said = await owner.run<{ name: string }>("picture_add", { source, fit: "contain" });
        if (said?.name) last = said.name;
      }
      if (last) {
        active = "mine";
        owner.select("pictures", `mine/${last}`);
      }
    })();
  };

  function update(): void {
    const sel = read(app.selected("pictures"));
    if (sel?.section) active = sel.section;
    void load();
    draw();
    drawPanel();
  }

  const following = window.setInterval(() => void follow(), FOLLOW_EVERY);

  return {
    update,
    tools(): Tool[] {
      return [
        { id: "add", icon: "plus", label: t("pictures.add"), run: () => void addOwn() },
        { id: "find", icon: "crosshair", label: t("pictures.find"), apart: true, run: () => void findInGame() },
        { id: "reload", icon: "refresh-cw", label: t("pictures.reload"), run: () => void reloadLook() },
      ];
    },
    close() {
      window.clearInterval(following);
      window.clearTimeout(searchTimer);
      mineGrid.close();
      gameGrid.close();
      overview.mine = 0;
      overview.names = [];
      overview.game = 0;
      overview.replaced = [];
      overview.gameWrong = false;
      dropped = null;
    },
  };
}

async function look(app: App): Promise<void> {
  const [mine, game] = await Promise.all([
    app.ask<MediaList>("picture_list"),
    app.ask<GamePicture[]>("game_pictures"),
  ]);
  overview.names = (mine.value?.entries ?? []).filter((entry) => entry.target.kind === "picture").map((entry) => entry.target.name ?? "").sort();
  overview.mine = overview.names.length;
  overview.game = game.value?.length ?? 0;
  overview.replaced = (game.value ?? []).filter((one) => one.replaced).map((one) => one.key);
}

export const pictures: Area = {
  id: "pictures",
  icon: "image",
  tree,
  look,
  open,
  drop(app, paths) {
    dropped?.(app, paths);
  },
};
