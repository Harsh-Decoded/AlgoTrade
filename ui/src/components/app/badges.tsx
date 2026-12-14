// Badges with the app's tones, wrapped over the stock shadcn Badge (components/ui stays as shadcn ships it): a state in
// words, the count over an icon button, and the trading mode.
import type { ComponentProps } from 'react'
import { Badge } from '@/components/ui/badge'
import type { TradingMode } from '@/lib/engine/types'
import { cn } from '@/lib/utils'

export type Tone = 'success' | 'warning' | 'destructive' | 'info' | 'accent' | 'neutral'

const SOFT: Record<Exclude<Tone, 'destructive' | 'neutral'>, string> = {
  success: 'border-transparent bg-success/12 text-success',
  warning: 'border-transparent bg-warning/12 text-warning',
  info: 'border-transparent bg-info/12 text-info',
  accent: 'border-transparent bg-primary/12 text-primary',
}

/** A state in words on its tone: success (up, listening), warning, destructive (down, rejected), info, accent, neutral. */
export function StatusBadge({ tone, className, ...props }: { tone: Tone } & ComponentProps<typeof Badge>) {
  if (tone === 'destructive') return <Badge variant="destructive" className={className} {...props} />
  if (tone === 'neutral') return <Badge variant="secondary" className={className} {...props} />
  return <Badge variant="outline" className={cn(SOFT[tone], className)} {...props} />
}

/** The small round count over an icon button's top-right corner: a solid fill. */
export function CountBadge({ count, tone }: { count: number; tone: 'destructive' | 'warning' }) {
  return (
    <Badge
      aria-hidden="true"
      className={cn(
        'absolute -top-0.5 -right-0.5 h-4 min-w-4 rounded-full border-transparent px-1 text-[10px] leading-none tabular-nums',
        tone === 'destructive' ? 'bg-destructive text-card' : 'bg-warning text-card',
      )}
    >
      {count > 99 ? '99+' : count}
    </Badge>
  )
}

const MODE_WORD: Record<TradingMode, string> = { paper: 'PAPER' }

/**
 * The trading mode in words (addendum F.1), always in the header: PAPER on the muted ground with a dashed edge
 * (decision 0020). LIVE, when it exists, takes the info colour that nothing else uses.
 */
export function ModeBadge({ mode, size = 'default', className, ...props }: { mode: TradingMode; size?: 'default' | 'sm' } & ComponentProps<typeof Badge>) {
  return (
    <Badge
      variant="outline"
      className={cn(
        'rounded-md border-[1.5px] border-dashed border-foreground/45 bg-muted font-semibold tracking-[0.08em] text-foreground',
        size === 'sm' ? 'h-5 px-2' : 'h-6 px-3',
        className,
      )}
      {...props}
    >
      {MODE_WORD[mode]}
    </Badge>
  )
}
