// One decision's whole chain (brief ALG-8c C2, C3; addendum D.1, D.2, D.4, D.5; approved preview
// docs/design/screens/logs-and-alerts, D-5092 and D-5196): in time order, to the millisecond, from the trigger (the
// message as received, with its body without the secret code; a timer; your action) through each run's decision, the
// order plan with its strike table, the margin check, the orders with their fills, the run's changes with the alerts
// they sent, to the audit entries that carry the number. The chain's trace id is shown, and a step's own when it
// differs. A message kept for the open and its decision at the open link to each other.
import { useState, type ReactNode } from 'react'
import {
  ArrowLeftRightIcon,
  ArrowRightIcon,
  ArrowUpRightIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  CircleCheckIcon,
  CirclePauseIcon,
  ClipboardListIcon,
  ClockIcon,
  GitBranchIcon,
  ListChecksIcon,
  OctagonXIcon,
  RadioIcon,
  ScrollTextIcon,
  TriangleAlertIcon,
  UserIcon,
  WalletIcon,
  type LucideIcon,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ModeBadge, StatusBadge } from '@/components/app/badges'
import { NUMBER, TwoLine } from '@/components/app/records'
import { latencyWords } from '@/components/app/recordWords'
import type { ChainOrder, ChainStep, DecisionChain, OrdersStep, PlanStep, StrikeCandidate } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClockMs, fmtInt, fmtPrice, fmtStrike, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'
import {
  changedWords,
  childOf,
  decidedWords,
  liveOrderWords,
  decisionOutcome,
  decisionWhat,
  marginWords,
  messageWords,
  nearestStrikes,
  ordersTitle,
  planWords,
  pricesAt,
  quoteUsed,
  shortTrace,
  stepTime,
  triggerWords,
  verdictWords,
  waitedWords,
  whoWord,
} from './logWords'

type Tone = 'ok' | 'warn' | 'error' | 'note'

const TONE: Record<Tone, string> = { ok: 'text-success', warn: 'text-warning', error: 'text-destructive', note: 'text-muted-foreground' }

/** One row of the chain: its time, an icon in the step's colour, a title and what it says. */
function Step({ time, icon: Icon, tone = 'note', title, children }: { time: string; icon: LucideIcon; tone?: Tone; title: ReactNode; children?: ReactNode }) {
  return (
    <li className="grid grid-cols-[8.5rem_1.125rem_minmax(0,1fr)] items-start gap-2 border-t py-2 first:border-t-0">
      <span className="font-mono">{time}</span>
      <Icon aria-hidden="true" className={cn('mt-px size-3.5', TONE[tone])} />
      <div className="min-w-0">
        <div className="font-medium">{title}</div>
        {children && <div className="mt-0.5 text-muted-foreground">{children}</div>}
      </div>
    </li>
  )
}

/** A decision number in the chain: opens its own chain. */
function NumberLink({ id, onPick }: { id: number; onPick: (id: number) => void }) {
  return (
    <button type="button" onClick={() => onPick(id)} className="rounded-sm font-mono text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
      {decisionRef(id)}
    </button>
  )
}

/** A trace id, short, with the whole one on hover. */
function Trace({ id }: { id: string }) {
  return (
    <span className="font-mono text-[10.5px] text-muted-foreground" title={`Trace id ${id}`}>
      {shortTrace(id)}
    </span>
  )
}

/** A step's own trace id, when it differs from the chain's. */
const ownTrace = (id: string | null) =>
  id ? (
    <>
      {' · trace '}
      <Trace id={id} />
    </>
  ) : null

/** The body as received, one field a line, with the secret code already removed by the engine. */
export function bodyLines(body: string): string {
  try {
    const value: unknown = JSON.parse(body)
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      return Object.entries(value as Record<string, unknown>)
        .map(([name, v]) => `${name}: ${JSON.stringify(v)}`)
        .join('\n')
    }
  } catch {
    return body
  }
  return body
}

