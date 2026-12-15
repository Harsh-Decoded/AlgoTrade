// Check now (rule H3, approved dialog docs/design/screens/market-data/2026-12-15_v2_check-now_preview.html): opens from
// the page header and runs every Market Data check at once: session, stream, subscriptions, last tick, today's list,
// trading calendar and PC clock, each with Pass, Warning, Fail or Not checked and what it found. Nothing is sent to the
// exchange; the session check asks the server for one NIFTY 50 price.
import type { ReactNode } from 'react'
import { CircleCheckBigIcon, CircleDashedIcon, CircleXIcon, LoaderCircleIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Skeleton } from '@/components/ui/skeleton'
import { StatusBadge } from '@/components/app/badges'
import { boldParts, checkBadge, checkSummary, tookWords } from '@/components/app/marketWords'
import { EngineError } from '@/lib/engine/api'
import type { CheckReport, MdCheckState } from '@/lib/engine/types'
import { cn } from '@/lib/utils'

/** One run of the checks: running, its report, or why it could not run. */
export type CheckRun = { state: 'checking' } | { state: 'done'; report: CheckReport } | { state: 'failed'; error: unknown }

/** The checks in the order the report lists them, named while they run. */
const NAMES = ['Session', 'Stream', 'Subscriptions', 'Last tick', 'Today’s list', 'Trading calendar', 'PC clock']

const ICON: Record<MdCheckState, ReactNode> = {
  pass: <CircleCheckBigIcon className="text-success" />,
  warning: <TriangleAlertIcon className="text-warning" />,
  fail: <CircleXIcon className="text-destructive" />,
  not_checked: <CircleDashedIcon className="text-muted-foreground" />,
}

/** Icon, name, badge and detail columns (approved dialog); each check is a row of the grid. */
const ROWS = 'grid grid-cols-[1.375rem_8rem_5.5rem_1fr] border-t'
const ITEM = 'col-span-4 grid grid-cols-subgrid border-b [&>*]:px-1 [&>*]:py-1.5 [&>div]:flex [&>div]:items-start [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:shrink-0'

function Detail({ text }: { text: string }) {
  return (
    <p className="text-muted-foreground tabular-nums">
      {boldParts(text).map((p, i) => (p.bold ? <b key={i} className="font-medium text-foreground">{p.text}</b> : <span key={i}>{p.text}</span>))}
    </p>
  )
}

/** The dialog's body for a run: a row per check, skeleton rows while checking, or why it could not run. */
export function CheckBody({ run }: { run: CheckRun }) {
  if (run.state === 'failed') {
    const trace = run.error instanceof EngineError ? run.error.problem.trace_id : null
    const words = run.error instanceof Error ? run.error.message : String(run.error)
    return (
      <div role="alert" className="flex gap-2 rounded-lg border px-3 py-2.5 [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:shrink-0">
        <CircleXIcon className="text-destructive" />
        <div>
          <div className="font-semibold">Could not run the checks</div>
          <div className="text-muted-foreground">
            {words}
            {trace && (
              <>
                {' '}
                Trace id <span className="font-mono">{trace}</span>
              </>
            )}
          </div>
        </div>
      </div>
    )
  }
  if (run.state === 'checking')
    return (
      <div role="list" aria-busy="true" aria-label="Market Data checks" className={ROWS}>
        {NAMES.map((name) => (
          <div key={name} role="listitem" className={ITEM}>
            <div className="text-muted-foreground">
              <LoaderCircleIcon className="motion-safe:animate-spin" aria-hidden="true" />
            </div>
            <div className="font-medium">{name}</div>
            <div>
              <StatusBadge tone="neutral">Checking</StatusBadge>
            </div>
            <div>
              <Skeleton className="mt-1 h-2.5 w-3/4" />
            </div>
          </div>
        ))}
      </div>
    )
  return (
    <div role="list" aria-label="Market Data checks" className={ROWS}>
      {run.report.checks.map((c) => {
        const badge = checkBadge(c.state)
        return (
          <div key={c.code} role="listitem" className={ITEM}>
            <div aria-hidden="true">{ICON[c.state]}</div>
            <div className="font-medium">{c.title}</div>
            <div>
              <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
            </div>
            <Detail text={c.detail} />
          </div>
        )
      })}
    </div>
  )
}

export function CheckDialog({ run, onClose, onRunAgain }: { run: CheckRun | null; onClose: () => void; onRunAgain: () => void }) {
  const summary = run?.state === 'done' ? checkSummary(run.report) : run?.state === 'checking' ? 'Checking now…' : null
  return (
    <Dialog open={run !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-xl" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Market Data checks</DialogTitle>
          {summary && <DialogDescription aria-live="polite">{summary}</DialogDescription>}
        </DialogHeader>
        {run && <CheckBody run={run} />}
        <DialogFooter className="items-center sm:justify-start">
          <span className={cn('text-muted-foreground', run?.state !== 'done' && 'invisible')}>{run?.state === 'done' ? tookWords(run.report.took_ms) : ' '}</span>
          <span className="flex-1" />
          <DialogClose render={<Button variant="outline" />}>Close</DialogClose>
          <Button disabled={run?.state === 'checking'} onClick={onRunAgain}>
            Run again
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
