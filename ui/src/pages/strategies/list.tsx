// The Strategies screen's list (approved preview, left column): every strategy with its candle length, its light and
// its instruments with the newest accepted message; retired strategies under their own heading, greyed. The DEMO
// strategy of a development build is marked.
import { Card, CardAction, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { StatusBadge } from '@/components/app/badges'
import { Lamp } from '@/components/app/lights'
import { listLamp, listLine, type LampContext } from '@/components/app/strategyWords'
import type { StrategyView } from '@/lib/engine/types'
import { cn } from '@/lib/utils'

function Item({ strategy, selected, ctx, onSelect }: { strategy: StrategyView; selected: boolean; ctx: LampContext; onSelect: (id: string) => void }) {
  const lamp = listLamp(strategy, ctx)
  return (
    <button
      type="button"
      aria-current={selected ? 'true' : undefined}
      onClick={() => onSelect(strategy.strategy_id)}
      className={cn(
        'mx-1.5 flex flex-col gap-0.5 rounded-lg px-2.5 py-2 text-left outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50',
        selected && 'bg-primary/10 shadow-[inset_3px_0_0_var(--primary)] hover:bg-primary/10',
        strategy.retired_at && 'opacity-60',
      )}
    >
      <span className="flex items-center gap-2">
        <span className="font-medium">{strategy.name}</span>
        {strategy.development && <StatusBadge tone="warning">Development</StatusBadge>}
        <span className="ml-auto font-mono text-xs text-muted-foreground">{strategy.candle_minutes} min</span>
      </span>
      <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
        {lamp && <Lamp {...lamp} />}
        <span>{listLine(strategy)}</span>
      </span>
    </button>
  )
}

export function StrategyList({ strategies, selected, ctx, onSelect }: { strategies: StrategyView[]; selected: string | null; ctx: LampContext; onSelect: (id: string) => void }) {
  const active = strategies.filter((s) => !s.retired_at)
  const retired = strategies.filter((s) => s.retired_at)
  return (
    <Card className="gap-2 pt-3.5 pb-2">
      <CardHeader className="px-3.5">
        <CardTitle>Strategies</CardTitle>
        <CardAction>
          <span className="font-mono text-muted-foreground" aria-label={`${active.length} in use`}>
            {active.length}
          </span>
        </CardAction>
      </CardHeader>
      <nav aria-label="Strategies" className="flex flex-col gap-0.5">
        {active.map((s) => (
          <Item key={s.strategy_id} strategy={s} selected={s.strategy_id === selected} ctx={ctx} onSelect={onSelect} />
        ))}
        {retired.length > 0 && (
          <>
            <div className="px-4 pt-2 pb-0.5 text-xs font-medium text-muted-foreground">Retired</div>
            {retired.map((s) => (
              <Item key={s.strategy_id} strategy={s} selected={s.strategy_id === selected} ctx={ctx} onSelect={onSelect} />
            ))}
          </>
        )}
      </nav>
    </Card>
  )
}

/** The list while the page opens. */
export function StrategyListSkeleton() {
  return (
    <Card className="gap-2 pt-3.5 pb-2" aria-busy="true" aria-label="Loading">
      <CardHeader className="px-3.5">
        <CardTitle>Strategies</CardTitle>
      </CardHeader>
      <div className="flex flex-col gap-3 px-4 py-1">
        {[42, 52, 36].map((w) => (
          <div key={w} className="flex flex-col gap-1.5">
            <Skeleton className="h-3" style={{ width: `${w}%` }} />
            <Skeleton className="h-2.5" style={{ width: `${w + 18}%` }} />
          </div>
        ))}
      </div>
    </Card>
  )
}
