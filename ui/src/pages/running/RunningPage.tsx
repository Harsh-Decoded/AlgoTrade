// Running strategies (brief ALG-8 I1-I5, F1-F4; approved preview docs/design/screens/running-strategies): every run
// on the left, stopped ones under their own heading; the picked run on the right with its banner when something needs
// saying, the Signal, Money and Scheduled cards, the position from the paper ledger and the event log. Pause signals,
// Modify, Stop & square off and Check positions ask first; Resume does not (F1). A run is picked from the URL
// ("/running?run=…", from New strategy run and the records screens; "&check=1" from Positions also opens its Check
// positions) or by a click; the first run otherwise.
import { useEffect, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { ChartCandlestickIcon, CirclePlusIcon, DatabaseIcon, LogInIcon, RadioIcon, UsersIcon, WalletIcon, WorkflowIcon } from 'lucide-react'
import { AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { ModeBadge } from '@/components/app/badges'
import { chainHref } from '@/components/app/chainLink'
import { CheckList, type CheckRow } from '@/components/app/checklist'
import { PageHeader } from '@/components/app/data'
import { runBanner } from '@/components/app/runWords'
import { firstRunSteps, type SetupStep } from '@/components/app/setupWords'
import { ErrorState } from '@/components/app/states'
import { NewOrdersStoppedBanner } from '@/components/app/newOrdersBanner'
import { DangerAlert } from '@/components/app/surfaces'
import { useNow } from '@/hooks/use-now'
import { useToday } from '@/hooks/use-today'
import { failed, logIn } from '@/lib/accountDialog'
import { brand } from '@/lib/brand'
import { linkedAccounts, useAccounts } from '@/lib/engine/accounts'
import { engine } from '@/lib/engine/api'
import { useHealth } from '@/lib/engine/health'
import { useMarketData } from '@/lib/engine/marketData'
import { useRunDetail, useRuns } from '@/lib/engine/runs'
import { useSetupFacts } from '@/lib/engine/setup'
import { useStrategies } from '@/lib/engine/strategies'
import type { EventView, RunCard, RunsPublished } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'
import { runsDialog } from '@/lib/runsDialog'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { BrokerMatchBar, DetailHead, DetailSkeleton, EventLogCard, MoneyCard, PositionCard, RunBanner, ScheduleCard, SignalCard, type RunActions } from './detail'
import { CheckPositionsDialog, PauseDialog, StopDialog } from './dialogs'
import { RunList, RunListSkeleton } from './list'
import { ModifyDialog } from './ModifyDialog'

/** This page's path; typed as a plain path like every page open (the router has one route for all pages). */
const PAGE_PATH: string = '/running'

/** The picked run: the URL's or the operator's pick while it exists, else the first in the list. */
export function pickedRun(published: RunsPublished | undefined, selected: string | null): RunCard | null {
  if (!published) return null
  return published.runs.find((r) => r.run_id === selected) ?? published.runs[0] ?? null
}

/** The picked run's cards. */
function Detail({ card, events, eventsError, onRetryEvents, today, now, marketOpen, dim, actions }: { card: RunCard; events: EventView[] | undefined; eventsError: unknown; onRetryEvents: () => void; today: string; now: number; marketOpen: boolean; dim: boolean; actions: RunActions }) {
  const banner = runBanner(card, events ?? [], now)
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <DetailHead card={card} actions={actions} today={today} dim={dim} />
      <div className={dim ? 'flex flex-col gap-4 opacity-60' : 'flex flex-col gap-4'}>
        {banner && <RunBanner banner={banner} card={card} actions={actions} />}
        <BrokerMatchBar card={card} today={today} />
        <div className="grid items-start gap-4 lg:grid-cols-3">
          <SignalCard card={card} today={today} now={now} marketOpen={marketOpen} />
          <MoneyCard card={card} today={today} />
          <ScheduleCard card={card} today={today} />
        </div>
        <PositionCard card={card} dim={dim} />
        <EventLogCard events={events} error={eventsError} onRetry={onRetryEvents} today={today} onChain={actions.openChain} live={card.mode === 'live'} />
      </div>
    </div>
  )
}

const STEP_ICON = { market: RadioIcon, strategy: WorkflowIcon, login: LogInIcon, paper_money: WalletIcon } as const

/** No runs yet: what the first one needs, with a button to each step still to do. */
function NoRuns({ steps, onNew, onStep }: { steps: SetupStep[] | null; onNew: () => void; onStep: (step: SetupStep) => void }) {
  const label: Partial<Record<SetupStep['key'], string>> = { market: 'Market Data', strategy: 'Strategies', login: 'Log in', paper_money: 'Set paper money' }
  const rows: CheckRow[] = (steps ?? []).map((s) => {
    const Icon = STEP_ICON[s.key as keyof typeof STEP_ICON] ?? UsersIcon
    return {
      key: s.key,
      done: s.done,
      words: s.words,
      action: s.done ? undefined : (
        <Button size="sm" variant="outline" onClick={() => onStep(s)}>
          <Icon data-icon="inline-start" />
          {label[s.key]}
        </Button>
      ),
    }
  })
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Strategy runs</CardTitle>
        <CardAction>
          <ModeBadge mode="paper" size="sm" />
        </CardAction>
      </CardHeader>
      <Empty className="gap-4 py-6">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <ChartCandlestickIcon />
          </EmptyMedia>
          <EmptyTitle>No strategy runs yet</EmptyTitle>
          <EmptyDescription>A run follows one strategy’s alerts on one instrument for one client account, on paper. What the first one needs:</EmptyDescription>
        </EmptyHeader>
        {rows.length > 0 && <CheckList rows={rows} className="w-full max-w-xl text-left" />}
        <EmptyContent>
          <Button onClick={onNew}>
            <CirclePlusIcon data-icon="inline-start" />
            New strategy run
          </Button>
        </EmptyContent>
      </Empty>
    </Card>
  )
}

