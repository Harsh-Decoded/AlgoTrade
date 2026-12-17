// The runs a confirmation acts on (Stop new orders, Allow new orders, Square off everything, Quit, Turn off live
// trading), each with its mode, what it holds and where.
import type { RunCard } from '@/lib/engine/types'
import { ModeBadge } from './badges'
import { runLineWords } from './runWords'

/** The runs a confirmation acts on, each with what it holds and where. */
export function RunsList({ runs }: { runs: RunCard[] }) {
  return (
    <ul className="flex max-h-48 flex-col overflow-y-auto rounded-lg border text-foreground" aria-label="Runs">
      {runs.map((card) => {
        const line = runLineWords(card)
        return (
          <li key={card.run_id} className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-2.5 gap-y-0.5 border-t px-2.5 py-1.5 first:border-t-0">
            <span className="flex min-w-0 items-center gap-1.5">
              <span className="truncate font-medium">{card.label}</span>
              <ModeBadge mode={card.mode} size="sm" />
            </span>
            <span className="font-mono">{line.holds}</span>
            <span className="col-span-2 text-xs text-muted-foreground">{line.where}</span>
          </li>
        )
      })}
    </ul>
  )
}
