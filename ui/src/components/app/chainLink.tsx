// A decision number that opens its whole chain on Logs and alerts > Event log (brief ALG-8c rule C4, PICK 67): on the
// run card's event log, Trade history, TradingView alerts (Received), the Dashboard and the status bar. Orders and
// Trades keep their numbers filtering their own rows, with "Whole chain" beside. The screen opens the address
// (`chainHref`) with the workspace, as it opens a run.
import { ListTreeIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { decisionRef } from '@/lib/engine/words'
import { cn } from '@/lib/utils'

/** The Event log's address for a decision's chain. */
export const chainHref = (decisionId: number) => `/logs?decision=${decisionId}`

/** "D-5092", a link to its chain. */
export function ChainLink({ id, className, onOpen }: { id: number; className?: string; onOpen: (id: number) => void }) {
  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation()
        onOpen(id)
      }}
      title={`Open the whole chain of ${decisionRef(id)}`}
      className={cn('rounded-sm font-mono text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30', className)}
    >
      {decisionRef(id)}
    </button>
  )
}

/** "Whole chain" beside a decision number that filters its own screen (Orders, Trades). */
export function WholeChainButton({ id, onOpen }: { id: number; onOpen: (id: number) => void }) {
  return (
    <Button size="sm" variant="outline" onClick={() => onOpen(id)} title={`Open the whole chain of ${decisionRef(id)} on Logs and alerts`}>
      <ListTreeIcon data-icon="inline-start" />
      Whole chain
    </Button>
  )
}
