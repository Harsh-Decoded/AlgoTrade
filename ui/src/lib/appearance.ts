// Word face, figure face, text size and UI scale. The faces and the scale are data attributes on <html> that globals.css
// turns into the font families and the root font size; the text size is written straight into the stock text-size
// variables (text-xs is the size picked, text-sm two pixels more, as in the stock scale). Kept on this computer (like
// light / dark in lib/theme.ts) and applied before the first paint, so no other font or size flashes first.
// The bundled faces are Inter and Roboto Mono (decision 0020); "System" uses the operating system's own face.
import { createStore, useStore } from './store'

export const FONTS = [
  { value: 'inter', label: 'Inter' },
  { value: 'system', label: 'System' },
] as const
export const FIGURE_FONTS = [
  { value: 'roboto-mono', label: 'Roboto Mono' },
  { value: 'inter', label: 'Inter' },
] as const
export const TEXT_SIZES = [11, 12, 13, 14, 15, 16].map((n) => ({ value: String(n) as `${number}`, label: `${n} px` }))
export const SCALES = [
  { value: '90', label: '90%' },
  { value: '100', label: '100%' },
  { value: '110', label: '110%' },
  { value: '125', label: '125%' },
] as const

export type Font = (typeof FONTS)[number]['value']
export type FigureFont = (typeof FIGURE_FONTS)[number]['value']
export type TextSize = `${number}`
export type Scale = (typeof SCALES)[number]['value']
export type Appearance = { font: Font; figures: FigureFont; textSize: TextSize; scale: Scale }

export const DEFAULT_APPEARANCE: Appearance = { font: 'inter', figures: 'roboto-mono', textSize: '12', scale: '100' }
const KEY = 'app.appearance'

const pick = <T extends string>(list: readonly { value: T }[], v: unknown, fallback: T): T =>
  list.some((x) => x.value === v) ? (v as T) : fallback

/** A stored value read back: anything unknown or missing falls back to the default, field by field. */
export function parseAppearance(raw: string | null): Appearance {
  let o: Record<string, unknown> = {}
  try {
    const v: unknown = raw ? JSON.parse(raw) : null
    if (v && typeof v === 'object') o = v as Record<string, unknown>
  } catch {
    /* a damaged value is read as the default */
  }
  return {
    font: pick(FONTS, o.font, DEFAULT_APPEARANCE.font),
    figures: pick(FIGURE_FONTS, o.figures, DEFAULT_APPEARANCE.figures),
    textSize: pick(TEXT_SIZES, o.textSize, DEFAULT_APPEARANCE.textSize),
    scale: pick(SCALES, o.scale, DEFAULT_APPEARANCE.scale),
  }
}

function read(): Appearance {
  try {
    return parseAppearance(localStorage.getItem(KEY))
  } catch {
    return DEFAULT_APPEARANCE
  }
}

const store = createStore<Appearance>(read())

/** The stock text-size variables for a picked size in pixels (rem, so the UI scale still applies). */
export function textSizeVars(size: TextSize): { '--text-xs': string; '--text-sm': string } {
  const n = Number(size)
  return { '--text-xs': `${n / 16}rem`, '--text-sm': `${(n + 2) / 16}rem` }
}

function apply(a: Appearance) {
  const root = document.documentElement
  root.dataset.font = a.font
  root.dataset.figures = a.figures
  root.dataset.scale = a.scale
  for (const [k, v] of Object.entries(textSizeVars(a.textSize))) root.style.setProperty(k, v)
}

export const appearance = {
  /** Call once before the first render. */
  init: () => apply(store.get()),
  set(part: Partial<Appearance>) {
    const next = { ...store.get(), ...part }
    store.set(next)
    apply(next)
    try {
      localStorage.setItem(KEY, JSON.stringify(next))
    } catch {
      /* storage off: the choice lasts until the app closes */
    }
  },
}

export function useAppearance(): Appearance {
  return useStore(store)
}
