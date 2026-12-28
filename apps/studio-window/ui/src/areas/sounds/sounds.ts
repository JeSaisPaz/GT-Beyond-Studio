// Sounds: the mod's own sounds and the game's menu sounds and music that it may replace.
// Selections: `own/<name>`, `game/<name>`.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, checkField, chooseField, fact, group, textField } from "../../fields.js";
import { number, t } from "../../i18n.js";

interface MediaTarget {
  kind: string;
  name?: string;
  key?: string;
}

interface SoundOptions {
  trim: boolean;
  normalize: boolean;
  looped: boolean;
  start?: number | null;
  end?: number | null;
  format: "auto" | "ogg" | "wav";
}

interface MediaDetail {
  kind: string;
  options?: SoundOptions;
  frames?: number;
  sample_rate?: number;
  channels?: number;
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

interface GameSound {
  name: string;
  group: string;
  track: number | null;
  effect: boolean;
  replaced: boolean;
}

interface Wave {
  frames: number;
  sample_rate: number;
  channels: number;
  peak: number;
  peaks: number[];
}

interface Selection {
  section: "own" | "game" | null;
  id: string;
}

const SOUND_TYPES = ["wav", "ogg", "flac", "mp3"];

const overview = { own: 0, names: [] as string[], game: 0, replaced: [] as string[] };
/** Files let go over the window while the area shows. */
let dropped: ((app: App, paths: string[]) => void) | null = null;

function read(id: string | null): Selection | null {
  if (!id) return null;
  if (id === "own" || id === "game") return { section: id, id: "" };
  if (id.startsWith("own/")) return { section: "own", id: id.slice(4) };
  if (id.startsWith("game/")) return { section: "game", id: id.slice(5) };
  return null;
}

function gameLabel(sound: GameSound): string {
  if (sound.effect) return t(`sounds.effect.${sound.name}`);
  if (sound.group.startsWith("event_")) return t("sounds.group.event", { n: Number(sound.group.slice(6)) + 1 });
  if (/^finish_[1-6]$/.test(sound.group)) return t("sounds.group.finish", { n: Number(sound.group.slice(7)) });
  const base = t(`sounds.group.${sound.group}`);
  return (sound.group === "racing" || sound.group === "start") && sound.track !== null ? `${base} ${sound.track + 1}` : base;
}

function tree(app: App): TreeNode[] {
  void app;
  return [{
    id: "sounds", label: t("sounds.title"), icon: "music",
    children: [
      {
        id: "own", label: t("sounds.mine"), icon: "file", note: String(overview.own), closed: true,
        children: overview.names.map((name) => ({ id: `own/${name}`, label: name, icon: "file" })),
      },
      {
        id: "game", label: t("sounds.game"), icon: "music",
        note: overview.game > 0 && overview.replaced.length > 0 ? `${overview.replaced.length} / ${overview.game}` : (overview.game > 0 ? String(overview.game) : undefined),
        closed: true,
        children: overview.replaced.map((name) => ({ id: `game/${name}`, label: name, icon: "file" })),
      },
    ],
  }];
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  let revision = "";
  let token = 0;
  let own: MediaEntry[] = [];
  let replacements: MediaEntry[] = [];
  let damaged: MediaProblem[] = [];
  let gameSounds: GameSound[] = [];
  let ownError = "";
  let gameError = "";
  let loaded = false;
  let gameSearch = "";
  let playing = "";
  let audio: HTMLAudioElement | null = null;
  let audioUrl = "";
  let panelError = "";
  let lastSelection = "";
  let waveObserver: ResizeObserver | null = null;

  const waves = new Map<string, Promise<{ wave?: Wave; error?: string }>>();

  const ownCount = h("em");
  const gameCount = h("em");
  const ownList = h("div.slist", { role: "listbox", "aria-label": t("sounds.mine") });
  const gameList = h("div.slist", { role: "listbox", "aria-label": t("sounds.game") });
  const ownDamaged = h("div.damaged");
  const ownEmpty = h("div.empty");
  const gameEmpty = h("div.empty");
  const searchBox = h("input", {
    "data-key": "gameSearch", type: "search", spellcheck: "false", value: gameSearch, placeholder: t("sounds.search"),
    oninput: () => {
      gameSearch = searchBox.value;
      drawLists();
    },
  });
  const ownSection = h("section.sblock", {},
    h("header", {}, h("h2", {}, t("sounds.mine")), ownCount), ownDamaged, ownList, ownEmpty);
  const gameSection = h("section.sblock", {},
    h("header", {}, h("h2", {}, t("sounds.game")), gameCount,
      h("label.search-box", {}, icon("search"), searchBox)),
    gameList, gameEmpty);
  holder.append(h("div.sounds", {}, ownSection, gameSection));

  function entryFor(kind: "own" | "game", name: string): MediaEntry | undefined {
    return kind === "own"
      ? own.find((entry) => entry.target.name === name)
      : replacements.find((entry) => entry.target.name === name);
  }

  function soundOptions(kind: "own" | "game", name: string): SoundOptions | undefined {
    const detail = entryFor(kind, name)?.detail;
    return detail?.kind === "sound" ? detail.options : undefined;
  }

  function stopAudio(): void {
    const was = playing;
    if (audio) {
      audio.pause();
      audio.onended = null;
      audio = null;
    }
    if (audioUrl) {
      URL.revokeObjectURL(audioUrl);
      audioUrl = "";
    }
    playing = "";
    if (was) drawLists();
  }

  async function togglePlay(kind: "own" | "game", name: string): Promise<void> {
    const id = `${kind}/${name}`;
    if (playing === id) { stopAudio(); return; }
    stopAudio();
    panelError = "";
    const entry = entryFor(kind, name);
    if (!entry || !app.project.files.some((file) => file.file === entry.generated)) {
      panelError = t("sounds.missingFile");
      drawPanel();
      return;
    }
    playing = id;
    drawLists();
    try {
      const bytes = await app.bytes(entry.generated);
      const type = entry.generated.endsWith(".wav") ? "audio/wav" : "audio/ogg";
      audioUrl = URL.createObjectURL(new Blob([bytes], { type }));
      const player = new Audio(audioUrl);
      player.loop = !!soundOptions(kind, name)?.looped;
      audio = player;
      player.onended = () => { if (audio === player) stopAudio(); };
      await player.play();
    } catch (error) {
      stopAudio();
      panelError = `${t("sounds.cannotPlay")} ${String(error)}`;
      drawPanel();
    }
  }

  async function load(force = false): Promise<void> {
    if (!force && revision === app.project.revision) { draw(); drawPanel(); return; }
    revision = app.project.revision;
    if (force) waves.clear();
    const mine = ++token;
    const [listReply, gameReply] = await Promise.all([
      app.ask<MediaList>("sound_list"),
      app.ask<GameSound[]>("sound_game_list"),
    ]);
    if (mine !== token) return;
    if (listReply.ok && listReply.value) {
      ownError = "";
      damaged = listReply.value.damaged ?? [];
      own = listReply.value.entries.filter((entry) => entry.target.kind === "sound");
      replacements = listReply.value.entries.filter((entry) => entry.target.kind === "sound_replacement");
      own.sort((a, b) => (a.target.name ?? "").localeCompare(b.target.name ?? ""));
    } else {
      ownError = listReply.problems[0]?.message ?? t("sounds.listError");
      damaged = [];
      own = [];
      replacements = [];
    }
    if (gameReply.ok && gameReply.value) {
      gameError = "";
      gameSounds = gameReply.value;
    } else {
      gameError = gameReply.problems[0]?.message ?? t("sounds.gameError");
      gameSounds = [];
    }
    loaded = true;
    overview.own = own.length;
    overview.names = own.map((entry) => entry.target.name ?? "");
    overview.game = gameSounds.length;
    overview.replaced = gameSounds.filter((sound) => sound.replaced).map((sound) => sound.name);
    draw();
    drawPanel();
    app.refresh();
  }

  function rowKey(kind: "own" | "game", name: string): string {
    return `${kind}/${name}`;
  }

  function makeRow(kind: "own" | "game", name: string, label: string, meta: string | undefined, replaced: boolean, missing: boolean): HTMLElement {
    const id = rowKey(kind, name);
    const isPlaying = playing === id;
    const playable = kind === "own" || replaced;
    const row = h("div.srow", {
      role: "option", tabindex: 0, "data-key": `row.${kind}.${name}`, "aria-selected": String(app.selected("sounds") === id),
      onclick: () => app.select("sounds", id),
      onkeydown: (event: KeyboardEvent) => {
        if ((event.target as HTMLElement).closest("button")) return;
        if (event.key === "Enter") { event.preventDefault(); if (playable) void togglePlay(kind, name); }
        else if (event.key === "Delete" || event.key === "Backspace") { event.preventDefault(); void removeSound(kind, name); }
        else if (event.key === "Escape") { event.preventDefault(); app.select("sounds", null); }
        else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          const all = [...row.parentElement!.querySelectorAll<HTMLElement>(".srow")];
          const next = all[all.indexOf(row) + (event.key === "ArrowDown" ? 1 : -1)];
          if (next) { next.focus(); next.click(); }
        }
      },
    },
    h("button.plain.play", {
      type: "button", title: isPlaying ? t("sounds.stop") : t("sounds.play"), "aria-label": isPlaying ? t("sounds.stop") : t("sounds.play"),
      disabled: !playable || missing, onclick: (event: MouseEvent) => { event.stopPropagation(); void togglePlay(kind, name); },
    }, icon(isPlaying ? "square" : "play")),
    icon(kind === "own" ? "file" : (name.startsWith("ok") || ["cancel", "cursor", "start", "coin", "count_s", "count_d"].includes(name) ? "circle-dot" : "music")),
    h("span.name", {}, label),
    replaced && kind === "game" ? h("em.badge", {}, t("sounds.replaced")) : null,
    meta ? h("em", {}, meta) : null);
    row.classList.toggle("wrong", missing);
    return row;
  }

