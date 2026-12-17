// Badges with the app's tones, wrapped over the stock shadcn Badge (components/ui stays as shadcn ships it): a state in
// words, the count over an icon button, and the trading mode. LIVE takes the info colour (purple), which the app uses
// for nothing else (decision 0020; brief ALG-9 A4): its buttons and words share it.
import type { ComponentProps, ReactNode } from 'react'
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

const MODE_WORD: Record<TradingMode, string> = { paper: 'PAPER', live: 'LIVE' }
const MODE_TITLE: Record<TradingMode, string> = {
  paper: 'Paper: orders are simulated in the paper ledger; none goes to the broker',
  live: 'Live: real orders at the broker',
}

/** A button for an action that sends real orders, or turns live trading on: solid purple (brief ALG-9 A4). */
export const LIVE_BUTTON = 'border-transparent bg-info text-info-foreground hover:bg-info/85 hover:text-info-foreground'
/** Words about live orders, in the live colour: "Real orders at the broker for CLIENT-04." */
export const LIVE_TEXT = 'font-medium text-info'
/** A segmented choice of Live, pressed in the live colour (a run's Mode; the records screens' Mode filter, 9b A2). */
export const LIVE_PRESSED = 'aria-pressed:bg-info! aria-pressed:text-info-foreground!'

/** The purple bar at the top of a confirmation that sends real orders: LIVE and to whom (addendum F.4). */
export function LiveBar({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center gap-2 rounded-lg border border-info/40 bg-info/10 px-2.5 py-2 text-foreground">
      <ModeBadge mode="live" size="sm" />
      <span>{children}</span>
    </div>
  )
}

/**
 * The trading mode in words (addendum F.1), always in the header: PAPER on the muted ground with a dashed edge
 * (decision 0020); LIVE solid in the info colour that nothing else uses.
 */
export function ModeBadge({ mode, size = 'default', className, ...props }: { mode: TradingMode; size?: 'default' | 'sm' | 'xs' } & ComponentProps<typeof Badge>) {
  return (
    <Badge
      variant="outline"
      title={MODE_TITLE[mode]}
      className={cn(
        'rounded-md font-semibold tracking-[0.08em]',
        mode === 'live' ? 'border-[1.5px] border-info bg-info text-info-foreground' : 'border-[1.5px] border-dashed border-foreground/45 bg-muted text-foreground',
        size === 'sm' && 'h-5 px-2',
        // a row's or a total's badge on the records screens (9b A1)
        size === 'xs' && 'h-[17px] rounded-[4px] border-[1px] px-[5px] text-[9.5px] tracking-[0.06em]',
        size === 'default' && 'h-6 px-3',
        className,
      )}
      {...props}
    >
      {MODE_WORD[mode]}
    </Badge>
  )
}
