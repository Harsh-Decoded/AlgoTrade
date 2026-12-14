// Every app command in one list (PrimeRMS ui-new pattern). Ctrl K search, the global key handler and the shortcuts
// sheet all read this list, so a command, its keys and its "why disabled" text are written once.
import { InfoIcon, KeyboardIcon, type LucideIcon, PaletteIcon, PanelLeftIcon, PowerIcon, SunMoonIcon } from 'lucide-react'
import { useSidebar } from '@/components/ui/sidebar'
import { brand } from '@/lib/brand'
import { engine } from '@/lib/engine/api'
import { useDensity } from '@/lib/prefs'
import { DENSITY_OF, shell } from '@/lib/shellState'
import { theme, useTheme } from '@/lib/theme'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { NUMBERED, pageOf, routeOf } from '@/workspace/pages'

/** Shortcut sheet groups. */
export type KeyGroup = 'Anywhere' | 'Pages'

export type Command = {
  id: string
  label: string
  /** shown before the label in the search */
  icon?: LucideIcon
  keys?: readonly string[]
  keyGroup?: KeyGroup
  run: () => void
  /** why it cannot run now (shown in the search) */
  disabled?: string
  /** keys are handled by the component itself (shown only) */
  keysShownOnly?: boolean
  /** extra search words */
  keywords?: string
  /** listed under Actions in the search (default); false = keys only */
  inSearch?: boolean
}

/** Focus the next / previous region (F6 / Shift F6): top bar, page list, the page, status bar. */
export function cycleRegion(dir: 1 | -1) {
  const visible = (el: HTMLElement) => el.checkVisibility?.() ?? el.offsetParent !== null
  const regions = [...document.querySelectorAll<HTMLElement>('[data-region]')].filter(visible)
  if (!regions.length) return
  const at = regions.findIndex((r) => r.contains(document.activeElement))
  const next = regions[(at + dir + regions.length) % regions.length]!
  // the region's current item first (active page), else its first visible control
  const pick = (sel: string) => [...next.querySelectorAll<HTMLElement>(sel)].find((el) => visible(el) && !el.hasAttribute('disabled'))
  const target = pick('[data-region-focus], [data-active="true"]') ?? pick('button, [href], input, [tabindex]:not([tabindex="-1"])')
  if (target) target.focus()
  else {
    next.tabIndex = -1
    next.focus()
  }
}

/** Quit: the engine stops in order (no new alerts, queued decisions finished, audited), then the app closes. */
export function quitApp() {
  engine.quit().catch((e: unknown) => toast.push({ tone: 'bad', title: `${brand.product} could not quit`, body: e instanceof Error ? e.message : String(e) }))
}

export function useCommands(): Command[] {
  const { toggleSidebar } = useSidebar()
  const t = useTheme()
  const [, setDensity] = useDensity('normal')
  const go = (path: string) => (routeOf(path) ? () => workspace.open(path) : () => undefined)
  const why = (path: string) => (routeOf(path) ? undefined : 'Not built yet')

  return [
    // the search's Actions, in this order
    { id: 'appearance', label: 'Appearance', icon: PaletteIcon, run: () => shell.open('appearance'), keywords: 'theme light dark font text size scale zoom row size sidebar' },
    { id: 'theme-toggle', label: 'Switch light or dark', icon: SunMoonIcon, keys: ['Ctrl Shift L'], keyGroup: 'Anywhere', run: () => theme.set(t.resolved === 'dark' ? 'light' : 'dark'), keywords: 'theme mode' },
    { id: 'sidebar', label: 'Show or hide the page list', icon: PanelLeftIcon, keys: ['Ctrl B'], keyGroup: 'Anywhere', keysShownOnly: true, run: toggleSidebar, keywords: 'sidebar menu' },
    { id: 'shortcuts', label: 'Keyboard shortcuts', icon: KeyboardIcon, keys: ['F1', 'Ctrl /'], keyGroup: 'Anywhere', run: () => shell.open('shortcuts'), keywords: 'keys help' },
    { id: 'about', label: 'About this copy', icon: InfoIcon, run: () => shell.open('about'), keywords: 'version commit build log folder settings' },
    { id: 'quit', label: `Quit ${brand.product}`, icon: PowerIcon, keys: ['Ctrl Q'], keyGroup: 'Anywhere', run: quitApp, keywords: 'exit close' },
    // keys only
    { id: 'search', label: 'Search pages and actions', keys: ['Ctrl K'], keyGroup: 'Anywhere', run: () => shell.open('palette'), inSearch: false },
    { id: 'rows-s', label: 'Row size small', keys: ['Ctrl −'], keyGroup: 'Anywhere', run: () => setDensity(DENSITY_OF.S), inSearch: false },
    { id: 'rows-m', label: 'Row size medium', keys: ['Ctrl 0'], keyGroup: 'Anywhere', run: () => setDensity(DENSITY_OF.M), inSearch: false },
    { id: 'rows-l', label: 'Row size large', keys: ['Ctrl ='], keyGroup: 'Anywhere', run: () => setDensity(DENSITY_OF.L), inSearch: false },
    { id: 'next-region', label: 'Next region', keys: ['F6'], keyGroup: 'Anywhere', run: () => cycleRegion(1), inSearch: false },
    { id: 'prev-region', label: 'Previous region', keys: ['Shift F6'], keyGroup: 'Anywhere', run: () => cycleRegion(-1), inSearch: false },
    ...NUMBERED.map(
      (path, i): Command => ({
        id: `page-${i + 1}`,
        label: pageOf(path)?.label ?? path,
        keys: [`Ctrl ${i + 1}`, `Alt ${i + 1}`],
        keyGroup: 'Pages',
        run: go(path),
        disabled: why(path),
        inSearch: false,
      }),
    ),
  ]
}