export type RunningScreenProps = {
  published?: RunsPublished
  events?: EventView[]
  eventsError: unknown
  error: unknown
  /** the database is not reachable: the last figures stay, dimmed */
  dbDown: boolean
  today: string
  now: number
  selected: string | null
  /** what the first run needs, while there are no runs */
  firstRun: SetupStep[] | null
  onSelect: (runId: string) => void
  onNew: () => void
  onRetry: () => void
  onRetryEvents: () => void
  onStep: (step: SetupStep) => void
  actions: RunActions
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function RunningScreen({ published, events, eventsError, error, dbDown, today, now, selected, firstRun, onSelect, onNew, onRetry, onRetryEvents, onStep, actions }: RunningScreenProps) {
  const card = pickedRun(published, selected)
  const any = !!published && published.runs.length > 0
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      {dbDown && published && (
        <DangerAlert role="alert">
          <DatabaseIcon />
          <AlertTitle>The database is not reachable{published.at ? `: not updating since ${fmtTime(published.at)}` : ''}</AlertTitle>
          <AlertDescription>
            No order is sent while it is down: every order is written before it goes out. TradingView alerts are refused until it is back. {brand.product} tries again every 5 seconds.
          </AlertDescription>
        </DangerAlert>
      )}
      {published?.switch.new_orders === 'stopped' && <NewOrdersStoppedBanner sw={published.switch} />}
      <PageHeader
        title="Running strategies"
        description="Each run follows one strategy’s TradingView alerts on one instrument for one client account. Times IST."
        actions={
          <Button disabled={dbDown} onClick={onNew}>
            <CirclePlusIcon data-icon="inline-start" />
            New strategy run
          </Button>
        }
      />
      {!published && !error && (
        <div className="grid items-start gap-4 lg:grid-cols-[268px_minmax(0,1fr)]">
          <RunListSkeleton />
          <DetailSkeleton />
        </div>
      )}
      {!published && <ErrorState error={error} what="Could not read the strategy runs" onRetry={onRetry} className="w-auto" />}
      {published && !any && <NoRuns steps={firstRun} onNew={onNew} onStep={onStep} />}
      {published && card && (
        <div className="grid items-start gap-4 lg:grid-cols-[268px_minmax(0,1fr)]">
          <RunList runs={published.runs} selected={card.run_id} onSelect={onSelect} />
          <Detail key={card.run_id} card={card} events={events} eventsError={eventsError} onRetryEvents={onRetryEvents} today={today} now={now} marketOpen={published.market_open} dim={dbDown} actions={actions} />
        </div>
      )}
    </div>
  )
}

/** Check positions reads the paper ledger when it opens. */
function CheckPositions({ card, onDone, onCancel }: { card: RunCard; onDone: (title: string, body: string) => void; onCancel: () => void }) {
  const q = useQuery({ queryKey: ['engine', 'positions-check', card.run_id], queryFn: () => engine.checkPositions(card.run_id), staleTime: 0, retry: false })
  const after = card.status === 'stopped' ? 'It stays stopped.' : 'It is paused; Resume to follow the next message.'
  return (
    <CheckPositionsDialog
      card={card}
      check={q.data}
      error={q.error}
      onRetry={() => void q.refetch()}
      onSquareOff={async () => {
        await engine.squareOffLeftovers(card.run_id)
        onDone(`Squaring off what ${card.label} holds`, `${after} Its records stay.`)
      }}
      onTake={async () => {
        await engine.takePosition(card.run_id)
        onDone(`${card.label} took what the paper ledger holds`, after)
      }}
      onCancel={onCancel}
    />
  )
}

type DialogState = { kind: 'pause' | 'stop' | 'modify' | 'check'; runId: string }

