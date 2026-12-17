// Trade history's roll log (brief ALG-8b E7, A4; part 9b E5; approved previews docs/design/screens/trade-history): every
// roll time action on an expiry day of a run holding the expiring contract, paper and live, newest first: when and what
// made it, the run with its mode and its trade, the expiring legs and what they booked, the new legs and the strike chosen
// again, lots, spot and the outcome. A roll not made is tried again at the run's next message, which is a row of its own;
// a live roll an order stopped names that order.
import { RepeatIcon } from 'lucide-react'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { ChainLink } from '@/components/app/chainLink'
import { Count, NUMBER, Pager, RECORD_ROW, RunFilter, RunWithMode, STICKY_HEAD, SortHead, SummaryLine, TableScroll, TwoLine, type Sorting } from '@/components/app/records'
import { Pl, SideText } from '@/components/app/runParts'
import type { RollLog, RollRow } from '@/lib/engine/types'
import { fmtInt, fmtPrice, fmtShortDate } from '@/lib/format'
import { rollFrom, rollOutcomeWords, rollTo, tradeMoment, triggerWord } from './historyWords'
import { RangePickers, type OpenDecision, type Range } from './parts'

export type RollsTabProps = {
  rolls: RollLog
  runId: string | null
  range: Range
  sorting: Sorting
  onRun: (runId: string | null) => void
  onSort: (sorting: Sorting) => void
  onPage: (page: number) => void
  onOpenRun: (runId: string) => void
  onDecision: OpenDecision
}

function RollLine({ row, onOpenRun, onDecision }: { row: RollRow; onOpenRun: (runId: string) => void; onDecision: OpenDecision }) {
  const from = rollFrom(row)
  const to = rollTo(row)
  const outcome = rollOutcomeWords(row)
  const trigger = triggerWord(row.trigger)
  return (
    <TableRow className={RECORD_ROW}>
      <TableCell className="pl-4">
        <TwoLine
          sub={
            <>
              <ChainLink id={row.decision_id} onOpen={onDecision} />
              {trigger && ` · ${trigger}`}
            </>
          }
        >
          <span className="font-mono">{tradeMoment(row.at)}</span>
        </TwoLine>
      </TableCell>
      <TableCell>
        <TwoLine
          sub={
            row.trade === null ? (
              'no trade'
            ) : (
              <>
                trade {row.trade}
                {row.direction && (
                  <>
                    {' · '}
                    <SideText side={row.direction} className="font-normal" />
                  </>
                )}
              </>
            )
          }
        >
          <RunWithMode label={row.run_label} mode={row.mode} onOpen={() => onOpenRun(row.run_id)} />
        </TwoLine>
      </TableCell>
      <TableCell className="whitespace-normal">
        <TwoLine
          sub={
            <>
              {from.subs.map((sub) => (
                <span key={sub} className="block">
                  {sub}
                </span>
              ))}
              {from.booked !== null && (
                <span className="block">
                  booked <Pl value={from.booked} />
                  {from.bookedOn && ` ${from.bookedOn}`}
                </span>
              )}
            </>
          }
        >
          <span className="font-mono">{from.main}</span>
        </TwoLine>
      </TableCell>
      <TableCell className="whitespace-normal">
        <TwoLine
          sub={to.subs.map((sub) => (
            <span key={sub} className="block">
              {sub}
            </span>
          ))}
        >
          <span className="font-mono">{to.main}</span>
        </TwoLine>
      </TableCell>
      <TableCell className="text-right">
        <TwoLine className="items-end" sub={row.lots !== null && row.units !== null ? `${fmtInt(row.units)} units` : undefined}>
          <span className="font-mono">{row.lots !== null ? fmtInt(row.lots) : row.units !== null ? `${fmtInt(row.units)} units` : '—'}</span>
        </TwoLine>
      </TableCell>
      <TableCell className={NUMBER}>{fmtPrice(row.spot)}</TableCell>
      <TableCell className="pr-4 whitespace-normal">
        <TwoLine sub={outcome.sub}>
          <StatusBadge tone={outcome.tone}>{outcome.word}</StatusBadge>
        </TwoLine>
      </TableCell>
    </TableRow>
  )
}

