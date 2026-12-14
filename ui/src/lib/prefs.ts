// UI preferences kept on this computer (single operator, no server): the sidebar's mode and folded groups, the status
// bar switch, row size. Same shape as PrimeRMS ui-new's `usePref`, so ported screens read them unchanged; a write
// applies at once and is saved in local storage.
import { createStore, useStore } from './store'

export type Prefs = Record<string, unknown>

const KEY = 'app.prefs'

function read(): Prefs {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}')
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Prefs) : {}
  } catch {
    return {}
  }
}

const store = createStore<Prefs>(read())

/** Writes one preference (null removes it, so the default applies again). */
export function writePref(key: string, value: unknown) {
  const next = { ...store.get() }
  if (value === null) delete next[key]
  else next[key] = value
  store.set(next)
  try {
    localStorage.setItem(KEY, JSON.stringify(next))
  } catch {
    /* storage off: the choice lasts until the app closes */
  }
}

/** One preference with a typed default, and its setter (null = back to the default). */
export function usePref<T>(key: string, fallback: T, valid: (v: unknown) => v is T): [T, (v: T | null) => void] {
  const raw = useStore(store)[key]
  return [valid(raw) ? raw : fallback, (v) => writePref(key, v)]
}

export const isBool = (v: unknown): v is boolean => typeof v === 'boolean'
const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.every((x) => typeof x === 'string')

/** Table row size (PrimeRMS design system: compact 22 px, normal 28, relaxed 34). */
export type Density = 'compact' | 'normal' | 'relaxed'
export const DENSITY_ROW: Record<Density, number> = { compact: 22, normal: 28, relaxed: 34 }
export const isDensity = (v: unknown): v is Density => v === 'compact' || v === 'normal' || v === 'relaxed'

/** Row size, one choice for every table. */
export function useDensity(fallback: Density): [Density, (d: Density | null) => void] {
  return usePref<Density>('grid.density', fallback, isDensity)
}

/** The page list: a rail of group icons, the full list, or hidden (offcanvas). */
export type SidebarMode = 'icons' | 'full' | 'hidden'

export const sidebarModeOf = (shown: boolean, full: boolean): SidebarMode => (!shown ? 'hidden' : full ? 'full' : 'icons')

/** The two preferences for a mode; Hidden keeps the rail / full choice, so showing it again brings that back. */
export const sidebarPrefsFor = (mode: SidebarMode, full: boolean): { shown: boolean; full: boolean } =>
  mode === 'hidden' ? { shown: false, full } : { shown: true, full: mode === 'full' }

/**
 * The sidebar's mode, kept as two preferences so each control changes one thing: shown or hidden (Ctrl B and the
 * button at the top left) and the rail or the full list (the button at the sidebar's foot).
 */
export function useSidebarMode() {
  const [shown, setShown] = usePref<boolean>('shell.sidebar.open', true, isBool)
  const [full, setFull] = usePref<boolean>('shell.sidebar.full', false, isBool)
  const mode = sidebarModeOf(shown, full)
  const setMode = (m: SidebarMode) => {
    const next = sidebarPrefsFor(m, full)
    if (next.shown !== shown) setShown(next.shown)
    if (next.full !== full) setFull(next.full)
  }
  return { mode, shown, full, setMode, toggleShown: () => setShown(!shown), toggleFull: () => setFull(!full) }
}

/** Groups of the full page list folded by the user (group ids). */
export function useFoldedGroups(): [string[], (ids: string[] | null) => void] {
  return usePref<string[]>('shell.sidebar.folded', [], isStrings)
}

/** Where the rail's group buttons sit: the middle of the rail or its top. */
export type RailAlign = 'center' | 'top'
const isRailAlign = (v: unknown): v is RailAlign => v === 'center' || v === 'top'

export function useRailAlign(): [RailAlign, (v: RailAlign | null) => void] {
  return usePref<RailAlign>('shell.sidebar.align', 'center', isRailAlign)
}