function MessageBody({ body }: { body: string }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="mt-1">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="inline-flex items-center gap-0.5 rounded-sm text-[11.5px] text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
        {open ? <ChevronDownIcon aria-hidden="true" className="size-3.5" /> : <ChevronRightIcon aria-hidden="true" className="size-3.5" />}
        The message as received (secret code removed)
      </button>
      {open && <pre className="mt-1.5 overflow-x-auto rounded-lg bg-foreground/5 px-2.5 py-2 font-mono text-[11px] leading-relaxed whitespace-pre text-foreground">{bodyLines(body)}</pre>}
    </div>
  )
}

/** The candidates the strike was chosen from (addendum D.4): the nearest ones, or all of them. */
function StrikeTableView({ rows, chosen }: { rows: StrikeCandidate[]; chosen: string | null }) {
  const [all, setAll] = useState(false)
  const near = nearestStrikes(rows, chosen)
  const shown = all ? rows : near.rows
  return (
    <div className="mt-1.5">
      <Table className="text-foreground">
        <TableHeader>
          <TableRow className="[&>th]:h-6">
            <TableHead>Strike</TableHead>
            <TableHead className="text-right">CE LTP</TableHead>
            <TableHead className="text-right">PE LTP</TableHead>
            <TableHead className="text-right">Difference</TableHead>
            <TableHead>Prices at</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {shown.map((row) => {
            const isChosen = row.verdict === 'chosen'
            const why = verdictWords(row.verdict)
            return (
              <TableRow key={row.strike} className={cn('[&>td]:py-0.5', isChosen && 'bg-primary/9 font-medium')}>
                <TableCell className="font-mono">
                  {fmtStrike(row.strike)}
                  {isChosen && ' · chosen'}
                </TableCell>
                <TableCell className={NUMBER}>{row.call ? fmtPrice(row.call.price) : '—'}</TableCell>
                <TableCell className={NUMBER}>{row.put ? fmtPrice(row.put.price) : '—'}</TableCell>
                <TableCell className={NUMBER}>{row.difference !== null ? fmtPrice(row.difference) : <span className="font-sans text-muted-foreground">{why}</span>}</TableCell>
                <TableCell className="font-mono" title={[row.call ? `CE ${fmtClockMs(row.call.at)}` : null, row.put ? `PE ${fmtClockMs(row.put.at)}` : null].filter(Boolean).join(' · ')}>
                  {fmtClockMs(pricesAt(row))}
                </TableCell>
              </TableRow>
            )
          })}
        </TableBody>
      </Table>
      {(near.hidden > 0 || all) && (
        <div className="mt-1 flex items-center gap-2 text-[11px] text-muted-foreground">
          {all ? `All ${fmtInt(rows.length)} strikes.` : `${fmtInt(near.hidden)} more ${near.hidden === 1 ? 'strike' : 'strikes'}, each further from the chosen one.`}
          <Button size="xs" variant="ghost" onClick={() => setAll(!all)}>
            {all ? 'Show the nearest' : `All ${fmtInt(rows.length)} strikes`}
          </Button>
        </div>
      )}
    </div>
  )
}

