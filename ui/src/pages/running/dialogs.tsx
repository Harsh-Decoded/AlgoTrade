// Running strategies' confirmations (brief ALG-8 F1, F3, F4; approved preview, Dialog chips): Pause signals, Stop &
// square off and Check positions. Each names the run, its strategy, instrument and client account, what it holds and
// its mode (addendum F.4). Resume asks nothing (F1). Check positions reads the paper ledger when it opens; for a live
// run, the client account's positions at the broker (brief ALG-9 E5, approved live preview).
import { useState } from 'react'
import { ListChecksIcon, OctagonXIcon, PauseIcon, RefreshCwIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { FieldLabel } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { AskDialog } from '@/components/app/ask'
import { LiveBar, ModeBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { OrderSide, Pl } from '@/components/app/runParts'
import { brokerSquareOffWords, heldDirection, holdsBrief, holdsFullWords, liveOrdersSentence, signedUnits, squareOffWords } from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import type { BrokerCheck, PositionsCheck, RunCard } from '@/lib/engine/types'
import { fmtInt, fmtPrice, fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'

/** "[PAPER] ADC TF on NIFTY · CLIENT-04 · holds Long in 15 Dec 24250, 77 lots": a dialog's first line. */
function RunLead({ card, tail }: { card: RunCard; tail?: string }) {
  return (
    <span className="flex flex-wrap items-center gap-1.5">
      <ModeBadge mode={card.mode} size="sm" />
      <span>
        {card.strategy_name} on {card.instrument} · {card.account_name}
        {tail ? ` · ${tail}` : ''}
      </span>
    </span>
  )
}

/** Pause signals (F1): messages are logged and not followed; the hedge, the roll and max loss keep working. */
export function PauseDialog({ card, today, onConfirm, onCancel }: { card: RunCard; today: string; onConfirm: () => Promise<void>; onCancel: () => void }) {
  const s = card.settings
  const timed = s.hedge_on ? `The hedge (${s.hedge_buy_at} buy, ${s.hedge_sell_at} sale), the ${s.roll_at} roll and max loss keep working` : `The ${s.roll_at} roll and max loss keep working`
  const direction = heldDirection(card)
  return (
    <AskDialog
      title={`Pause ${card.label}?`}
      lead={<RunLead card={card} tail={`holds ${holdsBrief(card, today)}`} />}
      confirm="Pause signals"
      tone="primary"
      icon={<PauseIcon data-icon="inline-start" />}
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
      <p>
        While it is paused, {card.strategy_name}’s messages are logged and not followed, and the missing-signal watch is off. {timed}
        {direction ? `, and the ${direction} is kept.` : '.'}
      </p>
      <p>Resume asks nothing: the next message is matched and the run trades if it differs from what it holds.</p>
    </AskDialog>
  )
}

/** Stop & square off (F3): the orders go out at once, buy orders first; the run ends Stopped and keeps its records. */
export function StopDialog({ card, onConfirm, onCancel }: { card: RunCard; onConfirm: () => Promise<void>; onCancel: () => void }) {
  const order = squareOffWords(card.positions)
  const out = card.positions.some((p) => p.waiting)
  const live = card.mode === 'live' && card.live_orders !== null
  return (
    <AskDialog
      title={`Stop ${card.label} and square off?`}
      confirm={live ? 'Stop and square off LIVE' : 'Stop and square off'}
      icon={<OctagonXIcon data-icon="inline-start" />}
      wide
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
      {live && <LiveBar>Real orders at the broker for {card.account_name}.</LiveBar>}
      <KeyValues
        className="px-0 text-foreground"
        rows={[
          {
            name: 'Run',
            value: (
              <>
                {card.label} <ModeBadge mode={card.mode} size="sm" />
              </>
            ),
          },
          { name: 'Instrument', value: `${card.instrument} · ${card.strategy_name}` },
          { name: 'Client account', value: card.account_name },
          { name: 'Holds', value: holdsFullWords(card) },
        ]}
      />
      {live && card.live_orders ? (
        <p>
          {order ? `The orders go to the broker at once, in the plan’s order: ${order}, each ${liveOrdersSentence(card.live_orders)}. ` : out ? '' : 'It holds nothing, so no order goes out. '}
          {out || order ? 'Orders already out finish first. ' : ''}
          {order ? 'The run ends Stopped once the broker confirms the fills; its records stay.' : 'The run ends Stopped and is not followed again; its records stay.'}
        </p>
      ) : (
        <p>
          {order ? `The orders go out at once, in the plan’s order: ${order}. ` : out ? '' : 'It holds nothing, so no order goes out. '}
          {out || order ? 'Orders already out finish first. ' : ''}The run ends Stopped and is not followed again; its records stay.
        </p>
      )}
    </AskDialog>
  )
}

type CheckChoice = 'square_off' | 'take'

const NUMBER = 'text-right font-mono tabular-nums'

/** The paper ledger's lines for the run, as Check positions shows them. */
function LedgerLines({ check }: { check: PositionsCheck }) {
  if (check.lines.length === 0) return <p className="text-foreground">The paper ledger holds nothing for this run.</p>
  return (
    <Table className="text-foreground">
      <TableHeader>
        <TableRow>
          <TableHead>Contract</TableHead>
          <TableHead>Side</TableHead>
          <TableHead className="text-right">Lots</TableHead>
          <TableHead className="text-right">Avg price</TableHead>
          <TableHead className="text-right">LTP</TableHead>
          <TableHead className="text-right">P&amp;L</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {check.lines.map((line) => (
          <TableRow key={`${line.kind}:${line.instrument_id}`}>
            <TableCell className="font-mono">{line.contract}</TableCell>
            <TableCell>{line.waiting ? <span className="text-warning">Order out</span> : <OrderSide side={line.side} />}</TableCell>
            <TableCell className={NUMBER}>{line.lots ?? fmtInt(line.units)}</TableCell>
            <TableCell className={NUMBER}>{line.average_price === null ? '—' : fmtPrice(line.average_price)}</TableCell>
            <TableCell className={NUMBER}>{line.last_price === null ? '—' : fmtPrice(line.last_price)}</TableCell>
            <TableCell className="text-right">
              <Pl value={line.pnl} />
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

/** A live run's contracts at the broker beside what it holds (E5): the difference in red. */
function BrokerLines({ broker, accountName }: { broker: BrokerCheck; accountName: string }) {
  return (
    <div className="flex flex-col gap-1.5">
      <span className="font-medium text-muted-foreground">
        {accountName} at the broker, for the contracts this run trades (read {fmtTime(broker.read_at)})
      </span>
      {broker.rows.length === 0 ? (
        <p className="text-foreground">The run holds nothing and the broker holds none of its contracts.</p>
      ) : (
        <Table className="text-foreground">
          <TableHeader>
            <TableRow>
              <TableHead>Contract</TableHead>
              <TableHead className="text-right">The run holds</TableHead>
              <TableHead className="text-right">The broker holds</TableHead>
              <TableHead className="text-right">Difference</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {broker.rows.map((row) => {
              const difference = row.broker_units - row.run_units
              return (
                <TableRow key={row.instrument_id}>
                  <TableCell className="font-mono">{row.contract}</TableCell>
                  <TableCell className={NUMBER}>{signedUnits(row.run_units)}</TableCell>
                  <TableCell className={NUMBER}>{signedUnits(row.broker_units)}</TableCell>
                  <TableCell className={cn(NUMBER, difference !== 0 && 'font-medium text-destructive')}>{difference === 0 ? 'none' : signedUnits(difference)}</TableCell>
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
      )}
      <p>
        {broker.others.length === 0
          ? `No other live run on ${accountName} trades these contracts, so the broker’s figures are this run’s alone.`
          : `The broker’s figures are less what ${broker.others.join(', ')} ${broker.others.length === 1 ? 'holds' : 'hold'} in these contracts.`}
      </p>
    </div>
  )
}

function Choice({ value, title, body, disabled }: { value: CheckChoice; title: string; body: string; disabled: boolean }) {
  return (
    <FieldLabel htmlFor={`check-${value}`} className="flex w-full items-start gap-2.5 rounded-md border px-3 py-2 font-normal has-data-checked:border-primary has-disabled:opacity-55">
      <RadioGroupItem value={value} id={`check-${value}`} disabled={disabled} className="mt-0.5" />
      <span className="flex flex-col gap-0.5">
        <span className="font-medium text-foreground">{title}</span>
        <span className="text-muted-foreground">{body}</span>
      </span>
    </FieldLabel>
  )
}

/**
 * Check positions (F4, K-13): the run's record beside what the paper ledger holds for it. A whole position can be taken
 * as the run's record; anything else can only be squared off. Either way the run is then Paused (a stopped run stays
 * Stopped) and you Resume or stop it.
 */
export function CheckPositionsDialog({
  card,
  check,
  error,
  onRetry,
  onSquareOff,
  onTake,
  onCancel,
}: {
  card: RunCard
  check: PositionsCheck | undefined
  error: unknown
  onRetry: () => void
  onSquareOff: () => Promise<void>
  onTake: () => Promise<void>
  onCancel: () => void
}) {
  const [picked, setPicked] = useState<CheckChoice | null>(null)
  const choice: CheckChoice | null = picked ?? (check ? (check.can_square_off ? 'square_off' : check.can_take ? 'take' : null) : null)
  const after = check?.is_stopped ? 'The run stays Stopped' : 'The run is then Paused'
  const broker = check?.broker ?? null
  const order = broker ? brokerSquareOffWords(broker.rows, card.lot_size, card.live_orders) : check ? squareOffWords(check.lines) : null
  const squareOffBody = order ? `${order.charAt(0).toUpperCase()}${order.slice(1)}. ${after}, holding nothing.` : `Nothing to square off. ${after}, holding nothing.`
  const takeBody = check?.can_take
    ? `${check.take_words}. ${check.is_stopped ? 'The run stays Stopped.' : 'The run is then Paused and its timers work again.'}`
    : (check?.cannot_take ?? 'Only a whole position: both legs with the same strike, expiry and quantity.')
  const live = broker ? ' LIVE' : ''
  const confirm = choice === 'take' ? (check?.is_stopped ? 'Take it' : 'Take it and pause') : check?.is_stopped ? `Square off${live}` : `Square off${live} and pause`
  return (
    <AskDialog
      title={`Check positions: ${card.label}`}
      lead={<RunLead card={card} tail={`${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`} />}
      confirm={confirm}
      tone={choice === 'take' ? 'primary' : 'destructive'}
      icon={choice === 'take' ? <ListChecksIcon data-icon="inline-start" /> : <OctagonXIcon data-icon="inline-start" />}
      wide
      disabled={!check || choice === null}
      extra={
        card.mode === 'live' && (
          <Button variant="outline" onClick={onRetry}>
            <RefreshCwIcon data-icon="inline-start" />
            Read again
          </Button>
        )
      }
      onConfirm={() => (choice === 'take' ? onTake() : onSquareOff())}
      onCancel={onCancel}
    >
      {error ? (
        <ErrorState error={error} onRetry={onRetry} what={card.mode === 'live' ? `Could not read ${card.account_name}’s positions at the broker` : 'Could not read the paper ledger'} />
      ) : !check ? (
        <div className="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
          <Skeleton className="h-4 w-4/5" />
          <Skeleton className="h-16" />
        </div>
      ) : (
        <>
          <KeyValues className="px-0 text-foreground" rows={[{ name: 'The run’s record', value: check.record }]} />
          {broker ? (
            <BrokerLines broker={broker} accountName={card.account_name} />
          ) : (
            <div className="flex flex-col gap-1.5">
              <span className="font-medium text-muted-foreground">The paper ledger holds for this run</span>
              <LedgerLines check={check} />
            </div>
          )}
          <RadioGroup value={choice ?? ''} onValueChange={(v) => setPicked(v as CheckChoice)} aria-label="What to do" className="gap-1.5">
            <Choice value="square_off" title={broker ? 'Square off what the broker still holds for it' : 'Square off what it holds'} body={squareOffBody} disabled={!check.can_square_off} />
            <Choice value="take" title={broker ? 'Take the broker’s position as the run’s record' : 'Take it as the run’s position'} body={takeBody} disabled={!check.can_take} />
          </RadioGroup>
        </>
      )}
    </AskDialog>
  )
}
