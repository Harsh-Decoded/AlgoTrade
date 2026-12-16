// Running strategies' confirmations (brief ALG-8 F1, F3, F4; approved preview, Dialog chips): Pause signals, Stop &
// square off and Check positions. Each names the run, its strategy, instrument and client account, what it holds and
// PAPER (addendum F.4). Resume asks nothing (F1). Check positions reads the paper ledger when it opens.
import { useState } from 'react'
import { ListChecksIcon, OctagonXIcon, PauseIcon } from 'lucide-react'
import { FieldLabel } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Skeleton } from '@/components/ui/skeleton'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { AskDialog } from '@/components/app/ask'
import { ModeBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { OrderSide, Pl } from '@/components/app/runParts'
import { heldDirection, holdsBrief, holdsFullWords, squareOffWords } from '@/components/app/runWords'
import { ErrorState } from '@/components/app/states'
import type { PositionsCheck, RunCard } from '@/lib/engine/types'
import { fmtInt, fmtPrice } from '@/lib/format'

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
  return (
    <AskDialog
      title={`Stop ${card.label} and square off?`}
      confirm="Stop and square off"
      icon={<OctagonXIcon data-icon="inline-start" />}
      wide
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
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
      <p>
        {order ? `The orders go out at once, in the plan’s order: ${order}. ` : out ? '' : 'It holds nothing, so no order goes out. '}
        {out || order ? 'Orders already out finish first. ' : ''}The run ends Stopped and is not followed again; its records stay.
      </p>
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
  const order = check ? squareOffWords(check.lines) : null
  const squareOffBody = order ? `${order.charAt(0).toUpperCase()}${order.slice(1)}. ${after}, holding nothing.` : `Nothing to square off. ${after}, holding nothing.`
  const takeBody = check?.can_take
    ? `${check.take_words}. ${check.is_stopped ? 'The run stays Stopped.' : 'The run is then Paused and its timers work again.'}`
    : (check?.cannot_take ?? 'Only a whole position: both legs with the same strike, expiry and quantity.')
  const confirm = choice === 'take' ? (check?.is_stopped ? 'Take it' : 'Take it and pause') : check?.is_stopped ? 'Square off' : 'Square off and pause'
  return (
    <AskDialog
      title={`Check positions: ${card.label}`}
      lead={<RunLead card={card} tail={`${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`} />}
      confirm={confirm}
      tone={choice === 'take' ? 'primary' : 'destructive'}
      icon={choice === 'take' ? <ListChecksIcon data-icon="inline-start" /> : <OctagonXIcon data-icon="inline-start" />}
      wide
      disabled={!check || choice === null}
      onConfirm={() => (choice === 'take' ? onTake() : onSquareOff())}
      onCancel={onCancel}
    >
      {error ? (
        <ErrorState error={error} onRetry={onRetry} what="Could not read the paper ledger" />
      ) : !check ? (
        <div className="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
          <Skeleton className="h-4 w-4/5" />
          <Skeleton className="h-16" />
        </div>
      ) : (
        <>
          <KeyValues className="px-0 text-foreground" rows={[{ name: 'The run’s record', value: check.record }]} />
          <div className="flex flex-col gap-1.5">
            <span className="font-medium text-muted-foreground">The paper ledger holds for this run</span>
            <LedgerLines check={check} />
          </div>
          <RadioGroup value={choice ?? ''} onValueChange={(v) => setPicked(v as CheckChoice)} aria-label="What to do" className="gap-1.5">
            <Choice value="square_off" title="Square off what it holds" body={squareOffBody} disabled={!check.can_square_off} />
            <Choice value="take" title="Take it as the run’s position" body={takeBody} disabled={!check.can_take} />
          </RadioGroup>
        </>
      )}
    </AskDialog>
  )
}