export function RunningPage() {
  const qc = useQueryClient()
  const q = useRuns()
  const health = useHealth()
  const today = useToday()
  const now = useNow(1000)
  const navigate = useNavigate()
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const [selected, setSelected] = useState<string | null>(null)
  const [dialog, setDialog] = useState<DialogState | null>(null)
  const published = q.data
  const card = pickedRun(published, selected)
  const detail = useRunDetail(card?.run_id ?? null)
  const facts = useSetupFacts()
  const strategies = useStrategies().data?.strategies ?? []
  const accounts = useAccounts((s) => linkedAccounts(s.accounts)).data ?? []
  const picks = useMarketData((s) => s.picks).data ?? []

  // New strategy run and the records screens link here with a run in the URL (Positions adds check=1 for a run that
  // needs attention, brief ALG-8b B5): take it once, while rendering, then clear the URL
  const linkRun = typeof search.run === 'string' ? search.run : null
  const linkCheck = search.check === 1 || search.check === '1'
  const [takenLink, setTakenLink] = useState<string | null>(null)
  if (linkRun !== takenLink) {
    setTakenLink(linkRun)
    if (linkRun) setSelected(linkRun)
    if (linkRun && linkCheck) setDialog({ kind: 'check', runId: linkRun })
  }
  useEffect(() => {
    if (linkRun) void navigate({ to: PAGE_PATH, search: {}, replace: true })
  }, [linkRun, navigate])

  const close = () => setDialog(null)
  const done = (title: string, body: string) => {
    setDialog(null)
    toast.push({ tone: 'info', title, body })
  }
  const actions: RunActions = {
    pause: (c) => setDialog({ kind: 'pause', runId: c.run_id }),
    resume: async (c) => {
      try {
        await engine.resumeRun(c.run_id)
        toast.push({ tone: 'info', title: `${c.label} resumed`, body: 'The next message is matched; the run trades if it differs from what it holds.' })
      } catch (error) {
        failed(`Could not resume ${c.label}`, error)
      }
    },
    modify: (c) => setDialog({ kind: 'modify', runId: c.run_id }),
    stop: (c) => setDialog({ kind: 'stop', runId: c.run_id }),
    checkPositions: (c) => setDialog({ kind: 'check', runId: c.run_id }),
    startCopy: (c) => workspace.openLink(`/new-run?copy=${c.run_id}`),
    openChain: (decisionId) => workspace.openLink(chainHref(decisionId)),
    open: (action, c) => {
      if (action === 'log_in') void logIn(qc, { account_id: c.account_id, name: c.account_name })
      else if (action === 'paper_trading') workspace.open('/paper')
      else if (action === 'market_data') workspace.open('/market-data')
    },
  }
  const onStep = (step: SetupStep) => {
    const account = facts?.account ?? null
    if (step.key === 'market') workspace.open('/market-data')
    else if (step.key === 'strategy') workspace.open('/strategies')
    else if (step.key === 'login') {
      if (account) void logIn(qc, { account_id: account.accountId, name: account.name })
      else workspace.open('/accounts')
    } else if (step.key === 'paper_money') {
      if (account) runsDialog.paperMoney(account.accountId)
      else workspace.open('/accounts')
    }
  }

  const target = dialog ? published?.runs.find((r) => r.run_id === dialog.runId) : undefined
  return (
    <>
      <RunningScreen
        published={published}
        events={detail.data?.events}
        eventsError={detail.error}
        error={q.error}
        dbDown={health?.database.state === 'down'}
        today={today}
        now={now}
        selected={card?.run_id ?? null}
        firstRun={facts ? firstRunSteps(facts) : null}
        onSelect={setSelected}
        onNew={() => workspace.open('/new-run')}
        onRetry={() => void q.refetch()}
        onRetryEvents={() => void detail.refetch()}
        onStep={onStep}
        actions={actions}
      />
      {target && dialog?.kind === 'pause' && (
        <PauseDialog
          card={target}
          today={today}
          onConfirm={async () => {
            await engine.pauseRun(target.run_id)
            done(`${target.label} paused`, 'Its messages are logged and not followed. Resume matches the next message.')
          }}
          onCancel={close}
        />
      )}
      {target && dialog?.kind === 'stop' && (
        <StopDialog
          card={target}
          onConfirm={async () => {
            await engine.stopRun(target.run_id)
            done(
              `Stopping ${target.label}${target.mode === 'live' ? ' (LIVE)' : ''}`,
              target.mode === 'live' ? 'Its legs and hedge are squared off at the broker, then it stops. Its records stay.' : 'Its legs and hedge are squared off, then it stops. Its records stay.',
            )
          }}
          onCancel={close}
        />
      )}
      {target && dialog?.kind === 'modify' && (
        <ModifyDialog
          card={target}
          liveSwitchOn={published?.live_switch.on ?? false}
          options={{ accounts, strategies, instruments: picks.map((p) => ({ exchange: p.exchange, name: p.name })), lotSize: target.lot_size }}
          onSave={async (form) => {
            await engine.modifyRun(target.run_id, form)
            const live = form.mode === 'live'
            done(
              `Modifying ${target.label}${live ? ' (LIVE)' : ''}`,
              live ? 'It squares off first; then the new settings are saved and it starts again LIVE, with real orders at the broker.' : 'It squares off first; then the new settings are saved and it starts again.',
            )
          }}
          onCancel={close}
        />
      )}
      {target && dialog?.kind === 'check' && <CheckPositions card={target} onDone={done} onCancel={close} />}
    </>
  )
}
