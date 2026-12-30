/** What `show_livery` says of a car that gets one colour: its trim may get it too, its stickers stay, or what its author painted goes. */
export type OverOneColour = { what: "trim" | "stickers" | "pictures" } | null;

/** The mod a livery's car is from; null for the game's own. */
export const modOf = (car: string): string | null => (car.includes(":") ? car.split(":")[0]! : null);

/** The texts under the paint of a livery, which has the car's `own` paint or one colour. */
export function paintNotes(own: boolean, over: OverOneColour): string[] {
  if (own) return ["liveries.ownNote"];
  return ["liveries.oneColourNote", ...(over ? [`liveries.${over.what}Note`] : [])];
}
