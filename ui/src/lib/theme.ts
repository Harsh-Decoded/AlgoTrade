// Light / dark mode: `data-mode` on <html>, following the OS unless the user picked one. The colour theme is
// `data-theme` on <html> (globals.css, themes/): the PrimeRMS theme, unchanged (decision 0020).
import { useSyncExternalStore } from 'react'

export type ThemePref = 'system' | 'light' | 'dark'
const KEY = 'app.theme'
const media = () => (typeof matchMedia === 'undefined' ? null : matchMedia('(prefers-color-scheme: dark)'))
const listeners = new Set<() => void>()

function readPref(): ThemePref {
  try {
    const v = localStorage.getItem(KEY)
    return v === 'light' || v === 'dark' ? v : 'system'
  } catch {
    return 'system'
  }
}

let pref: ThemePref = readPref()

export function resolvedTheme(p: ThemePref = pref): 'light' | 'dark' {
  return p === 'system' ? (media()?.matches ? 'dark' : 'light') : p
}

function apply() {
  // an attribute (not the stock .dark class) so light and dark are one switch with two values, and a part of the page
  // can carry the other one (globals.css)
  document.documentElement.dataset.mode = resolvedTheme()
  listeners.forEach((l) => l())
}

const DEFAULT_THEME = 'primerms'
let name = DEFAULT_THEME

export const theme = {
  /** Call once before the first render. */
  init() {
    document.documentElement.dataset.theme = name
    apply()
    media()?.addEventListener('change', () => pref === 'system' && apply())
  },
  get: () => pref,
  set(p: ThemePref) {
    pref = p
    try {
      if (p === 'system') localStorage.removeItem(KEY)
      else localStorage.setItem(KEY, p)
    } catch {
      /* private mode: the choice lasts for this tab only */
    }
    apply()
  },
  /** Switches the colour theme (a file in themes/); everything reading useTheme re-renders. */
  setName(n: string) {
    name = n
    document.documentElement.dataset.theme = n
    listeners.forEach((l) => l())
  },
}

/** Current mode preference, the mode it resolves to and the colour theme; re-renders on any change. */
export function useTheme() {
  // one primitive snapshot for both values, so React compares it by value
  const snap = useSyncExternalStore(
    (l) => {
      listeners.add(l)
      return () => listeners.delete(l)
    },
    () => `${pref}|${name}`,
    () => `${pref}|${name}`,
  )
  const [p, n] = snap.split('|') as [ThemePref, string]
  return { pref: p, resolved: resolvedTheme(p), name: n, set: theme.set }
}
