// Appearance (app menu, or "Appearance" in search): a sheet from the right with the look of the app (PrimeRMS ui-new).
// Every change applies at once, no Save, and is kept on this computer; mode, font, text size and UI scale apply before
// the first paint.
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel, FieldLegend, FieldSet, FieldTitle } from '@/components/ui/field'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { TileField } from '@/components/app/form'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet'
import { appearance, FIGURE_FONTS, FONTS, SCALES, TEXT_SIZES, useAppearance } from '@/lib/appearance'
import { isDensity, useDensity, useRailAlign, useSidebarMode, type RailAlign, type SidebarMode } from '@/lib/prefs'
import { shell, useShell } from '@/lib/shellState'
import { useTheme, type ThemePref } from '@/lib/theme'

const MODES: { value: ThemePref; label: string; looks: ('light' | 'dark')[] }[] = [
  { value: 'light', label: 'Light', looks: ['light'] },
  { value: 'dark', label: 'Dark', looks: ['dark'] },
  { value: 'system', label: 'Follow system', looks: ['light', 'dark'] },
]
const ROW_SIZES = [
  { value: 'compact', label: 'Small' },
  { value: 'normal', label: 'Medium' },
  { value: 'relaxed', label: 'Large' },
] as const
const RAIL_ALIGNS: { value: RailAlign; label: string }[] = [
  { value: 'center', label: 'Centre' },
  { value: 'top', label: 'Top' },
]
const SIDEBAR_MODES: { value: SidebarMode; label: string }[] = [
  { value: 'icons', label: 'Icons' },
  { value: 'full', label: 'Full' },
  { value: 'hidden', label: 'Hidden' },
]

/** A small drawing of the app in one mode: the mode's own ground, a card and the accent (the data-theme / data-mode pair scopes them). */
function Look({ theme }: { theme: 'light' | 'dark' }) {
  const { name } = useTheme()
  return (
    <div data-theme={name} data-mode={theme} className="flex flex-1 flex-col gap-1 bg-background p-1.5" aria-hidden="true">
      <div className="h-1.5 w-2/3 rounded-sm bg-primary" />
      <div className="flex-1 rounded-sm bg-card" />
    </div>
  )
}

function Select<T extends string>({ id, label, hint, value, options, onChange }: { id: string; label: string; hint?: string; value: T; options: readonly { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <NativeSelect id={id} value={value} onChange={(e) => onChange(e.target.value as T)} className="w-full">
        {options.map((o) => (
          <NativeSelectOption key={o.value} value={o.value}>
            {o.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  )
}

export function AppearanceSheet() {
  const { overlay } = useShell()
  const t = useTheme()
  const a = useAppearance()
  const [density, setDensity] = useDensity('normal')
  const sidebar = useSidebarMode()
  const [railAlign, setRailAlign] = useRailAlign()
  return (
    <Sheet open={overlay === 'appearance'} onOpenChange={(o) => (o ? shell.open('appearance') : shell.close())}>
      <SheetContent>
        <SheetHeader>
          <SheetTitle>Appearance</SheetTitle>
          <SheetDescription>Changes apply at once.</SheetDescription>
        </SheetHeader>
        <ScrollArea className="min-h-0 flex-1 px-4 pb-4">
          <FieldGroup>
            <FieldSet>
              <FieldLegend variant="label">Mode</FieldLegend>
              <RadioGroup value={t.pref} onValueChange={(v) => t.set(v as ThemePref)} className="grid-cols-3 gap-2">
                {MODES.map((m) => (
                  <FieldLabel key={m.value} htmlFor={`mode-${m.value}`}>
                    <Field>
                      <div className="flex h-12 overflow-clip rounded-md">
                        {m.looks.map((l) => (
                          <Look key={l} theme={l} />
                        ))}
                      </div>
                      <Field orientation="horizontal">
                        <RadioGroupItem value={m.value} id={`mode-${m.value}`} />
                        <FieldContent>
                          <FieldTitle>{m.label}</FieldTitle>
                        </FieldContent>
                      </Field>
                    </Field>
                  </FieldLabel>
                ))}
              </RadioGroup>
            </FieldSet>
            <Select id="appearance-font" label="Font" hint="Words: labels, names and headings." value={a.font} options={FONTS} onChange={(font) => appearance.set({ font })} />
            <Select id="appearance-figures" label="Figures font" hint="Numbers, prices and ids; always lined up in columns." value={a.figures} options={FIGURE_FONTS} onChange={(figures) => appearance.set({ figures })} />
            <Select id="appearance-text" label="Font size" hint="Text only; controls and rows keep their size. Normal is 12 px." value={a.textSize} options={TEXT_SIZES} onChange={(textSize) => appearance.set({ textSize })} />
            <TileField label="UI scale" hint="Everything: text, controls, rows and spacing." value={a.scale} options={SCALES} onChange={(scale) => appearance.set({ scale })} />
            <Select
              id="appearance-rows"
              label="Row size"
              hint="Table rows on every page (Ctrl −, Ctrl 0, Ctrl =)."
              value={density}
              options={ROW_SIZES}
              onChange={(v) => isDensity(v) && setDensity(v)}
            />
            <TileField label="Sidebar" hint="Ctrl B shows or hides it." value={sidebar.mode} options={SIDEBAR_MODES} onChange={sidebar.setMode} />
            <TileField label="Sidebar icons" hint="Where the group icons sit while the sidebar shows icons." value={railAlign} options={RAIL_ALIGNS} onChange={setRailAlign} />
          </FieldGroup>
        </ScrollArea>
      </SheetContent>
    </Sheet>
  )
}
