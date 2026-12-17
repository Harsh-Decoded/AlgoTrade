// Segmented control: a small button group that picks one of a few views. Used by the
// Instruments list (exchange filter), the Market Data option window (picked instrument), Add strategy (where the
// rules run, with the later choice shown but disabled) and a run's Mode (Live pressed in the live colour).
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

const SEGMENTED =
  'rounded-md border bg-card p-0.5 [&_[data-slot=toggle-group-item]]:h-6 [&_[data-slot=toggle-group-item]]:px-2.5 [&_[data-slot=toggle-group-item]]:text-muted-foreground [&_[data-slot=toggle-group-item][aria-pressed=true]]:bg-muted [&_[data-slot=toggle-group-item][aria-pressed=true]]:font-medium [&_[data-slot=toggle-group-item][aria-pressed=true]]:text-foreground'

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string
  value: T
  /** `className` styles one choice, such as Live in the live colour while pressed */
  options: { value: T; label: string; disabled?: boolean; title?: string; className?: string }[]
  onChange: (v: T) => void
}) {
  return (
    <ToggleGroup
      aria-label={label}
      value={[value]}
      onValueChange={(v: string[]) => v[0] !== undefined && onChange(v[0] as T)}
      spacing={0.5}
      className={SEGMENTED}
    >
      {options.map((o) => (
        <ToggleGroupItem key={o.value} value={o.value} disabled={o.disabled} title={o.title} className={o.className}>
          {o.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
