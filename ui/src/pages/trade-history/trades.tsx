// Trade history's Finished trades (brief ALG-8b E1-E6, A4; approved preview docs/design/screens/trade-history): one row
// per finished trade, newest exit first, 100 a page: entry and exit with spot, why it ended with its decision, how long
// it lasted, rolls, hedges inside the P&L, points and P&L. Lines Check positions squared off outside any trade are rows
// of their own (E3). The total line ties every booked rupee to the paper ledger (E2). Clicking a trade shows what made
// its P&L, in time order (E6).
import { ActivityIcon, HistoryIcon, XIcon } from 'lucide-react'
import { Fragment } from 'react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Count, DecisionLink, Pager, RECORD_ROW, RunFilter, RunLink, STICKY_HEAD, SortHead, SummaryLine, TableScroll, TwoLine, type Sorting } from '@/components/app/records'
import { Pl, SideText } from '@/components/app/runParts'
import { signedPoints, sumAmounts } from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import type { OutsideRow, TradeDetail, TradeHistory, TradeRow } from '@/lib/engine/types'
import { fmtInt, fmtPrice, fmtShortDate, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'
import { isZero, lastedWords, rollsWords, sameAmount, stepLine, tradeMoment, tradeTotalWords } from './historyWords'
import { RangePickers, type OpenDecision, type Range } from './parts'

export type SideFilter = 'both' | 'long' | 'short'
export type ResultFilter = 'both' | 'profit' | 'loss'

/** The trade whose steps are open under its row. */
export type PickedTrade = { runId: string; number: number }

/** What made the picked trade's P&L, as read. */
export type DetailRead = { data?: TradeDetail | null; error: unknown }

export type TradesTabProps = {
  history: TradeHistory
  runId: string | null
  side: SideFilter
  result: ResultFilter
  range: Range
  sorting: Sorting
  picked: PickedTrade | null
  detail: DetailRead
  onRun: (runId: string | null) => void
  onSide: (side: SideFilter) => void
  onResult: (result: ResultFilter) => void
  onSort: (sorting: Sorting) => void
  onPage: (page: number) => void
  onPick: (picked: PickedTrade | null) => void
  onOpenRun: (runId: string) => void
  onDecision: OpenDecision
  onRetryDetail: () => void
  onRunning: () => void
}

/** Points in their colour: a gain green with "+", a loss red with "−" (rule E4). */
function Points({ value }: { value: string | null }) {
  if (value === null) return <span className="text-muted-foreground">—</span>
  const points = signedPoints(value)
  return <span className={cn('font-mono tabular-nums', points.tone === 'pos' && 'text-success', points.tone === 'neg' && 'text-destructive')}>{points.text}</span>
}

const Dash = () => <span className="text-muted-foreground">—</span>

function TradeLine({ row, open, onToggle, onOpenRun, onDecision }: { row: TradeRow; open: boolean; onToggle: () => void; onOpenRun: (runId: string) => void; onDecision: OpenDecision }) {
  return (
    <TableRow
      className={cn(RECORD_ROW, 'cursor-pointer')}
      onClick={(e) => {
        if (!(e.target instanceof Element) || !e.target.closest('button')) onToggle()
      }}
    >
      <TableCell className="pl-4">
        <TwoLine
          sub={
            <button type="button" aria-expanded={open} onClick={onToggle} title={open ? 'Hide what made its P&L' : 'Show what made its P&L'} className="rounded-sm outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
              trade {row.number}
            </button>
          }
        >
          <RunLink label={row.run_label} onOpen={() => onOpenRun(row.run_id)} />
        </TwoLine>
      </TableCell>
      <TableCell>
        <SideText side={row.direction} />
      </TableCell>
      <TableCell>
        <TwoLine sub={row.entry_spot ? `spot ${fmtPrice(row.entry_spot)}` : row.opened_by === 'position_taken' ? 'taken by Check positions' : 'spot not kept'}>{tradeMoment(row.entered_at)}</TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine sub={row.exit_spot ? `spot ${fmtPrice(row.exit_spot)}` : 'spot not kept'}>{tradeMoment(row.exited_at)}</TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine
          sub={
            <>
              <DecisionLink id={row.exit_decision} onPick={(id) => onDecision(id, row.exited_at, row.run_id)} />
              {row.run_stopped && ' · the run stopped'}
            </>
          }
        >
          {row.exit_words}
        </TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine sub={rollsWords(row.rolls)}>{lastedWords(row.lasted)}</TwoLine>
      </TableCell>
      <TableCell className="text-right">
        {row.hedges === 0 ? (
          <Dash />
        ) : (
          <TwoLine className="items-end" sub={<Pl value={row.hedges_pnl} />}>
            <span className="font-mono">{fmtInt(row.hedges)}</span>
          </TwoLine>
        )}
      </TableCell>
      <TableCell className="text-right">
        <Points value={row.points} />
      </TableCell>
      <TableCell className="pr-4 text-right">
        <TwoLine className="items-end" sub={row.hedge_still_held ? 'so far: its hedge is still held' : undefined}>
          <Pl value={row.pnl} />
        </TwoLine>
      </TableCell>
    </TableRow>
  )
}

/** Units of no trade that Check positions squared off, or that settled at expiry (rule E3). */
function OutsideLine({ row, onOpenRun, onDecision }: { row: OutsideRow; onOpenRun: (runId: string) => void; onDecision: OpenDecision }) {
  return (
    <TableRow className={RECORD_ROW}>
      <TableCell className="pl-4">
        <TwoLine sub="no trade">
          <RunLink label={row.run_label} onOpen={() => onOpenRun(row.run_id)} />
        </TwoLine>
      </TableCell>
      <TableCell>
        <Dash />
      </TableCell>
      <TableCell>
        <Dash />
      </TableCell>
      <TableCell>{tradeMoment(row.at)}</TableCell>
      <TableCell>
        <TwoLine sub={<DecisionLink id={row.decision_id} onPick={(id) => onDecision(id, row.at, row.run_id)} />}>{row.kind === 'settlement' ? 'Settled at expiry' : 'Squared off by Check positions'}</TwoLine>
      </TableCell>
      <TableCell>
        <Dash />
      </TableCell>
      <TableCell className="text-right">
        <Dash />
      </TableCell>
      <TableCell className="text-right">
        <Dash />
      </TableCell>
      <TableCell className="pr-4 text-right">
        <Pl value={row.pnl} />
      </TableCell>
    </TableRow>
  )
}

/** Rule E2: the finished trades, what the open trades have booked and what units of no trade booked, against the ledger. */
function TieLine({ tie, oneRun }: { tie: NonNullable<TradeHistory['tie']>; oneRun: boolean }) {
  const sum = sumAmounts([tie.finished, tie.inside_open, tie.outside])
  const matches = sum !== null && sameAmount(sum, tie.ledger)
  const since = fmtShortDate(istDay(tie.since))
  return (
    <TableRow className="border-t hover:bg-transparent">
      <TableCell colSpan={8} className="pl-4 font-medium whitespace-normal">
        Finished trades <Pl value={tie.finished} />
        {!isZero(tie.inside_open) && (
          <>
            {' '}
            + booked inside {oneRun ? 'its open trade' : 'the open trades'} <Pl value={tie.inside_open} /> <span className="font-normal text-muted-foreground">(hedges and rolls so far)</span>
          </>
        )}
        {!isZero(tie.outside) && (
          <>
            {' '}
            + squared off outside any trade <Pl value={tie.outside} />
          </>
        )}{' '}
        = {oneRun ? 'the run’s' : 'the paper ledger’s'} booked P&L since {since}
      </TableCell>
      <TableCell className="pr-4 text-right font-medium">
        {matches ? (
          <span title="Matches the paper ledger">
            <Pl value={tie.ledger} />
          </span>
        ) : (
          <TwoLine className="items-end" sub={<span className="text-destructive">the paper ledger says {sum === null ? 'unknown' : <Pl value={tie.ledger} />}</span>}>
            <Pl value={sum} />
          </TwoLine>
        )}
      </TableCell>
    </TableRow>
  )
}

/** What made one trade's P&L (rule E6): each step in time order with its decisions, then the trade's own total. */
function DetailRow({ row, detail, onClose, onDecision, onRetry }: { row: TradeRow; detail: DetailRead; onClose: () => void; onDecision: OpenDecision; onRetry: () => void }) {
  const data = detail.data
  const total = data ? tradeTotalWords(data.trade, row) : null
  return (
    <TableRow className="hover:bg-transparent">
      <TableCell colSpan={9} className="bg-card p-0 whitespace-normal">
        <div id={`trade-${row.run_id}-${row.number}`} className="flex items-center gap-2 px-4 pt-2.5 pb-1">
          <b className="font-medium text-foreground">
            What made {row.run_label}’s trade {row.number}
          </b>
          <span className="text-muted-foreground">in time order; each line names its decision</span>
          <span className="flex-1" />
          <Button variant="ghost" size="icon-xs" aria-label="Close" onClick={onClose}>
            <XIcon />
          </Button>
        </div>
        {data === undefined && detail.error === null && (
          <div className="flex flex-col gap-2.5 px-4 pt-1 pb-3" aria-busy="true" aria-label="Loading">
            {[92, 88, 94, 60].map((w) => (
              <Skeleton key={w} className="h-3" style={{ width: `${w}%` }} />
            ))}
          </div>
        )}
        {data === undefined && detail.error !== null && <ErrorState error={detail.error} what="Could not read the trade’s steps" onRetry={onRetry} className="w-auto px-4 pb-3" />}
        {data === null && <p className="px-4 pb-3 text-muted-foreground">This trade is no longer in the records.</p>}
        {data && total && (
          <div className="flex flex-col px-4 pb-3">
            {data.steps.map((step, i) => {
              const line = stepLine(step, data.trade)
              return (
                <div key={i} className="grid grid-cols-[90px_150px_minmax(0,1fr)_130px] items-start gap-2.5 border-t py-1.5 first:border-t-0">
                  <span className="font-medium">{line.key}</span>
                  <span className="text-[11px]">{line.when}</span>
                  <TwoLine
                    sub={
                      <>
                        {line.decisions.map((id, n) => (
                          <Fragment key={id}>
                            {n > 0 && ' · '}
                            <DecisionLink id={id} onPick={(picked) => onDecision(picked, n === 0 ? step.at : step.until, row.run_id)} />
                          </Fragment>
                        ))}
                        {line.facts.map((fact) => ` · ${fact}`).join('')}
                      </>
                    }
                  >
                    {line.main}
                  </TwoLine>
                  <span className="text-right">{line.booked === null ? <Dash /> : <Pl value={line.booked} />}</span>
                </div>
              )
            })}
            <div className="grid grid-cols-[90px_150px_minmax(0,1fr)_130px] items-start gap-2.5 border-t py-1.5 font-semibold">
              <span>{total.key}</span>
              <span className="text-[11px] font-normal">{total.when}</span>
              <span className="font-normal">
                {total.parts.map((part) => (
                  <Fragment key={part.label}>
                    {part.label} <Pl value={part.value} />
                    {' · '}
                  </Fragment>
                ))}
                {total.points}
              </span>
              <span className="text-right">
                <Pl value={data.trade.booked} />
              </span>
            </div>
          </div>
        )}
      </TableCell>
    </TableRow>
  )
}

/** The trades shown and the filters in use: totals of what is shown (rule E5). */
function summaryItems(history: TradeHistory) {
  const s = history.summary
  return [
    <>
      <Count n={s.trades} /> {s.trades === 1 ? 'trade' : 'trades'}
    </>,
    <>
      <Count n={s.won} tone="ok" /> won
    </>,
    <>
      <Count n={s.lost} tone="bad" /> lost
    </>,
    <>
      P&L <Pl value={s.pnl} />
    </>,
    ...(s.average !== null
      ? [
          <>
            average <Pl value={s.average} />
          </>,
        ]
      : []),
    ...(s.best !== null
      ? [
          <>
            best <Pl value={s.best} />
          </>,
        ]
      : []),
    ...(s.worst !== null
      ? [
          <>
            worst <Pl value={s.worst} />
          </>,
        ]
      : []),
  ]
}

function NoTrades({ history, filtered, isPeriod, onRunning }: { history: TradeHistory; filtered: boolean; isPeriod: boolean; onRunning: () => void }) {
  const open = history.results.find((r) => r.has_open_trade && r.open_trade !== null)
  const title = filtered ? 'No finished trade matches these filters' : isPeriod ? 'No finished trade yet' : 'No finished trade in these dates'
  const hint = filtered
    ? 'Other runs, sides and results are in the filters.'
    : `A trade shows here once its legs are squared off.${open ? ` ${open.run_label}’s trade ${open.open_trade} is open: its P&L is on Running strategies.` : ''}`
  return (
    <Empty className="border-t py-6">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <HistoryIcon />
        </EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        <EmptyDescription>{hint}</EmptyDescription>
      </EmptyHeader>
      {!filtered && (
        <EmptyContent>
          <Button variant="outline" onClick={onRunning}>
            <ActivityIcon data-icon="inline-start" />
            Running strategies
          </Button>
        </EmptyContent>
      )}
    </Empty>
  )
}

export function TradesTab(props: TradesTabProps) {
  const { history, runId, side, result, range, sorting, picked, detail, onRun, onSide, onResult, onSort, onPage, onPick, onOpenRun, onDecision, onRetryDetail, onRunning } = props
  const filteredOut = side !== 'both' || result !== 'both'
  const lastPage = (history.page + 1) * history.page_rows >= history.total
  const outside = !filteredOut && lastPage ? history.outside : []
  const tie = !filteredOut ? history.tie : null
  const isPicked = (row: TradeRow) => picked !== null && picked.runId === row.run_id && picked.number === row.number
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 px-4 pt-3">
        <RunFilter runs={history.runs} value={runId} onChange={onRun} />
        <NativeSelect aria-label="Side" value={side} onChange={(e) => onSide(e.target.value as SideFilter)}>
          <NativeSelectOption value="both">Long and Short</NativeSelectOption>
          <NativeSelectOption value="long">Long</NativeSelectOption>
          <NativeSelectOption value="short">Short</NativeSelectOption>
        </NativeSelect>
        <NativeSelect aria-label="Result" value={result} onChange={(e) => onResult(e.target.value as ResultFilter)}>
          <NativeSelectOption value="both">Profit and loss</NativeSelectOption>
          <NativeSelectOption value="profit">Profit</NativeSelectOption>
          <NativeSelectOption value="loss">Loss</NativeSelectOption>
        </NativeSelect>
        <RangePickers range={range} />
      </div>
      {history.total === 0 && outside.length === 0 ? (
        <div className="pt-3">
          <NoTrades history={history} filtered={filteredOut || runId !== null} isPeriod={range.isPeriod} onRunning={onRunning} />
        </div>
      ) : (
        <>
          <div className="pt-2.5">
            <SummaryLine label="Trade history summary" items={summaryItems(history)} />
          </div>
          <TableScroll>
            <Table aria-label="Finished trades">
              <TableHeader className={STICKY_HEAD}>
                <TableRow className="hover:bg-transparent">
                  <SortHead by="run" sorting={sorting} onSort={onSort} className="pl-4">
                    Run · trade
                  </SortHead>
                  <TableHead>Side</TableHead>
                  <SortHead by="entry" sorting={sorting} onSort={onSort}>
                    Entry
                  </SortHead>
                  <SortHead by="time" sorting={sorting} onSort={onSort}>
                    Exit
                  </SortHead>
                  <TableHead>Ended by</TableHead>
                  <TableHead>Lasted · rolls</TableHead>
                  <TableHead className="text-right">Hedges</TableHead>
                  <SortHead by="points" sorting={sorting} onSort={onSort} align="right">
                    Points
                  </SortHead>
                  <SortHead by="pnl" sorting={sorting} onSort={onSort} align="right" className="pr-4">
                    P&L
                  </SortHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {history.rows.map((row) => {
                  const open = isPicked(row)
                  return (
                    <Fragment key={`${row.run_id}-${row.number}`}>
                      <TradeLine row={row} open={open} onToggle={() => onPick(open ? null : { runId: row.run_id, number: row.number })} onOpenRun={onOpenRun} onDecision={onDecision} />
                      {open && <DetailRow row={row} detail={detail} onClose={() => onPick(null)} onDecision={onDecision} onRetry={onRetryDetail} />}
                    </Fragment>
                  )
                })}
                {outside.map((row) => (
                  <OutsideLine key={`${row.run_id}-${row.decision_id}-${row.at}`} row={row} onOpenRun={onOpenRun} onDecision={onDecision} />
                ))}
                {tie && <TieLine tie={tie} oneRun={runId !== null} />}
              </TableBody>
            </Table>
          </TableScroll>
          <Pager page={history.page} pageRows={history.page_rows} total={history.total} onPage={onPage} />
        </>
      )}
    </>
  )
}
