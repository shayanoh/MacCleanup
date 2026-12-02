const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function humanSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "?";
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(value < 100 ? 1 : 0)} ${UNITS[unit]}`;
}

export const maybeSize = (bytes: number | null) =>
  bytes === null ? "…" : humanSize(bytes);

export function date(seconds: number): string {
  if (seconds <= 0) return "";
  return new Date(seconds * 1000).toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export const count = (n: number, word: string) =>
  `${n} ${word}${n === 1 ? "" : "s"}`;

/** `text` cut into runs matched by the filter and runs that were not. `hits`
 * count characters as Rust does, not UTF-16 units. */
export function parts(
  text: string,
  hits: number[],
): { text: string; hit: boolean }[] {
  const wanted = new Set(hits);
  const out: { text: string; hit: boolean }[] = [];
  Array.from(text).forEach((c, i) => {
    const hit = wanted.has(i);
    const last = out[out.length - 1];
    if (last && last.hit === hit) last.text += c;
    else out.push({ text: c, hit });
  });
  return out;
}
