// Search scoring for the Ctrl K launcher (pure, unit-tested).

/**
 * Word matching, not loose letter matching: every typed word must appear in the item; an item whose name starts with
 * the first word ranks first, then one where a word starts with it, then any other match. (cmdk's default fuzzy match
 * put "NEAT basket" above "About" for "about".)
 */
export function searchScore(value: string, search: string): number {
  const v = value.toLowerCase()
  const words = search.toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return 1
  if (!words.every((w) => v.includes(w))) return 0
  const first = words[0]!
  if (v.startsWith(first)) return 1
  if (v.split(/[^a-z0-9]+/).some((t) => t.startsWith(first))) return 0.7
  return 0.4
}