  function drawLists(): void {
    ownCount.textContent = own.length ? String(own.length) : "";
    gameCount.textContent = gameSounds.length ? String(gameSounds.length) : "";
    fill(ownDamaged, ...damaged.map((problem) => h("p.wrong", {}, problem.file ? `${problem.file}: ${problem.message}` : problem.message)));
    ownDamaged.hidden = damaged.length === 0;
    if (ownError) {
      ownList.hidden = true;
      ownEmpty.hidden = false;
      fill(ownEmpty, h("p.wrong", {}, ownError), buttons(button(t("sounds.reload"), () => void load(true), { kind: "main", icon: "refresh-cw" })));
    } else if (own.length === 0) {
      ownList.hidden = true;
      ownEmpty.hidden = false;
      fill(ownEmpty,
        h("p", {}, t("sounds.none")),
        button(t("sounds.add"), () => void addSound(), { kind: "main", icon: "plus" }),
        h("p.note", {}, t("sounds.dropHere")));
    } else {
      ownEmpty.hidden = true;
      ownList.hidden = false;
      fill(ownList, ...own.map((entry) => {
        const name = entry.target.name ?? "";
        const detail = entry.detail.kind === "sound" ? entry.detail : null;
        const seconds = detail && detail.frames && detail.sample_rate ? `${number(detail.frames / detail.sample_rate, 2)} s` : undefined;
        const missing = !app.project.files.some((file) => file.file === entry.generated);
        return makeRow("own", name, name, seconds, false, missing);
      }));
    }

    if (gameError) {
      gameList.hidden = true;
      gameEmpty.hidden = false;
      fill(gameEmpty, h("p.wrong", {}, gameError), buttons(button(t("sounds.reload"), () => void load(true), { kind: "main", icon: "refresh-cw" })));
    } else if (!loaded) {
      gameList.hidden = true;
      gameEmpty.hidden = false;
      fill(gameEmpty, h("p.note", {}, t("sounds.loading")));
    } else {
      const query = gameSearch.trim().toLowerCase();
      const rows = gameSounds.filter((sound) => !query || sound.name.toLowerCase().includes(query) || gameLabel(sound).toLowerCase().includes(query));
      if (!rows.length) {
        gameList.hidden = true;
        gameEmpty.hidden = false;
        fill(gameEmpty,
          h("p", {}, t("sounds.noMatch", { search: gameSearch.trim() })),
          button(t("sounds.clearSearch"), () => {
            gameSearch = "";
            searchBox.value = "";
            drawLists();
          }, { kind: "main", icon: "x" }));
      } else {
        gameEmpty.hidden = true;
        gameList.hidden = false;
        fill(gameList, ...rows.map((sound) => makeRow("game", sound.name, gameLabel(sound), undefined, sound.replaced, false)));
      }
    }
  }

