/**
 * The rows a live meter lists, in order: the local player first when pinned, then at most
 * `maxRows` of them (0 for all). A local player cut by the limit takes the last row. With
 * `onlySelf` only the local player's row; with `firstAtBottom` the order is turned upside down.
 */
export function meterRows<T extends { name: string }>(
  players: readonly T[],
  localPlayer: string,
  pinSelf: boolean,
  maxRows: number,
  onlySelf = false,
  firstAtBottom = false
): T[] {
  const self = players.find((player) => player.name === localPlayer);
  if (onlySelf) return self ? [self] : [];
  let rows = pinSelf && self ? [self, ...players.filter((player) => player !== self)] : [...players];
  if (maxRows > 0 && rows.length > maxRows) {
    const kept = rows.slice(0, maxRows);
    if (self && !kept.includes(self)) kept[maxRows - 1] = self;
    rows = kept;
  }
  return firstAtBottom ? rows.reverse() : rows;
}
