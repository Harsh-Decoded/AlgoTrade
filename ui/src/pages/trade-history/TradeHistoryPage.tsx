// Trade history (brief ALG-8b E1-E8, A1-A6; approved preview docs/design/screens/trade-history): the finished trades of
// the paper runs on the header's client account, and the roll log, in a date range that is by default the account's
// paper period in use. A results card per run says how its trades went and what its open trade makes now (E5); the
// open trades themselves are on Running strategies and Positions (E8). P&L before charges (Q-9).
import { useState } from 'react'
import { Card, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ModeBadge } from '@/components/app/badges'
import { PaperOnlyNote, livePresent } from '@/components/app/paperOnly'
import { chainHref } from '@/components/app/chainLink'
import { PageHeader } from '@/components/app/data'
import { DatabaseDown, LoadingCard, NEWEST_FIRST, NoAccount, dayOptions, firstDay, isBoolean, isRunId, isSortBy, useScreenPrefs, type Sorting } from '@/components/app/records'
import { Pl } from '@/components/app/runParts'
import { ErrorState } from '@/components/app/states'
import { useToday } from '@/hooks/use-today'
import { usePickedAccount } from '@/lib/engine/accounts'
import { useHealth } from '@/lib/engine/health'
import { useMarketData } from '@/lib/engine/marketData'
import { useRollLog, useTradeDetail, useTradeHistory } from '@/lib/engine/records'
import { useRuns } from '@/lib/engine/runs'
import type { HistoryQuery, RollLog, RunResult, TradeHistory } from '@/lib/engine/types'
import { fmtInt, fmtShortDate, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { resultNow } from './historyWords'
import type { OpenDecision, Range } from './parts'
import { RollsTab } from './rolls'
import { TradesTab, type DetailRead, type PickedTrade, type ResultFilter, type SideFilter } from './trades'

export type HistoryTab = 'trades' | 'rolls'

/** One run's results (rule E5): finished, won and lost, their P&L, and what it does now; a click shows only its trades. */
function ResultBox({ result, marketClosed, picked, onPick }: { result: RunResult; marketClosed: boolean; picked: boolean; onPick: () => void }) {
  const now = resultNow(result, marketClosed)
  return (
    <button
      type="button"
      aria-pressed={picked}
      onClick={onPick}
      title={picked ? 'Show every run’s trades' : `Show only ${result.run_label}’s trades`}
      className={cn(
        'flex flex-col gap-1 rounded-lg border px-3 py-2.5 text-left outline-none hover:border-primary/40 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50',
        picked && 'border-primary/60 bg-primary/6',
      )}
    >
      <b className="font-medium text-primary">{result.run_label}</b>
      <span className="text-muted-foreground">
        {fmtInt(result.finished)} finished · {fmtInt(result.won)} won · {fmtInt(result.lost)} lost
      </span>
      <Pl value={result.pnl} className="text-[17px]" />
      <span className="text-[11px] text-muted-foreground">
        {now.kind === 'open' ? (
          <>
            {now.head} <Pl value={now.pnl} /> {now.tail}
          </>
        ) : (
          now.text
        )}
      </span>
    </button>
  )
}

export type TradeHistoryScreenProps = {
  history?: TradeHistory
  error: unknown
  rolls?: RollLog
  rollsError: unknown
  accountName: string
  tab: HistoryTab
  runId: string | null
  side: SideFilter
  result: ResultFilter
  range: Range | null
  sorting: Sorting
  rollSorting: Sorting
  picked: PickedTrade | null
  detail: DetailRead
  marketClosed: boolean
  dbDown: boolean
  dbSince: string | null
  onTab: (tab: HistoryTab) => void
  onRun: (runId: string | null) => void
  onSide: (side: SideFilter) => void
  onResult: (result: ResultFilter) => void
  onSort: (sorting: Sorting) => void
  onRollSort: (sorting: Sorting) => void
  onPage: (page: number) => void
  onRollPage: (page: number) => void
  onPick: (picked: PickedTrade | null) => void
  onOpenRun: (runId: string) => void
  onDecision: OpenDecision
  onRetry: () => void
  onRetryRolls: () => void
  onRetryDetail: () => void
  onRunning: () => void
  /** live trading is on or a run is live: the page says it shows paper only until part 9b (brief ALG-9 G4) */
  paperOnly?: boolean
  onInteractive?: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function TradeHistoryScreen(props: TradeHistoryScreenProps) {
  const { history, error, rolls, rollsError, accountName, tab, runId, range, marketClosed, dbDown, dbSince, onTab, onRun, paperOnly, onInteractive } = props
  const anyFinished = history?.results.some((r) => r.finished > 0) ?? false
  const rangeWords = range ? (range.isPeriod ? `This paper period, from ${fmtShortDate(range.from)}.` : `From ${fmtShortDate(range.from)} to ${fmtShortDate(range.to)}.`) : ''
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      {dbDown && history && <DatabaseDown since={dbSince} body="The last rows stay, dimmed." />}
      <PageHeader title="Trade history" description={`Finished trades of the paper runs on ${accountName}, and the roll log. P&L before charges. Times IST.`} actions={<ModeBadge mode="paper" />} />
      {paperOnly && <PaperOnlyNote onInteractive={onInteractive} />}
      {!history && !error && (
        <>
          <LoadingCard rows={3} />
          <LoadingCard rows={8} />
        </>
      )}
      {!history && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the trade history" onRetry={props.onRetry} className="w-auto" />}
      {history && range && (
        <div className={cn('flex flex-col gap-4', dbDown && 'opacity-60')}>
          {anyFinished && (
            <Card className="gap-3">
              <CardHeader>
                <CardTitle>Results per run</CardTitle>
                <CardDescription>{rangeWords} The open trade is worked out as on Running strategies. Click a run to show only its trades.</CardDescription>
              </CardHeader>
              <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3 px-4">
                {history.results.map((result) => (
                  <ResultBox key={result.run_id} result={result} marketClosed={marketClosed} picked={result.run_id === runId} onPick={() => onRun(result.run_id === runId ? null : result.run_id)} />
                ))}
              </div>
            </Card>
          )}
          <Card className="gap-0 pt-1 pb-0">
            <Tabs value={tab} onValueChange={(value) => onTab(value as HistoryTab)} className="gap-0">
              <TabsList variant="line" className="w-full justify-start border-b px-3">
                <TabsTrigger value="trades" className="flex-none">
                  Finished trades
                  <span className="font-mono text-[11px] text-muted-foreground">{fmtInt(history.total)}</span>
                </TabsTrigger>
                <TabsTrigger value="rolls" className="flex-none">
                  Roll log
                  {rolls && <span className="font-mono text-[11px] text-muted-foreground">{fmtInt(rolls.total)}</span>}
                </TabsTrigger>
              </TabsList>
              <TabsContent value="trades">
                <TradesTab
                  history={history}
                  runId={runId}
                  side={props.side}
                  result={props.result}
                  range={range}
                  sorting={props.sorting}
                  picked={props.picked}
                  detail={props.detail}
                  onRun={onRun}
                  onSide={props.onSide}
                  onResult={props.onResult}
                  onSort={props.onSort}
                  onPage={props.onPage}
                  onPick={props.onPick}
                  onOpenRun={props.onOpenRun}
                  onDecision={props.onDecision}
                  onRetryDetail={props.onRetryDetail}
                  onRunning={props.onRunning}
                />
              </TabsContent>
              <TabsContent value="rolls">
                {!rolls && (rollsError === null || rollsError === undefined) && (
                  <div className="p-4">
                    <LoadingCard rows={4} />
                  </div>
                )}
                {!rolls && rollsError !== null && rollsError !== undefined && <ErrorState error={rollsError} what="Could not read the roll log" onRetry={props.onRetryRolls} className="w-auto p-4" />}
                {rolls && (
                  <RollsTab
                    rolls={rolls}
                    runId={runId}
                    range={range}
                    sorting={props.rollSorting}
                    onRun={onRun}
                    onSort={props.onRollSort}
                    onPage={props.onRollPage}
                    onOpenRun={props.onOpenRun}
                    onDecision={props.onDecision}
                  />
                )}
              </TabsContent>
            </Tabs>
          </Card>
        </div>
      )}
    </div>
  )
}

const SIDES: readonly SideFilter[] = ['both', 'long', 'short']
const RESULTS: readonly ResultFilter[] = ['both', 'profit', 'loss']
const ROLL_SORTS = ['time', 'run'] as const
const PREFS = {
  runId: null as string | null,
  side: 'both' as SideFilter,
  result: 'both' as ResultFilter,
  sort: NEWEST_FIRST.sort,
  ascending: NEWEST_FIRST.ascending,
  rollSort: 'time' as (typeof ROLL_SORTS)[number],
  rollAscending: false,
}
const VALID = {
  runId: isRunId,
  side: (v: unknown) => typeof v === 'string' && (SIDES as readonly string[]).includes(v),
  result: (v: unknown) => typeof v === 'string' && (RESULTS as readonly string[]).includes(v),
  sort: isSortBy,
  ascending: isBoolean,
  rollSort: (v: unknown) => typeof v === 'string' && (ROLL_SORTS as readonly string[]).includes(v),
  rollAscending: isBoolean,
}

/** Weekdays to pick from, with the range's own days in them even when one is a weekend (a period begun on Sunday). */
function rangeDays(days: string[], from: string, to: string): string[] {
  return [...new Set([...days, from, to])].sort((a, b) => (a < b ? 1 : a > b ? -1 : 0))
}

export function TradeHistoryPage() {
  const today = useToday()
  const [account] = usePickedAccount()
  const accountId = account?.account_id ?? null
  const runs = useRuns((p) => p.runs).data ?? []
  const paperOnly = useRuns(livePresent).data ?? false
  const [prefs, setPrefs] = useScreenPrefs('history', PREFS, VALID)
  const [tab, setTab] = useState<HistoryTab>('trades')
  const [from, setFrom] = useState<string | null>(null)
  const [to, setTo] = useState<string | null>(null)
  const [page, setPage] = useState(0)
  const [rollPage, setRollPage] = useState(0)
  const [picked, setPicked] = useState<PickedTrade | null>(null)
  const health = useHealth()
  const marketClosed = useMarketData((s) => s.prices.state === 'market_closed').data ?? false
  const runId = prefs.runId && runs.some((r) => r.run_id === prefs.runId && r.account_id === accountId) ? prefs.runId : null
  const range = { ...(from ? { from } : {}), ...(to ? { to } : {}), ...(runId ? { runId } : {}) }
  const query: HistoryQuery | null =
    accountId === null
      ? null
      : {
          accountId,
          ...range,
          ...(prefs.side !== 'both' ? { side: prefs.side } : {}),
          ...(prefs.result !== 'both' ? { result: prefs.result } : {}),
          page,
          sort: prefs.sort,
          ascending: prefs.ascending,
        }
  const rollQuery: HistoryQuery | null = accountId === null ? null : { accountId, ...range, page: rollPage, sort: prefs.rollSort, ascending: prefs.rollAscending }
  const q = useTradeHistory(query)
  const r = useRollLog(rollQuery)
  const d = useTradeDetail(accountId, picked)
  if (accountId === null) return <NoAccount title="Trade history" onAccounts={() => workspace.open('/accounts')} />

  const history = q.data
  const periodDay = history?.period ? istDay(history.period.started_at) : null
  const shownFrom = from ?? history?.from ?? today
  const shownTo = to ?? history?.to ?? today
  const first = [periodDay, firstDay(runs, accountId)].filter((d): d is string => d !== null).sort()[0] ?? null
  const resetPages = () => {
    setPage(0)
    setRollPage(0)
    setPicked(null)
  }
  const shownRange: Range | null = history
    ? {
        from: shownFrom,
        to: shownTo,
        days: rangeDays(dayOptions(first, today), shownFrom, shownTo),
        today,
        isPeriod: periodDay !== null && shownFrom === periodDay && shownTo === today,
        onFrom: (day) => {
          setFrom(day)
          if (day > shownTo) setTo(day)
          resetPages()
        },
        onTo: (day) => {
          setTo(day === today ? null : day)
          if (day < shownFrom) setFrom(day)
          resetPages()
        },
        onPeriod: () => {
          setFrom(null)
          setTo(null)
          resetPages()
        },
      }
    : null
  return (
    <TradeHistoryScreen
      history={history}
      error={q.error}
      rolls={r.data}
      rollsError={r.error}
      accountName={account?.name ?? 'the client account'}
      tab={tab}
      runId={runId}
      side={prefs.side}
      result={prefs.result}
      range={shownRange}
      sorting={{ sort: prefs.sort, ascending: prefs.ascending }}
      rollSorting={{ sort: prefs.rollSort, ascending: prefs.rollAscending }}
      picked={picked}
      detail={{ data: d.data, error: d.error }}
      marketClosed={marketClosed}
      dbDown={health?.database.state === 'down'}
      dbSince={health?.database.state === 'down' ? health.database.since : null}
      onTab={setTab}
      onRun={(next) => {
        setPrefs({ runId: next })
        resetPages()
      }}
      onSide={(next) => {
        setPrefs({ side: next })
        resetPages()
      }}
      onResult={(next) => {
        setPrefs({ result: next })
        resetPages()
      }}
      onSort={(next) => {
        setPrefs({ sort: next.sort, ascending: next.ascending })
        setPage(0)
      }}
      onRollSort={(next) => {
        setPrefs({ rollSort: next.sort === 'run' ? 'run' : 'time', rollAscending: next.ascending })
        setRollPage(0)
      }}
      onPage={(next) => {
        setPage(next)
        setPicked(null)
      }}
      onRollPage={setRollPage}
      onPick={setPicked}
      onOpenRun={(id) => workspace.openLink(`/running?run=${id}`)}
      onDecision={(decisionId) => workspace.openLink(chainHref(decisionId))}
      onRetry={() => void q.refetch()}
      onRetryRolls={() => void r.refetch()}
      onRetryDetail={() => void d.refetch()}
      onRunning={() => workspace.open('/running')}
      paperOnly={paperOnly}
      onInteractive={() => workspace.open('/interactive')}
    />
  )
}
