/** What `show_livery` says of a car that gets one colour: its trim may get it too, or its stickers stay. */
export type OverOneColour = { what: "trim" | "stickers" } | null;

/** The texts under the paint of a livery, which has the game's `own` paint or one colour. */
export function paintNotes(own: boolean, over: OverOneColour): string[] {
  if (own) return ["liveries.ownNote"];
  return ["liveries.oneColourNote", ...(over ? [`liveries.${over.what}Note`] : [])];
}