/** The orders of one step with their fills or cancels (approved preview: sent and latency, contract, side, lots and child, filled and the wait, price and the quote used). */
function OrdersTable({ rows }: { rows: ChainOrder[] }) {
  return (
    <Table className="mt-1.5 text-foreground">
      <TableHeader>
        <TableRow className="[&>th]:h-6">
          <TableHead>Sent</TableHead>
          <TableHead>Contract</TableHead>
          <TableHead>Side</TableHead>
          <TableHead className="text-right">Lots</TableHead>
          <TableHead>Filled</TableHead>
          <TableHead className="text-right">Price</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row, i) => {
          const child = childOf(row, rows)
          const waited = waitedWords(row)
          const quote = quoteUsed(row)
          const live = liveOrderWords(row)
          const lotsSub = live?.tries ?? (child ? `child ${child}` : `${fmtInt(row.units)} units`)
          return (
            <TableRow key={row.order_id ?? `settlement-${i}`} className="align-top [&>td]:py-1">
              <TableCell>
                <TwoLine sub={row.latency_us !== null ? <span className="text-warning">latency {latencyWords(row.latency_us)}</span> : null}>
                  <span className="font-mono">{row.settlement ? 'settlement' : row.adjustment ? 'no order' : fmtClockMs(row.sent_at)}</span>
                </TwoLine>
              </TableCell>
              <TableCell>
                <TwoLine sub={live ? <span className="font-mono">{live.ref}</span> : null}>
                  <span className="font-mono">{row.contract}</span>
                </TwoLine>
              </TableCell>
              <TableCell>
                <span className={cn('font-medium', row.side === 'buy' ? 'text-success' : 'text-destructive')}>{row.side === 'buy' ? 'Buy' : 'Sell'}</span>
              </TableCell>
              <TableCell className="text-right">
                <TwoLine sub={lotsSub}>
                  <span className="font-mono">{row.lots !== null ? fmtInt(row.lots) : fmtInt(row.units)}</span>
                </TwoLine>
              </TableCell>
              <TableCell>
                {live?.state ? (
                  <TwoLine sub={live.state.sub}>
                    <span className={cn(live.state.tone === 'error' && 'text-destructive', live.state.tone === 'warn' && 'text-warning', live.state.tone === 'muted' && 'text-muted-foreground')}>
                      {live.state.text}
                    </span>
                  </TwoLine>
                ) : row.filled_at ? (
                  <TwoLine sub={live?.trades ?? (row.adjustment ? 'the broker’s position, taken by Check positions' : waited)}>
                    <span className="font-mono">{fmtClockMs(row.filled_at)}</span>
                  </TwoLine>
                ) : row.cancelled_at ? (
                  <TwoLine sub={row.cancel_reason}>
                    <span className="text-muted-foreground">cancelled {fmtClockMs(row.cancelled_at)}</span>
                  </TwoLine>
                ) : (
                  <span className="text-warning">waiting</span>
                )}
              </TableCell>
              <TableCell className="text-right">
                <TwoLine sub={live?.sent ?? quote}>
                  <span className="font-mono">{row.price !== null ? fmtPrice(row.price) : '—'}</span>
                </TwoLine>
              </TableCell>
            </TableRow>
          )
        })}
      </TableBody>
    </Table>
  )
}

/** A plan's rows: the plan with its strike table, then its margin check (approved preview: two rows). */
function PlanRows({ step, day }: { step: PlanStep; day: string | null }) {
  const words = planWords(step)
  const margin = marginWords(step)
  const table = step.strike_table && 'rows' in step.strike_table ? step.strike_table : null
  return (
    <>
      <Step time={stepTime(step.at, day)} icon={ListChecksIcon} title={words.title}>
        {words.text}
        {ownTrace(step.trace_id)}
        {table && <StrikeTableView rows={table.rows} chosen={table.chosen} />}
      </Step>
      {margin && (
        <Step
          time={stepTime(step.at, day)}
          icon={WalletIcon}
          tone={margin.tone}
          title={margin.tone === 'warn' ? <span className="text-warning">{margin.title}</span> : margin.title}
        >
          {margin.text}
        </Step>
      )}
    </>
  )
}

/** A close plan is told by its orders when the same run also opens legs (a reverse, a roll), as the preview shows. */
function foldedPlans(steps: ChainStep[]): Set<ChainStep> {
  const opening = new Set(steps.filter((s) => s.kind === 'plan' && s.step === 'open_legs').map((s) => (s as PlanStep).run_id))
  return new Set(steps.filter((s) => s.kind === 'plan' && s.step === 'close_legs' && opening.has(s.run_id) && s.outcome === 'placed'))
}

