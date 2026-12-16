// Small pieces the strategy runs screens share (brief ALG-8 part 8a: Running strategies, Paper trading, the Dashboard):
// a signed amount of P&L in its colour, or "unknown" when it is not known (rule E6); the side as the plan writes it; and
// the side of a contract. Colour is never the only sign: P&L carries its sign, sides their words (standard 17.7).
import { signedRupees, sideTitle } from './runWords'
import { cn } from '@/lib/utils'

/** A signed amount in its colour; "unknown" in words when it is not known (rule E6). */
export function Pl({ value, className }: { value: string | null; className?: string }) {
  if (value === null) return <span className={cn('text-muted-foreground', className)}>unknown</span>
  const pl = signedRupees(value)
  return <span className={cn('font-mono tabular-nums', pl.tone === 'pos' && 'text-success', pl.tone === 'neg' && 'text-destructive', className)}>{pl.text}</span>
}

/** The side as the plan writes it, in its colour (Long green, Short red, Flat plain). */
export function SideText({ side, className }: { side: string | null; className?: string }) {
  if (side === null) return <span className={cn('text-muted-foreground', className)}>None yet</span>
  return <span className={cn('font-medium', side === 'long' && 'text-success', side === 'short' && 'text-destructive', className)}>{sideTitle(side)}</span>
}

/** "Bought" in green, "Sold" in red: the side of a contract. */
export function OrderSide({ side }: { side: 'bought' | 'sold' }) {
  return <span className={side === 'bought' ? 'text-success' : 'text-destructive'}>{side === 'bought' ? 'Bought' : 'Sold'}</span>
}
