// Ids made of the names people write: `Café Racer 2` is `cafe_racer_2`. An id knows only a-z and 0-9, a name every script.

/** Six digits that stay the same for a name and differ from those of another one (FNV-1a). */
function shortHash(name: string): string {
  let hash = 0x811c9dc5;
  for (const byte of new TextEncoder().encode(name)) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
  return ((hash ^ (hash >>> 24)) & 0xffffff).toString(16).padStart(6, "0");
}

/**
 * `longest` characters at most, the words joined by `joint`; empty only for an empty name. What a name loses in another
 * script comes back as a short hash, after `word` when nothing else is left: two Chinese names never give one id.
 */
export function idFrom(name: string, word: string, joint: "-" | "_", longest: number): string {
  const whole = name.trim().normalize("NFC");
  if (!whole) return "";
  const tidy = (text: string, most: number) => text.slice(0, most).replace(/[-_]+$/, "");
  const plain = whole.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, joint).replace(/^[-_]+/, "");
  const kept = tidy(plain, longest);
  if (kept && !/(?!\p{Script=Latin})\p{L}/u.test(whole)) return kept;
  const hash = shortHash(whole);
  return `${tidy(plain, longest - hash.length - 1) || word}${joint}${hash}`;
}
