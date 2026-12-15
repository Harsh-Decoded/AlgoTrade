// Form helpers on stock shadcn components: the tile picker (Appearance's UI scale and sidebar choices). And a checkbox
// (Base UI's, drawn like the stock radio items, since the stock set has no checkbox yet): on its own, or with its words
// in a small bordered chip (the sides a strategy sends).
import type { ReactNode } from 'react'
import { Checkbox as CheckboxPrimitive } from '@base-ui/react/checkbox'
import { CheckIcon } from 'lucide-react'
import { FieldDescription, FieldLegend, FieldSet } from '@/components/ui/field'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { cn } from '@/lib/utils'

/** A choice of a few options shown side by side as tiles (one always picked). */
export function TileField<T extends string>({ label, hint, value, options, onChange }: { label: string; hint?: string; value: T; options: readonly { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <FieldSet>
      <FieldLegend variant="label">{label}</FieldLegend>
      <ToggleGroup
        spacing={0.5}
        aria-label={label}
        value={[value]}
        onValueChange={(v: string[]) => v[0] !== undefined && onChange(v[0] as T)}
        className="w-full rounded-lg bg-foreground/6 p-0.5"
      >
        {options.map((o) => (
          <ToggleGroupItem
            key={o.value}
            value={o.value}
            className="flex-1 text-muted-foreground hover:bg-foreground/8 hover:text-foreground aria-pressed:bg-primary aria-pressed:font-medium aria-pressed:text-primary-foreground aria-pressed:hover:bg-primary aria-pressed:hover:text-primary-foreground"
          >
            {o.label}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </FieldSet>
  )
}

/** A checkbox on its own (Base UI's), for a label written around it; the stock set has no checkbox yet. */
export function Checkbox({
  checked,
  onChange,
  disabled,
  invalid,
  id,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean
  invalid?: boolean
  id?: string
}) {
  return (
    <CheckboxPrimitive.Root
      id={id}
      checked={checked}
      disabled={disabled}
      aria-invalid={invalid || undefined}
      onCheckedChange={(v: boolean) => onChange(v)}
      className="flex size-4 shrink-0 items-center justify-center rounded-[4px] border border-input outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 dark:bg-input/30 data-checked:border-primary data-checked:bg-primary data-checked:text-primary-foreground"
    >
      <CheckboxPrimitive.Indicator className="flex data-unchecked:hidden">
        <CheckIcon className="size-3.5" />
      </CheckboxPrimitive.Indicator>
    </CheckboxPrimitive.Root>
  )
}

/** A checkbox labelled by the words beside it, in a chip that is tinted while ticked; clicking the words ticks it too. */
export function CheckboxLabel({ checked, onChange, disabled, invalid, children }: { checked: boolean; onChange: (checked: boolean) => void; disabled?: boolean; invalid?: boolean; children: ReactNode }) {
  return (
    <label className={cn('inline-flex h-7 items-center gap-1.5 rounded-md border pr-2.5 pl-2 select-none has-disabled:opacity-50', checked && 'border-primary/60 bg-primary/6')}>
      <Checkbox checked={checked} onChange={onChange} disabled={disabled} invalid={invalid} />
      {children}
    </label>
  )
}