/** The roll log's totals (rule E7; 9b E5), when every row is on this page. */
function summaryItems(rolls: RollLog, range: Range) {
  const actions = (
    <>
      <Count n={rolls.total} /> roll time {rolls.total === 1 ? 'action' : 'actions'}
      {range.isDefault ? ` from ${fmtShortDate(range.from)}` : ''}
    </>
  )
  if (rolls.total > rolls.rows.length) return [actions]
  const count = (pick: (row: RollRow) => boolean) => rolls.rows.filter(pick).length
  const rolled = count((r) => r.outcome === 'rolled' || r.outcome === 'rolled_at_next_message')
  const notRolled = count((r) => r.outcome.startsWith('not_rolled'))
  const squared = count((r) => r.outcome === 'squared_off_rolls_stopped')
  const notCompleted = count((r) => r.outcome === 'not_completed')
  return [
    actions,
    <>
      <Count n={rolled} tone="ok" /> rolled
    </>,
    <>
      <Count n={notRolled} tone="bad" /> not rolled
    </>,
    <>
      <Count n={squared} /> squared off because rolls were stopped
    </>,
    <>
      <Count n={notCompleted} tone="bad" /> not completed
    </>,
  ]
}

export function RollsTab({ rolls, runId, range, sorting, onRun, onSort, onPage, onOpenRun, onDecision }: RollsTabProps) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 px-4 pt-3">
        <RunFilter runs={rolls.runs} value={runId} onChange={onRun} />
        <RangePickers range={range} />
      </div>
      {rolls.total === 0 ? (
        <Empty className="mt-3 border-t py-6">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <RepeatIcon />
            </EmptyMedia>
            <EmptyTitle>{range.isDefault && runId === null ? 'No roll yet' : 'No roll in these dates'}</EmptyTitle>
            <EmptyDescription>On an expiry day, a run holding the expiring contract rolls it at its roll time; each roll time action is listed here, rolled or not.</EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <>
          <div className="pt-2.5">
            <SummaryLine label="Roll log summary" items={summaryItems(rolls, range)} />
          </div>
          <TableScroll>
            <Table aria-label="Roll log">
              <TableHeader className={STICKY_HEAD}>
                <TableRow className="hover:bg-transparent">
                  <SortHead by="time" sorting={sorting} onSort={onSort} className="pl-4">
                    Roll time IST
                  </SortHead>
                  <SortHead by="run" sorting={sorting} onSort={onSort}>
                    Run · trade
                  </SortHead>
                  <TableHead>From: the expiring legs</TableHead>
                  <TableHead>To: the new legs</TableHead>
                  <TableHead className="text-right">Lots</TableHead>
                  <TableHead className="text-right">Spot</TableHead>
                  <TableHead className="pr-4">Outcome</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {rolls.rows.map((row) => (
                  <RollLine key={`${row.run_id}-${row.decision_id}`} row={row} onOpenRun={onOpenRun} onDecision={onDecision} />
                ))}
              </TableBody>
            </Table>
          </TableScroll>
          <Pager page={rolls.page} pageRows={rolls.page_rows} total={rolls.total} onPage={onPage} />
          <p className="px-4 pt-2.5 pb-3 text-muted-foreground">
            A trade opened on an expiry day or the day before uses the next expiry, so it has nothing to roll. A message before the roll time that reverses or exits is not a roll and is not listed. A roll not made is tried
            again at the run’s next message, which is a row of its own. A live run’s roll is listed the same way with its LIVE badge; its orders, with the broker’s numbers, are in its decision’s chain.
          </p>
        </>
      )}
    </>
  )
}
