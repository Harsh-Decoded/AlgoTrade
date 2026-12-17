// Dashboard (ALG-3 walking skeleton, then brief ALG-8 rule I7 and PICK 35; approved preview docs/design/screens/dashboard):
// the health signal row; while new orders are stopped, the banner with both ways out; a client account whose runs wait
// for today's login; the setup checklist of flow A3 until all six steps have been done once; every strategy run that is
// not stopped; today's P&L and today's schedule; and today's alerts with each run's decision.
import { useEffect } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { newestUpdate } from '@/components/app/marketWords'
import { useAccounts, usePickedAccount } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useMarketData, useTickers } from '@/lib/engine/marketData'
import type { AccountsStatus, AlertAddressStatus, DashboardSnapshot, Health, LedgerCard, MarketDataStatus, RunsPublished } from '@/lib/engine/types'
import { useToday } from '@/hooks/use-today'
import { isBool, useDensity, usePref, type Density } from '@/lib/prefs'
import { useRuns } from '@/lib/engine/runs'
import { useSetupFacts } from '@/lib/engine/setup'
import { logIn } from '@/lib/accountDialog'
import { cn } from '@/lib/utils'
import { dashboardSteps, type SetupKey, type SetupStep } from '@/components/app/setupWords'
import { loginsNeeded, scheduleRows, todayRuns, type LoginNeeded } from '@/components/app/dashboardWords'
import { NewOrdersStoppedBanner } from '@/components/app/newOrdersBanner'
import { chainHref } from '@/components/app/chainLink'
import { workspace } from '@/workspace/controller'
import { AlertsCard } from './AlertsCard'
import { LoginBanner, RunsCard, ScheduleCard, SetupCard, TodayCard } from './RunsCards'
import { SignalRow } from './SignalRow'

/** Where each setup step is done. */
const STEP_PAGE: Partial<Record<SetupKey, string>> = {
  market_data: '/market-data',
  list: '/instruments',
  alerts: '/tradingview',
  strategy: '/strategies',
  first_run: '/new-run',
}

function Loading() {
  return (
    <div className="flex flex-col gap-4" aria-busy="true" aria-label="Loading">
      <Skeleton className="h-7 w-full max-w-lg" />
      <Card>
        <CardHeader>
          <Skeleton className="h-4 w-44" />
          <Skeleton className="h-3 w-full max-w-md" />
        </CardHeader>
        <CardContent className="flex flex-col gap-1.5">
          {Array.from({ length: 9 }, (_, i) => (
            <Skeleton key={i} className="h-7" />
          ))}
        </CardContent>
      </Card>
    </div>
  )
}

/** The strategy runs on the Dashboard; undefined until they have loaded. */
export type DashboardRuns = {
  published: RunsPublished
  /** the setup checklist's six steps; null once all six have been done (or while they load) */
  setup: SetupStep[] | null
  logins: LoginNeeded[]
  /** the header's client account's paper ledger */
  ledger: LedgerCard | null
  onStep: (key: SetupKey) => void
  onOpenRun: (runId: string) => void
  onNewRun: () => void
  onLogIn: (needed: LoginNeeded) => void
}

export type DashboardViewProps = {
  /** null while the engine starts */
  health: Health | null
  data?: DashboardSnapshot
  isPending: boolean
  error: unknown
  onRetry: () => void
  density: Density
  /** null until it has loaded */
  marketData?: MarketDataStatus | null
  /** The newest spot update from the header's tickers; null without prices. */
  newestPrice?: string | null
  /** The client accounts, for the Interactive API signal; null until they have loaded. */
  accounts?: AccountsStatus | null
  /** The alert address, for the Alert receiver signal; null until it has loaded. */
  alertAddress?: AlertAddressStatus | null
  /** A decision number: its whole chain on Logs and alerts (brief ALG-8c C4). */
  onChain: (decisionId: number) => void
  /** The IST day, "2026-12-15". */
  today?: string
  runs?: DashboardRuns
}

/** The runs' cards: in the first days, the empty runs card beside the schedule; then the runs over today's P&L and the
 *  schedule, side by side. */