  function draw(): void {
    drawLists();
  }

  function drawPanel(): void {
    waveObserver?.disconnect();
    waveObserver = null;
    const sel = read(app.selected("sounds"));
    const selectedId = sel?.section && sel.id ? rowKey(sel.section, sel.id) : "";
    if (selectedId !== lastSelection) {
      lastSelection = selectedId;
      if (audio) stopAudio();
      panelError = "";
    }
    if (!sel || !sel.id) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("sounds.choose"))));
      return;
    }
    if (sel.section === "own") return drawOwnPanel(sel.id);
    return drawGamePanel(sel.id);
  }

  function mountWave(kind: "own" | "game", name: string, options: SoundOptions | undefined, generated: string): HTMLElement {
    const host = h("div.wave-host");
    const entry = entryFor(kind, name);
    const hasOriginal = !!entry?.original && !!entry?.settings;
    if (!hasOriginal) {
      host.append(h("div.wave-box", {}, h("div.wave-empty", {}, icon("music"), h("span", {}, t("sounds.noOriginal")))));
      return host;
    }
    const box = h("div.wave-box");
    const canvas = h("canvas.wave", { tabindex: 0, role: "img", "aria-label": t("sounds.wave") });
    box.append(canvas);
    host.append(box);
    const original = entry!.original ?? "";
    const meta = app.project.files.find((file) => file.file === original);
    const key = `${kind}:${name}:${original}:${meta?.modified ?? 0}:${meta?.size ?? 0}`;
    let pending = waves.get(key);
    if (!pending) {
      pending = app.ask<Wave>("sound_wave", { name, game: kind === "game" }).then((reply) =>
        reply.ok && reply.value ? { wave: reply.value } : { error: reply.problems[0]?.message ?? t("sounds.waveError") })
        .catch(() => ({ error: t("sounds.waveError") }));
      waves.set(key, pending);
    }
    void pending.then((result) => {
      if (!box.isConnected) return;
      if (!result.wave) {
        box.replaceChildren(h("p.wrong", {}, result.error ?? t("sounds.waveError")));
        return;
      }
      const wave = result.wave;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      let trimStart = options?.start ?? 0;
      let trimEnd = options?.end ?? wave.frames;
      let drag: { handle: "start" | "end"; start: number; end: number; moved: boolean } | null = null;
      let active: "start" | "end" = "end";
      const minGap = Math.max(2, Math.round((wave.frames / Math.max(1, wave.sample_rate)) * 0.02));

      const drawWave = () => {
        const cssWidth = Math.max(80, canvas.clientWidth || box.clientWidth || 260);
        const cssHeight = 88;
        const ratio = window.devicePixelRatio || 1;
        if (canvas.width !== Math.round(cssWidth * ratio) || canvas.height !== Math.round(cssHeight * ratio)) {
          canvas.width = Math.round(cssWidth * ratio);
          canvas.height = Math.round(cssHeight * ratio);
        }
        ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
        ctx.clearRect(0, 0, cssWidth, cssHeight);
        const start = drag ? drag.start : trimStart;
        const end = drag ? drag.end : trimEnd;
        const xStart = wave.frames ? (start / wave.frames) * cssWidth : 0;
        const xEnd = wave.frames ? (end / wave.frames) * cssWidth : cssWidth;
        ctx.fillStyle = "#26292c";
        ctx.fillRect(0, cssHeight / 2 - 0.5, cssWidth, 1);
        const count = wave.peaks.length || 1;
        const step = cssWidth / count;
        const barWidth = Math.max(1, step * 0.55);
        for (let index = 0; index < wave.peaks.length; index++) {
          const x = (index + 0.5) * step;
          const amp = Math.max(0.5, wave.peaks[index]! * cssHeight * 0.44);
          ctx.fillStyle = x >= xStart && x <= xEnd ? "#b4d8e8" : "#41606d";
          ctx.fillRect(x - barWidth / 2, cssHeight / 2 - amp, barWidth, amp * 2);
        }
        ctx.fillStyle = "#f08a1d";
        for (const x of [xStart, xEnd]) {
          const clamped = Math.max(1, Math.min(cssWidth - 1, x));
          ctx.fillRect(clamped - 1, 0, 2, cssHeight);
          ctx.beginPath();
          ctx.moveTo(clamped - 4, 0);
          ctx.lineTo(clamped + 4, 0);
          ctx.lineTo(clamped, 7);
          ctx.closePath();
          ctx.fill();
        }
      };

      const commit = async (from: number, to: number) => {
        stopAudio();
        const startFrame = Math.max(0, Math.round(from));
        const endFrame = Math.max(0, Math.round(to));
        const patch = { name, start: startFrame <= 0 ? 0 : startFrame, end: endFrame >= wave.frames ? 0 : endFrame };
        if (kind === "own") await app.run("sound_edit", patch);
        else await app.run("game_sound_edit", patch);
      };

      const frameAt = (clientX: number): number => {
        const rect = canvas.getBoundingClientRect();
        const ratio = rect.width ? (clientX - rect.left) / rect.width : 0;
        return Math.max(0, Math.min(wave.frames, Math.round(ratio * wave.frames)));
      };

      canvas.addEventListener("pointerdown", (event: PointerEvent) => {
        if (wave.frames < 2 || event.button !== 0) return;
        event.preventDefault();
        const rect = canvas.getBoundingClientRect();
        const xStart = (trimStart / wave.frames) * rect.width;
        const xEnd = (trimEnd / wave.frames) * rect.width;
        const x = event.clientX - rect.left;
        if (Math.abs(x - xStart) < 14 && Math.abs(x - xStart) <= Math.abs(x - xEnd)) active = "start";
        else if (Math.abs(x - xEnd) < 14) active = "end";
        else active = Math.abs(x - xStart) <= Math.abs(x - xEnd) ? "start" : "end";
        drag = { handle: active, start: trimStart, end: trimEnd, moved: false };
        try { canvas.setPointerCapture(event.pointerId); } catch { /* a synthetic pointer has no capture */ }
        drawWave();
      });
      canvas.addEventListener("pointermove", (event: PointerEvent) => {
        if (!drag) return;
        const frame = frameAt(event.clientX);
        if (drag.handle === "start") drag.start = Math.max(0, Math.min(frame, drag.end - minGap));
        else drag.end = Math.min(wave.frames, Math.max(frame, drag.start + minGap));
        drag.moved = true;
        drawWave();
      });
      const finish = (event: PointerEvent) => {
        if (!drag) return;
        const done = drag;
        drag = null;
        try { if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId); } catch { /* synthetic pointer */ }
        if (done.moved && (done.start !== trimStart || done.end !== trimEnd)) {
          trimStart = done.start;
          trimEnd = done.end;
          drawWave();
          void commit(trimStart, trimEnd);
        } else {
          drawWave();
        }
      };
      canvas.addEventListener("pointerup", finish);
      canvas.addEventListener("pointercancel", finish);
      canvas.addEventListener("keydown", (event: KeyboardEvent) => {
        if (wave.frames < 2) return;
        const step = Math.max(1, Math.round(wave.frames / 100));
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          const delta = event.key === "ArrowLeft" ? -step : step;
          if (active === "start") trimStart = Math.max(0, Math.min(trimStart + delta, trimEnd - minGap));
          else trimEnd = Math.min(wave.frames, Math.max(trimEnd + delta, trimStart + minGap));
          drawWave();
          void commit(trimStart, trimEnd);
        } else if (event.key === "Home") {
          event.preventDefault();
          trimStart = 0; trimEnd = wave.frames;
          drawWave();
          void commit(trimStart, trimEnd);
        }
      });
      waveObserver = new ResizeObserver(() => drawWave());
      waveObserver.observe(canvas);
      drawWave();
    });
    return host;
  }

  function optionsGroup(kind: "own" | "game", name: string, options: SoundOptions): HTMLElement {
    const change = (patch: Partial<SoundOptions>) => {
      stopAudio();
      const fields: Record<string, unknown> = { name };
      if (patch.trim !== undefined) fields.trim = patch.trim;
      if (patch.normalize !== undefined) fields.normalize = patch.normalize;
      if (patch.looped !== undefined) fields.looped = patch.looped;
      if (patch.format !== undefined) fields.format = patch.format;
      void (kind === "own" ? app.run("sound_edit", fields) : app.run("game_sound_edit", fields));
    };
    return group(t("sounds.options"),
      checkField({ key: "trim", label: t("sounds.trim"), value: options.trim, change: (on) => change({ trim: on }) }),
      checkField({ key: "normalize", label: t("sounds.normalize"), value: options.normalize, change: (on) => change({ normalize: on }) }),
      checkField({ key: "looped", label: t("sounds.looped"), value: options.looped, change: (on) => change({ looped: on }) }),
      chooseField({
        key: "format", label: t("sounds.format"), value: options.format,
        choices: [["auto", t("sounds.format.auto")], ["ogg", t("sounds.format.ogg")], ["wav", t("sounds.format.wav")]],
        change: (value) => change({ format: value as SoundOptions["format"] }),
      }));
  }

  function drawOwnPanel(name: string): void {
    const entry = own.find((one) => one.target.name === name);
    if (!entry) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("sounds.notFound"))));
      return;
    }
    const detail = entry.detail.kind === "sound" ? entry.detail : null;
    const options = detail?.options;
    const hasOriginal = !!entry.original && !!entry.settings;
    const meta = app.project.files.find((file) => file.file === entry.generated);
    const ext = entry.generated.split(".").pop()?.toUpperCase() ?? "";
    const isPlaying = playing === rowKey("own", name);
    const rows = [
      mountWave("own", name, options, entry.generated),
      panelError ? h("div.group", {}, h("p.wrong", {}, panelError)) : null,
      group(t("sounds.sound"),
        textField({ key: "name", label: t("sounds.name"), value: name, change: (value) => void renameOwn(name, value) }),
        detail && detail.frames && detail.sample_rate ? fact(t("sounds.length"), `${number(detail.frames / detail.sample_rate, 2)} s`) : null,
        fact(t("sounds.file"), meta ? `${ext} · ${bytesText(meta.size)}` : t("sounds.missingFile")),
        detail && detail.sample_rate && detail.channels ? fact(t("sounds.source"), `${number(detail.sample_rate / 1000, 1)} kHz · ${detail.channels === 1 ? t("sounds.mono") : t("sounds.stereo")}`) : null),
    ];
    if (options && hasOriginal) {
      rows.push(optionsGroup("own", name, options));
      rows.push(h("div.group", {}, h("p.note", {}, t("sounds.trimNote"))));
    }
    rows.push(group(t("sounds.actions"), buttons(
      button(isPlaying ? t("sounds.stop") : t("sounds.play"), () => void togglePlay("own", name), { kind: "main", icon: isPlaying ? "square" : "play", key: "play" }),
      button(t("sounds.remove"), () => void removeSound("own", name), { icon: "trash-2" }),
    )));
    fill(panel, ...rows);
  }

  function drawGamePanel(name: string): void {
    const sound = gameSounds.find((one) => one.name === name);
    if (!sound) {
      fill(panel, h("div.group", {}, h("p.note", {}, t("sounds.notFound"))));
      return;
    }
    const replacement = replacements.find((entry) => entry.target.name === name);
    const generated = replacement?.generated ?? ["ogg", "wav"].map((ext) => `sounds/replace/${name}.${ext}`)
      .find((file) => app.project.files.some((one) => one.file === file));
    const replaced = !!generated;
    const detail = replacement?.detail.kind === "sound" ? replacement.detail : null;
    const options = detail?.options;
    const hasOriginal = !!replacement?.original && !!replacement?.settings;
    const meta = generated ? app.project.files.find((file) => file.file === generated) : undefined;
    const ext = generated?.split(".").pop()?.toUpperCase() ?? "";
    const isPlaying = playing === rowKey("game", name);
    const rows: (HTMLElement | null)[] = [
      replaced
        ? mountWave("game", name, options, generated!)
        : h("div.wave-host", {}, h("div.wave-box", {},
          h("div.wave-empty", {}, icon("music"), h("span", {}, t("sounds.noReplacement"))))),
      panelError ? h("div.group", {}, h("p.wrong", {}, panelError)) : null,
      group(gameLabel(sound),
        fact(t("sounds.gameName"), h("span.selectable", {}, sound.name)),
        fact(t("sounds.replaced"), replaced ? t("sounds.yes") : t("sounds.no")),
        detail && detail.frames && detail.sample_rate ? fact(t("sounds.length"), `${number(detail.frames / detail.sample_rate, 2)} s`) : null,
        meta ? fact(t("sounds.file"), `${ext} · ${bytesText(meta.size)}`) : null,
        h("p.note", {}, sound.effect ? t("sounds.kindEffect") : t("sounds.kindMusic"))),
    ];
    if (options && hasOriginal) {
      rows.push(optionsGroup("game", name, options));
      rows.push(h("div.group", {}, h("p.note", {}, t("sounds.trimNote"))));
    }
    rows.push(group(t("sounds.actions"), buttons(
      replaced ? button(isPlaying ? t("sounds.stop") : t("sounds.play"), () => void togglePlay("game", name), { kind: "main", icon: isPlaying ? "square" : "play", key: "play" }) : null,
      button(replaced ? t("sounds.change") : t("sounds.choose"), () => void replaceSound(sound), { icon: "upload" }),
      replaced ? button(t("sounds.removeReplacement"), () => void removeSound("game", name), { icon: "trash-2" }) : null)));
    fill(panel, ...rows);
  }

  async function renameOwn(name: string, value: string | null): Promise<void> {
    if (!value || value === name) return;
    if (await app.run("sound_rename", { name, to: value })) app.select("sounds", `own/${value}`);
  }

  async function removeSound(kind: "own" | "game", name: string): Promise<void> {
    if (playing === rowKey(kind, name)) stopAudio();
    const done = kind === "own"
      ? await app.run("sound_remove", { name })
      : await app.run("game_sound_remove", { name });
    if (!done) return;
    if (read(app.selected("sounds"))?.id === name) app.select("sounds", kind === "own" ? "own" : "game");
  }

  async function addSound(source?: string): Promise<void> {
    const file = source ?? await app.choose({ kind: "file", title: t("sounds.add"), types: SOUND_TYPES });
    if (!file) return;
    const said = await app.run<{ name: string }>("sound_add", { source: file });
    if (said?.name) app.select("sounds", `own/${said.name}`);
  }

  async function replaceSound(sound: GameSound, source?: string): Promise<void> {
    const file = source ?? await app.choose({ kind: "file", title: t("sounds.choose"), types: SOUND_TYPES });
    if (!file) return;
    await app.run("game_sound_replace", { name: sound.name, source: file });
  }

  function update(): void {
    void load();
    draw();
    drawPanel();
  }

  dropped = (owner, paths) => {
    const sounds = paths.filter((path) => SOUND_TYPES.some((type) => path.toLowerCase().endsWith(`.${type}`)));
    if (!sounds.length) return;
    const sel = read(owner.selected("sounds"));
    if (sel?.section === "game" && sel.id) {
      const sound = gameSounds.find((one) => one.name === sel.id);
      if (sound) void replaceSound(sound, sounds[0]);
      else void owner.run("game_sound_replace", { name: sel.id, source: sounds[0] });
      return;
    }
    void (async () => {
      let last = "";
      for (const source of sounds) {
        const said = await owner.run<{ name: string }>("sound_add", { source });
        if (said?.name) last = said.name;
      }
      if (last) owner.select("sounds", `own/${last}`);
    })();
  };

  return {
    update,
    tools(): Tool[] {
      return [
        { id: "add", icon: "plus", label: t("sounds.add"), run: () => void addSound() },
        { id: "reload", icon: "refresh-cw", label: t("sounds.reload"), run: () => void load(true) },
      ];
    },
    close() {
      stopAudio();
      waveObserver?.disconnect();
      waveObserver = null;
      dropped = null;
      overview.own = 0;
      overview.names = [];
      overview.game = 0;
      overview.replaced = [];
    },
  };

  function bytesText(bytes: number): string {
    if (bytes < 1024) return `${number(bytes)} B`;
    if (bytes < 1024 * 1024) return `${number(bytes / 1024)} KB`;
    return `${number(bytes / (1024 * 1024), 1)} MB`;
  }
}

async function look(app: App): Promise<void> {
  const [mine, game] = await Promise.all([
    app.ask<MediaList>("sound_list"),
    app.ask<GameSound[]>("sound_game_list"),
  ]);
  overview.names = (mine.value?.entries ?? []).filter((entry) => entry.target.kind === "sound").map((entry) => entry.target.name ?? "").sort();
  overview.own = overview.names.length;
  overview.game = game.value?.length ?? 0;
  overview.replaced = (game.value ?? []).filter((one) => one.replaced).map((one) => one.name);
}

export const sounds: Area = {
  id: "sounds",
  icon: "music",
  tree,
  look,
  open,
  drop(app, paths) {
    dropped?.(app, paths);
  },
};
