// Pieces the Connections pages share (approved previews of ALG-5): the page heading with its actions, a list of
// names and values, and the subscription meter. Colours only through the shadcn variables in globals.css.
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

/** The page's heading, a line under it, and its actions on the right. */
export function PageHeader({ title, description, actions }: { title: string; description: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex items-start gap-4">
      <div className="min-w-0">
        <h1 className="mb-0.5 text-lg leading-snug font-semibold">{title}</h1>
        <p className="text-muted-foreground">{description}</p>
      </div>
      {actions && <div className="ml-auto flex flex-none items-center gap-1.5">{actions}</div>}
    </div>
  )
}

/** One name and its value in KeyValues. */
export type KeyValue = { name: ReactNode; value: ReactNode }

/** Names and their values, two columns (a card's details). */
export function KeyValues({ rows, className }: { rows: KeyValue[]; className?: string }) {
  return (
    <dl className={cn('grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3.5 gap-y-1.5 px-4', className)}>
      {rows.map(({ name, value }, i) => (
        <div key={i} className="contents">
          <dt className="text-muted-foreground">{name}</dt>
          <dd className="flex min-w-0 flex-wrap items-center gap-1.5">{value}</dd>
        </div>
      ))}
    </dl>
  )
}

const pct = (n: number, max: number) => (max > 0 ? Math.min(100, Math.round((n / max) * 100)) : 0)

/**
 * Subscriptions against the key's limit: in use now (solid) and at the busiest (light). Amber past 85 % at the
 * busiest. Its meaning is also in words next to it (standard 17.7).
 */
export function Meter({ used, busiest, limit }: { used: number; busiest: number; limit: number }) {
  const near = limit > 0 && busiest / limit > 0.85
  return (
    <span
      aria-hidden="true"
      title={`${used} in use (dark); up to ${busiest} on the busiest day (light)`}
      className="relative block h-1.5 w-30 overflow-hidden rounded-full bg-muted"
    >
      <b className={cn('absolute inset-y-0 left-0', near ? 'bg-warning/40' : 'bg-primary/35')} style={{ width: `${pct(busiest, limit)}%` }} />
      <i className={cn('absolute inset-y-0 left-0', near ? 'bg-warning' : 'bg-primary')} style={{ width: `${pct(used, limit)}%` }} />
    </span>
  )
}
