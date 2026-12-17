// Running strategies' list (approved preview, left column): every run with its lots, its light in words and its P&L
// since start; stopped runs under their own heading, greyed, with when and why they stopped. While a run is Live, each
// run shows its own mode, PAPER or LIVE (brief ALG-9 G1, approved live preview); otherwise PAPER sits in the heading.
import { Card, CardAction, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { ModeBadge } from '@/components/app/badges'
import { Lamp } from '@/components/app/lights'
import { Pl } from '@/components/app/runParts'
import { lightTone, lotsWords } from '@/components/app/runWords'
import type { RunCard } from '@/lib/engine/types'
import { fmtShortDate, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'

const STOP_WHY: Record<string, string> = { by_owner: 'by you', max_loss: 'max loss' }

function Item({ card, selected, showMode, onSelect }: { card: RunCard; selected: boolean; showMode: boolean; onSelect: (runId: string) => void }) {
  const stopped = card.status === 'stopped'
  return (
    <button
      type="button"
      aria-current={selected ? 'true' : undefined}
      onClick={() => onSelect(card.run_id)}
      className={cn(
        'mx-1.5 flex flex-col gap-0.5 rounded-lg px-2.5 py-2 text-left outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50',
        selected && 'bg-primary/10 shadow-[inset_3px_0_0_var(--primary)] hover:bg-primary/10',
        stopped && 'opacity-60',
      )}
    >
      <span className="flex items-center gap-2">
        <span className="font-medium">{card.label}</span>
        <span className="ml-auto font-mono text-xs text-muted-foreground">{lotsWords(card.lots, null)}</span>
      </span>
      <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
        {showMode && <ModeBadge mode={card.mode} size="sm" />}
        {stopped ? (
          <span>
            Stopped {fmtShortDate(istDay(card.stopped_at))}
            {card.status_reason && STOP_WHY[card.status_reason] ? ` · ${STOP_WHY[card.status_reason]}` : ''}
          </span>
        ) : (
          <>
            <Lamp tone={lightTone(card.light.tone)} word={card.light.short} title={card.light.words} />
            {!card.money.unknown && card.money.since_start !== null && <Pl value={card.money.since_start} />}
          </>
        )}
      </span>
    </button>
  )
}

export function RunList({ runs, selected, onSelect }: { runs: RunCard[]; selected: string | null; onSelect: (runId: string) => void }) {
  const following = runs.filter((r) => r.status !== 'stopped')
  const stopped = runs.filter((r) => r.status === 'stopped')
  const showMode = runs.some((r) => r.mode === 'live')
  return (
    <Card className="gap-2 pt-3.5 pb-2">
      <CardHeader className="px-3.5">
        <CardTitle>Strategy runs</CardTitle>
        {!showMode && (
          <CardAction>
            <ModeBadge mode="paper" size="sm" />
          </CardAction>
        )}
      </CardHeader>
      <nav aria-label="Strategy runs" className="flex flex-col gap-0.5">
        {following.map((r) => (
          <Item key={r.run_id} card={r} selected={r.run_id === selected} showMode={showMode} onSelect={onSelect} />
        ))}
        {stopped.length > 0 && (
          <>
            <div className="px-4 pt-2 pb-0.5 text-xs font-medium text-muted-foreground">Stopped</div>
            {stopped.map((r) => (
              <Item key={r.run_id} card={r} selected={r.run_id === selected} showMode={showMode} onSelect={onSelect} />
            ))}
          </>
        )}
      </nav>
    </Card>
  )
}

/** The list while the page opens. */
export function RunListSkeleton() {
  return (
    <Card className="gap-2 pt-3.5 pb-2" aria-busy="true" aria-label="Loading">
      <CardHeader className="px-3.5">
        <CardTitle>Strategy runs</CardTitle>
      </CardHeader>
      <div className="flex flex-col gap-3 px-4 py-1">
        {[62, 54, 70].map((w) => (
          <div key={w} className="flex flex-col gap-1.5">
            <Skeleton className="h-3" style={{ width: `${w}%` }} />
            <Skeleton className="h-2.5" style={{ width: `${w - 18}%` }} />
          </div>
        ))}
      </div>
    </Card>
  )
}
