// The Event log tab (brief ALG-8c C1 to C3; approved preview docs/design/screens/logs-and-alerts): on the left one IST
// day's decisions, newest first, with what started each, its run, what was decided and how it ended; the messages with
// nothing to do are hidden and counted, and a switch shows them. A day picker, a run filter and a box to go to a number
// (5092 or D-5092). On the right the picked decision's whole chain (chain.tsx).
import { useState } from 'react'
import { EyeOffIcon, SearchIcon } from 'lucide-react'
import { Card } from '@/components/ui/card'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { StatusBadge } from '@/components/app/badges'
import { DayPicker, Pager, RunFilter } from '@/components/app/records'
import { ErrorState } from '@/components/app/states'
import { EngineError } from '@/lib/engine/api'
import type { DecisionChain, DecisionLine, DecisionsPage, RunName } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtInt } from '@/lib/format'
import { cn } from '@/lib/utils'
import { ChainCard } from './chain'
import { decisionOutcome, decisionWhat, hiddenNote, nothingToDoSwitch, parseDecisionNumber, runsWords, triggerWords } from './logWords'

function DecisionItem({ line, picked, onPick }: { line: DecisionLine; picked: boolean; onPick: (id: number) => void }) {
  const outcome = decisionOutcome(line)
  const runs = runsWords(line)
  return (
    <li>
      <button
        type="button"
        aria-pressed={picked}
        onClick={() => onPick(line.decision_id)}
        className={cn(
          'mx-1.5 flex w-[calc(100%-0.75rem)] flex-col gap-0.5 rounded-lg px-3 py-2 text-left outline-none hover:bg-muted/60 focus-visible:ring-2 focus-visible:ring-ring/40',
          picked && 'bg-primary/10 shadow-[inset_3px_0_0_var(--primary)] hover:bg-primary/10',
        )}
      >
        <span className="flex items-center gap-2">
          <span className="font-mono font-medium">{decisionRef(line.decision_id)}</span>
          <StatusBadge tone={outcome.tone}>{outcome.word}</StatusBadge>
          <span className="ml-auto font-mono text-[11px] text-muted-foreground">{fmtClockMs(line.at)}</span>
        </span>
        <span className="text-[11.5px] text-muted-foreground">
          {triggerWords(line.trigger)}
          {runs && ` · ${runs}`}
        </span>
        <span>{decisionWhat(line)}</span>
      </button>
    </li>
  )
}

function ListSkeleton({ rows }: { rows: number }) {
  return (
    <div className="flex flex-col gap-3 px-4 pt-2 pb-4" aria-busy="true" aria-label="Loading">
      {Array.from({ length: rows }, (_, i) => (
        <Skeleton key={i} className="h-2.5" style={{ width: `${[96, 88, 92, 60, 94, 86][i % 6]}%` }} />
      ))}
    </div>
  )
}

/** A number with no decision: trying again would not help. */
const isNotFound = (error: unknown) => error instanceof EngineError && error.problem.code === 'records.decision_not_found'

export type EventLogTabProps = {
  page?: DecisionsPage
  listError: unknown
  chain?: DecisionChain
  chainError: unknown
  /** the picked decision; the newest of the list when none was picked */
  picked: number | null
  day: string
  days: string[]
  today: string
  runs: RunName[]
  runId: string | null
  showAll: boolean
  onDay: (day: string) => void
  onRun: (runId: string | null) => void
  onShowAll: (showAll: boolean) => void
  onPick: (decisionId: number) => void
  onPage: (page: number) => void
  onLink: (href: string) => void
  onOrders: (decisionId: number, day: string, runId: string | null) => void
  onRetry: () => void
  onRetryChain: () => void
}

