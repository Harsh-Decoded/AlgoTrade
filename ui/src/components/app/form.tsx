// Form helpers on stock shadcn components: the tile picker (Appearance's UI scale and sidebar choices).
import { FieldDescription, FieldLegend, FieldSet } from '@/components/ui/field'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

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