function ChainStepRows({ step, chain, onPick, onLink }: { step: ChainStep; chain: DecisionChain; onPick: (id: number) => void; onLink: (href: string) => void }) {
  const day = istDay(chain.line.at)
  switch (step.kind) {
    case 'message': {
      const words = messageWords(step)
      const own = step.message.decision_id !== chain.line.decision_id
      return (
        <Step time={stepTime(step.at, day)} icon={RadioIcon} title={words.title}>
          {words.facts}
          {own && (
            <>
              {' · its own chain '}
              <NumberLink id={step.message.decision_id} onPick={onPick} />
            </>
          )}
          {ownTrace(step.trace_id)}
          {step.body && <MessageBody body={step.body} />}
        </Step>
      )
    }
    case 'decided': {
      const words = decidedWords(step)
      const icon = step.trigger === 'message' ? GitBranchIcon : step.trigger === 'owner' ? UserIcon : ClockIcon
      return (
        <Step time={stepTime(step.at, day)} icon={icon} title={words.title}>
          {words.text}
          {ownTrace(step.trace_id)}
        </Step>
      )
    }
    case 'plan':
      return <PlanRows step={step} day={day} />
    case 'orders':
      return <OrdersRows step={step} day={day} />
    case 'changed': {
      const words = changedWords(step)
      const paused = step.status_before !== null && step.status_before !== step.status_after
      const icon = paused ? CirclePauseIcon : step.tone === 'ok' ? CircleCheckIcon : step.tone === 'error' ? OctagonXIcon : ArrowRightIcon
      const runHref = `/running?run=${step.run_id}`
      return (
        <Step time={stepTime(step.at, day)} icon={icon} tone={paused && step.status_after !== 'following' ? 'error' : step.tone} title={words.title}>
          {words.text}
          {step.alert && (
            <>
              {words.text ? ' · ' : ''}alert: {step.alert} ·{' '}
              <button type="button" onClick={() => onLink(runHref)} className="rounded-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
                Open the run
              </button>
            </>
          )}
          {ownTrace(step.trace_id)}
        </Step>
      )
    }
    case 'alert':
      return (
        <Step time={stepTime(step.at, day)} icon={step.level === 'error' ? OctagonXIcon : TriangleAlertIcon} tone={step.level === 'error' ? 'error' : 'warn'} title={`Alert: ${step.title}`}>
          {step.text}
        </Step>
      )
  }
}

function OrdersRows({ step, day }: { step: OrdersStep; day: string | null }) {
  const allFilled = step.rows.every((row) => row.filled_at !== null)
  const live = step.rows.some((row) => row.live !== null || row.adjustment)
  const title = ordersTitle(step.what_for, step.rows)
  return (
    <Step
      time={stepTime(step.at, day)}
      icon={ArrowLeftRightIcon}
      tone={allFilled ? 'ok' : 'warn'}
      title={
        live ? (
          <span className="inline-flex flex-wrap items-center gap-1.5">
            <ModeBadge mode="live" size="sm" />
            {title}
          </span>
        ) : (
          title
        )
      }
    >
      {ownTrace(step.trace_id)}
      <OrdersTable rows={step.rows} />
    </Step>
  )
}

/** The audit entries that carry the number; a decision at the open has none of its own (its message's are under its number). */
function AuditRows({ chain, onPick }: { chain: DecisionChain; onPick: (id: number) => void }) {
  const kept = chain.line.trigger === 'kept_message' ? chain.line.message : null
  if (chain.audit.length === 0)
    return (
      <Step time="Audit" icon={ScrollTextIcon} title={`No audit entry carries ${decisionRef(chain.line.decision_id)}`}>
        {kept ? (
          <>
            the message’s entries (alert received, decision recorded) are under <NumberLink id={kept.decision_id} onPick={onPick} />
          </>
        ) : null}
      </Step>
    )
  return (
    <Step time="Audit" icon={ScrollTextIcon} title={`Audit: ${fmtInt(chain.audit.length)} ${chain.audit.length === 1 ? 'entry' : 'entries'}`}>
      {chain.audit.map((row, i) => (
        <span key={row.audit_id}>
          {i > 0 && ' · '}
          <span className="font-mono">{fmtClockMs(row.at)}</span> {whoWord(row.actor)} · {row.words}
        </span>
      ))}
    </Step>
  )
}