/** The box that goes to a number: Enter goes, a word that is not one says so. */
function GoTo({ onPick }: { onPick: (id: number) => void }) {
  const [text, setText] = useState('')
  const [wrong, setWrong] = useState(false)
  return (
    <form
      className="flex items-center gap-1.5"
      onSubmit={(e) => {
        e.preventDefault()
        const n = parseDecisionNumber(text)
        setWrong(n === null)
        if (n !== null) onPick(n)
      }}
    >
      <InputGroup className="h-7.5 w-64">
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
        <InputGroupInput aria-label="Go to a decision number" placeholder="Go to a number, such as 5092" value={text} aria-invalid={wrong} onChange={(e) => setText(e.target.value)} />
      </InputGroup>
      {wrong && <span className="text-destructive">Type a decision number, such as 5092 or D-5092.</span>}
    </form>
  )
}

export function EventLogTab(props: EventLogTabProps) {
  const { page, listError, chain, chainError, picked, day, days, today, runs, runId, showAll } = props
  const hidden = page?.nothing_to_do ?? 0
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center gap-2 px-4">
        <DayPicker days={days} value={day} today={today} onChange={props.onDay} />
        <RunFilter runs={runs} value={runId} onChange={props.onRun} />
        <GoTo onPick={props.onPick} />
        <label className="inline-flex items-center gap-1.5 text-muted-foreground">
          <Switch size="sm" checked={showAll} onCheckedChange={(on) => props.onShowAll(on)} />
          {nothingToDoSwitch(page ? hidden : null)}
        </label>
      </div>
      <div className="grid items-start gap-4 px-4 pb-4 lg:grid-cols-[21rem_minmax(0,1fr)]">
        <Card className="gap-1 pt-3 pb-1">
          <div className="px-4 pb-1 font-medium">The day’s decisions, newest first</div>
          {!page && !listError && <ListSkeleton rows={6} />}
          {!page && listError !== null && listError !== undefined && <ErrorState error={listError} what="Could not read the day’s decisions" onRetry={props.onRetry} className="mx-3 mb-3 w-auto" />}
          {page && page.rows.length === 0 && (
            <p className="px-4 py-3 text-muted-foreground">
              {page.nothing_to_do > 0 && !showAll ? 'Only messages with nothing to do so far.' : 'No decisions on this day. Decisions show here as messages arrive and timers come due.'}
            </p>
          )}
          {page && page.rows.length > 0 && (
            <ul className="flex flex-col" aria-label="The day’s decisions">
              {page.rows.map((line) => (
                <DecisionItem key={line.decision_id} line={line} picked={line.decision_id === picked} onPick={props.onPick} />
              ))}
            </ul>
          )}
          {page && hidden > 0 && !showAll && (
            <p className="mx-3 mt-1.5 mb-2.5 flex items-start gap-1.5 rounded-lg border border-dashed px-2.5 py-2 text-[11.5px] text-muted-foreground">
              <EyeOffIcon aria-hidden="true" className="mt-px size-3.5 flex-none" />
              {hiddenNote(hidden)}
            </p>
          )}
          {page && showAll && page.total > 0 && (
            <p className="mx-3 mt-1.5 mb-2.5 rounded-lg border border-dashed px-2.5 py-2 text-[11.5px] text-muted-foreground">
              Showing every decision of the day: {fmtInt(page.total)} in all, newest first, 100 a page.
            </p>
          )}
          {page && page.total > page.page_rows && <Pager page={page.page} pageRows={page.page_rows} total={page.total} onPage={props.onPage} />}
        </Card>
        <div className="min-w-0">
          {picked === null && page && <p className="rounded-xl border border-dashed px-4 py-6 text-center text-muted-foreground">Pick a decision on the left, or go to its number.</p>}
          {picked !== null && !chain && !chainError && (
            <Card className="py-3">
              <ListSkeleton rows={9} />
            </Card>
          )}
          {picked !== null && chainError !== null && chainError !== undefined && (
            <ErrorState error={chainError} what={`Could not show ${decisionRef(picked)}`} onRetry={isNotFound(chainError) ? undefined : props.onRetryChain} className="w-auto" />
          )}
          {chain && !chainError && <ChainCard chain={chain} onPick={props.onPick} onLink={props.onLink} onOrders={props.onOrders} />}
        </div>
      </div>
    </div>
  )
}