function RunsSection({ runs, today, dbDown }: { runs: DashboardRuns; today: string; dbDown: boolean }) {
  const { published } = runs
  const rollsStopped = published.switch.new_orders === 'stopped' && !published.switch.rolls_run
  const schedule = <ScheduleCard rows={scheduleRows(published, today)} hasRuns={published.runs.length > 0} />
  const card = <RunsCard runs={published.runs} today={today} rollsStopped={rollsStopped} onOpen={runs.onOpenRun} onNew={runs.onNewRun} />
  return (
    <div className={cn('flex flex-col gap-4', dbDown && 'opacity-60')}>
      {published.runs.length === 0 ? (
        <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
          {card}
          {schedule}
        </div>
      ) : (
        <>
          {card}
          <div className="grid items-start gap-4 lg:grid-cols-2">
            <TodayCard runs={todayRuns(published.runs, today)} ledger={runs.ledger} today={today} />
            {schedule}
          </div>
        </>
      )}
    </div>
  )
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function DashboardView({ health, data, isPending, error, onRetry, density, marketData = null, newestPrice = null, accounts = null, alertAddress = null, onChain, today, runs }: DashboardViewProps) {
  const day = today ?? ''
  const sw = runs?.published.switch
  return (
    <div className="flex w-full flex-col gap-4 p-4">
      <h1 className="sr-only">Dashboard</h1>
      {!health || (isPending && !data) ? (
        <Loading />
      ) : (
        <>
          <SignalRow health={health} marketData={marketData} newestPrice={newestPrice} accounts={accounts} alertAddress={alertAddress} today={today} />
          {sw?.new_orders === 'stopped' && <NewOrdersStoppedBanner sw={sw} withActions />}
          {runs?.logins.map((needed) => <LoginBanner key={needed.accountId} needed={needed} onLogIn={() => runs.onLogIn(needed)} />)}
          {runs?.setup && <SetupCard steps={runs.setup} onStep={runs.onStep} />}
          {runs && <RunsSection runs={runs} today={day} dbDown={health.database.state === 'down'} />}
          <AlertsCard data={data} error={error} onRetry={onRetry} health={health} density={density} onChain={onChain} />
        </>
      )}
    </div>
  )
}

export function DashboardPage() {
  const qc = useQueryClient()
  const health = useHealth()
  const q = useDashboard()
  const marketData = useMarketData().data ?? null
  const newestPrice = useTickers((t) => newestUpdate(t.tickers)).data ?? null
  const accounts = useAccounts().data ?? null
  const alertAddress = useAlertAddressStatus().data ?? null
  const published = useRuns().data
  const facts = useSetupFacts()
  const [account] = usePickedAccount()
  const [setupDone, setSetupDone] = usePref<boolean>('dashboard.setup_done', false, isBool)
  const today = useToday()
  const [density] = useDensity('normal')

  // the checklist goes once all six steps are done, and stays gone: a later day's login shows as a banner instead
  const steps = facts ? dashboardSteps(facts) : null
  const allDone = !!steps && steps.every((step) => step.done)
  useEffect(() => {
    if (allDone && !setupDone) setSetupDone(true)
  }, [allDone, setupDone, setSetupDone])

  const onStep = (key: SetupKey) => {
    if (key === 'login') {
      if (account) void logIn(qc, { account_id: account.account_id, name: account.name })
      else workspace.open('/accounts')
    } else workspace.open(STEP_PAGE[key] ?? '/')
  }
  const runs: DashboardRuns | undefined = published && {
    published,
    setup: setupDone || allDone ? null : steps,
    logins: loginsNeeded(accounts?.accounts ?? [], published.runs),
    ledger: published.ledgers.find((l) => l.account_id === account?.account_id) ?? null,
    onStep,
    onOpenRun: (runId) => workspace.openLink(`/running?run=${runId}`),
    onNewRun: () => workspace.open('/new-run'),
    onLogIn: (needed) => void logIn(qc, { account_id: needed.accountId, name: needed.name }),
  }
  return (
    <DashboardView
      health={health}
      data={q.data}
      // no data and no error yet: loading (also while the engine starts and the query waits)
      isPending={q.isPending && !q.error}
      error={q.error}
      onRetry={() => void q.refetch()}
      density={density}
      marketData={marketData}
      newestPrice={newestPrice}
      accounts={accounts}
      alertAddress={alertAddress}
      onChain={(decisionId) => workspace.openLink(chainHref(decisionId))}
      today={today}
      runs={runs}
    />
  )
}
