/** `next` with every part that equals `old` replaced by the old object, so
 * that only what changed is drawn again. List items are matched by `id`. */
export function share<T>(old: unknown, next: T): T {
  if (typeof next !== "object" || next === null) return next;
  if (typeof old !== "object" || old === null) return next;
  if (Array.isArray(old) !== Array.isArray(next)) return next;
  const before = old as Record<string, unknown>;
  const after = next as Record<string, unknown>;
  const byId = Array.isArray(old)
    ? new Map(old.map((x) => [(x as { id?: unknown } | null)?.id, x]))
    : null;
  const keys = Object.keys(after);
  let same = keys.length === Object.keys(before).length;
  for (const key of keys) {
    const id = (after[key] as { id?: unknown } | null)?.id;
    const was = byId && id !== undefined ? byId.get(id) : before[key];
    after[key] = share(was, after[key]);
    if (after[key] !== before[key]) same = false;
  }
  return (same ? old : next) as T;
}
