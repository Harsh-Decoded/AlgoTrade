// The Dashboard's strategy runs (brief ALG-8 rule I7, PICK 35; approved preview docs/design/screens/dashboard): the
// setup checklist of flow A3 until all six steps are done, every run that is not stopped with its light, position, P&L
// today and since start and its next step; today's P&L, paper and live apart (brief ALG-9 G5); today's schedule; and
// the banner of a client account whose runs wait for today's login. P&L is before charges. Drawn from plain values,
// so every state can be tested.
import { ChartCandlestickIcon, ChartLineIcon, CirclePlusIcon, ListIcon, LogInIcon, WebhookIcon, WorkflowIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge } from '@/components/app/badges'
import { CheckList, type CheckRow } from '@/components/app/checklist'
import { liveRuns, runNextWords, stoppedRunsWords, todayTotal, type LoginNeeded, type ScheduleRow } from '@/components/app/dashboardWords'
import { Lamp } from '@/components/app/lights'
import { Pl } from '@/components/app/runParts'
import { lightTone, positionWords, rupees } from '@/components/app/runWords'
import { setupProgressWords, type SetupKey, type SetupStep } from '@/components/app/setupWords'
import { WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { LedgerCard, RunCard } from '@/lib/engine/types'
import { fmtHm, fmtInt, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'

const STEP_BUTTON: Record<SetupKey, { label: string; icon: typeof ListIcon } | undefined> = {
  market_data: { label: 'Market Data', icon: ChartLineIcon },
  list: { label: 'Instruments', icon: ListIcon },
  alerts: { label: 'TradingView alerts', icon: WebhookIcon },
  strategy: { label: 'Strategies', icon: WorkflowIcon },
  login: { label: 'Log in', icon: LogInIcon },
  first_run: { label: 'New strategy run', icon: CirclePlusIcon },
  market: undefined,
  paper_money: undefined,
}

/** "Set up AlgoTrade": the six steps, each with the button that does it while it is still to do. */
export function SetupCard({ steps, onStep }: { steps: SetupStep[]; onStep: (key: SetupKey) => void }) {
  const rows: CheckRow[] = steps.map((s) => {
    const button = STEP_BUTTON[s.key]
    return {
      key: s.key,
      done: s.done,
      words: s.words,
      action:
        s.done || !button ? undefined : (
          <Button size="sm" variant="outline" onClick={() => onStep(s.key)}>
            <button.icon data-icon="inline-start" />
            {button.label}
          </Button>
        ),
    }
  })
  return (
    <Card className="gap-2">
      <CardHeader>
        <CardTitle className="text-sm">Set up {brand.product}</CardTitle>
        <CardDescription>{setupProgressWords(steps)}</CardDescription>
      </CardHeader>
      <CardContent>
        <CheckList rows={rows} />
      </CardContent>
    </Card>
  )
}

/** A client account whose runs wait for its login (approved preview "Before the open"). */
export function LoginBanner({ needed, onLogIn }: { needed: LoginNeeded; onLogIn: () => void }) {
  return (
    <WarningAlert role="status" className="sm:pr-56">
      <LogInIcon />
      <AlertTitle>{needed.title}</AlertTitle>
      <AlertDescription>{needed.body}</AlertDescription>
      <AlertAction>
        <Button size="sm" onClick={onLogIn}>
          <LogInIcon data-icon="inline-start" />
          Log in to {needed.name}
        </Button>
      </AlertAction>
    </WarningAlert>
  )
}

export type RunsCardProps = {
  runs: RunCard[]
  today: string
  /** new orders and rolls are stopped: a roll at its time squares off instead (rule F5) */
  rollsStopped: boolean
  onOpen: (runId: string) => void
  onNew: () => void
}

/** "Strategy runs": every run that is not stopped, each opening on Running strategies. */
export function RunsCard({ runs, today, rollsStopped, onOpen, onNew }: RunsCardProps) {
  const live = liveRuns(runs)
  const stopped = stoppedRunsWords(runs)
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Strategy runs</CardTitle>
        <CardDescription>Every run that is not stopped. P&amp;L before charges.</CardDescription>
        <CardAction>
          <Button size="sm" variant="outline" onClick={onNew}>
            <CirclePlusIcon data-icon="inline-start" />
            New strategy run
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="px-0">
        {live.length === 0 ? (
          <Empty className="gap-3 py-5">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <ChartCandlestickIcon />
              </EmptyMedia>
              <EmptyTitle>{runs.length ? 'No run is following now' : 'No strategy runs yet'}</EmptyTitle>
              <EmptyDescription>A run follows one strategy’s alerts on one instrument for one client account, on paper.</EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button onClick={onNew}>
                <CirclePlusIcon data-icon="inline-start" />
                New strategy run
              </Button>
            </EmptyContent>
          </Empty>
        ) : (
          <Table aria-label="Strategy runs that are not stopped">
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className="pl-4 text-muted-foreground">Run</TableHead>
                <TableHead className="text-muted-foreground">State</TableHead>
                <TableHead className="text-muted-foreground">Position</TableHead>
                <TableHead className="text-right text-muted-foreground">Today</TableHead>
                <TableHead className="text-right text-muted-foreground">Since start</TableHead>
                <TableHead className="pr-4 text-muted-foreground">Next</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {live.map((run) => (
                <TableRow key={run.run_id}>
                  <TableCell className="pl-4">
                    <span className="flex items-center gap-1.5">
                      <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed font-medium text-foreground" onClick={() => onOpen(run.run_id)}>
                        {run.label}
                      </Button>
                      <ModeBadge mode={run.mode} size="sm" />
                    </span>
                  </TableCell>
                  <TableCell>
                    <Lamp tone={lightTone(run.light.tone)} word={run.light.short} title={run.light.words} />
                  </TableCell>
                  <TableCell className="font-mono">{positionWords(run)}</TableCell>
                  <TableCell className="text-right">
                    <Pl value={run.money.unknown ? null : run.money.today} />
                  </TableCell>
                  <TableCell className="text-right">
                    <Pl value={run.money.unknown ? null : run.money.since_start} />
                  </TableCell>
                  <TableCell className="pr-4">{runNextWords(run, today, rollsStopped)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
        {stopped && <p className="border-t px-4 pt-2.5 pb-2 text-muted-foreground">{stopped}</p>}
      </CardContent>
    </Card>
  )
}

/**
 * "Today's P&L" (brief ALG-9 G5; approved live preview): paper runs and live runs on lines of their own, never added
 * together, before charges, with the paper money still available on the account. A run that went live today counts
 * from then.
 */
export function TodayCard({ runs, ledger, today }: { runs: RunCard[]; ledger: LedgerCard | null; today: string }) {
  const paper = runs.filter((r) => r.mode === 'paper')
  const live = runs.filter((r) => r.mode === 'live')
  const liveAccounts = [...new Set(live.map((r) => r.account_name))].join(', ')
  const wentLive = live.filter((r) => istDay(r.started_at) === today)
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Today’s P&amp;L</CardTitle>
        <CardDescription>Before charges. Paper and live are never added together.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-2">
        <div className="grid grid-cols-[minmax(0,1fr)_auto] items-baseline gap-x-3 gap-y-1.5">
          <span className="flex items-center gap-1.5">
            <ModeBadge mode="paper" size="sm" />
            <span className="text-muted-foreground">{runsCount(paper.length)}</span>
          </span>
          <Pl value={paper.length ? todayTotal(paper) : '0'} className="text-xl font-semibold" />
          {live.length > 0 && (
            <>
              <span className="flex items-center gap-1.5">
                <ModeBadge mode="live" size="sm" />
                <span className="text-muted-foreground">
                  {runsCount(live.length)} · {liveAccounts} at the broker
                </span>
              </span>
              <Pl value={todayTotal(live)} className="text-xl font-semibold" />
            </>
          )}
        </div>
        <p className="text-muted-foreground">
          Since start now, minus at the last market close.
          {wentLive.map((r) => ` ${r.label} went live at ${fmtHm(r.started_at)} today, so its day starts there.`).join('')}
          {ledger?.period && ledger.available !== null && ` On paper, ${ledger.account_name}: ${rupees(ledger.available)} available.`}
        </p>
      </CardContent>
    </Card>
  )
}

/** "1 run", "2 runs". */
const runsCount = (n: number) => `${fmtInt(n)} ${n === 1 ? 'run' : 'runs'}`

/** "Today's schedule": every run's timed actions still to come, IST. */
export function ScheduleCard({ rows, hasRuns }: { rows: ScheduleRow[]; hasRuns: boolean }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Today’s schedule</CardTitle>
        <CardDescription>Every run, IST</CardDescription>
      </CardHeader>
      <CardContent>
        {rows.length === 0 ? (
          <p className="text-muted-foreground">{hasRuns ? 'Nothing scheduled.' : 'Nothing scheduled: no runs yet.'}</p>
        ) : (
          <ul className="flex flex-col">
            {rows.map((row) => (
              <li key={row.key} className="grid grid-cols-[4.75rem_minmax(0,1fr)] gap-2 border-t py-1.5 first:border-t-0">
                <span className={cn('font-mono', row.waits && 'text-warning')}>{row.time}</span>
                <span>{row.words}</span>
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  )
}