export type ChainCardProps = {
  chain: DecisionChain
  onPick: (id: number) => void
  onLink: (href: string) => void
  onOrders: (decisionId: number, day: string, runId: string | null) => void
}

/** The picked decision's chain, its head and its steps. */
export function ChainCard({ chain, onPick, onLink, onOrders }: ChainCardProps) {
  const line = chain.line
  const outcome = decisionOutcome(line)
  const folded = foldedPlans(chain.steps)
  const runs = [...new Map(line.runs.map((run) => [run.run_id, run])).values()]
  const orders = chain.steps.filter((s): s is Extract<ChainStep, { kind: 'orders' }> => s.kind === 'orders')
  const placed = (row: ChainOrder) => !row.settlement && !row.adjustment
  const orderCount = orders.reduce((n, s) => n + s.rows.filter(placed).length, 0)
  const filled = orders.reduce((n, s) => n + s.rows.filter((row) => placed(row) && row.filled_at !== null).length, 0)
  const day = istDay(line.at) ?? ''
  const oneRun = runs.length === 1 ? runs[0]! : null
  return (
    <Card className="gap-2.5 py-3.5" aria-label={`Chain of ${decisionRef(line.decision_id)}`}>
      <div className="flex items-start gap-3 px-4">
        <div className="min-w-0">
          <div className="font-mono text-xl leading-tight font-semibold">{decisionRef(line.decision_id)}</div>
          <div className="mt-1 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-muted-foreground">
            <StatusBadge tone={outcome.tone}>{outcome.word}</StatusBadge>
            <span>{triggerWords(line.trigger)}</span>
            {runs.map((run) => (
              <span key={run.run_id}>
                {'· '}
                <button type="button" onClick={() => onLink(`/running?run=${run.run_id}`)} className="rounded-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30">
                  {run.label}
                </button>
              </span>
            ))}
            <span>· {decisionWhat(line)}</span>
            {orderCount > 0 && <span>· {orderCount === filled ? `${fmtInt(orderCount)} ${orderCount === 1 ? 'order, filled' : 'orders, all filled'}` : `${fmtInt(orderCount)} orders, ${fmtInt(filled)} filled`}</span>}
            <span>
              · trace <Trace id={chain.trace_id} />
            </span>
          </div>
          {chain.decided_at_open.length > 0 && (
            <div className="mt-1 text-muted-foreground">
              Kept for the open, then decided at the open as{' '}
              {chain.decided_at_open.map((link, i) => (
                <span key={link.decision_id}>
                  {i > 0 && ', '}
                  <NumberLink id={link.decision_id} onPick={onPick} /> ({link.run_label}, {fmtClockMs(link.at)})
                </span>
              ))}
            </div>
          )}
        </div>
        <div className="ml-auto flex flex-none gap-1.5">
          {orderCount > 0 && (
            <Button size="sm" variant="outline" onClick={() => onOrders(line.decision_id, day, oneRun?.run_id ?? null)}>
              <ClipboardListIcon data-icon="inline-start" />
              Orders of {decisionRef(line.decision_id)}
            </Button>
          )}
          {oneRun && (
            <Button size="sm" variant="outline" onClick={() => onLink(`/running?run=${oneRun.run_id}`)}>
              Open the run
              <ArrowUpRightIcon data-icon="inline-end" />
            </Button>
          )}
        </div>
      </div>
      <ol className="flex flex-col px-4" aria-label="The chain, in time order">
        {chain.steps
          .filter((step) => !folded.has(step))
          .map((step, i) => (
            <ChainStepRows key={`${step.kind}-${i}`} step={step} chain={chain} onPick={onPick} onLink={onLink} />
          ))}
        <AuditRows chain={chain} onPick={onPick} />
      </ol>
    </Card>
  )
}
