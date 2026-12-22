// One instrument's details (approved Instruments preview: NIFTY picked, BANKNIFTY to pick, MIDCPNIFTY not tradable,
// a lot size change): spot, lot size, freeze quantity, strike gap, every expiry with what it means today, and what
// picking it costs in subscriptions (rule P5, PICK 3) with Pick or Unpick.
import { useState } from 'react'
import { CircleXIcon, PinIcon, PinOffIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge, type Tone } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { DangerAlert } from '@/components/app/surfaces'
import { readinessBadge } from '@/components/app/marketWords'
import type { Day, ExpiryRow, InstrumentDetails } from '@/lib/engine/types'
import { fmtDate, fmtDateTime, fmtDecimal, fmtInt, fmtLongDate, fmtPrice } from '@/lib/format'
import { cn } from '@/lib/utils'

/** Expiries shown before "Show all". */
const FIRST_EXPIRIES = 6

/** The day after `day` ("2026-12-14" → "2026-12-15"). */
function nextDay(day: Day): Day {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number]
  return new Date(Date.UTC(y, m - 1, d + 1)).toISOString().slice(0, 10)
}

/** What an expiry means today, as badges (rules E1-E3, L4, L7). */
export function expiryBadges(e: ExpiryRow, today: Day): { tone: Tone; word: string }[] {
  const badges: { tone: Tone; word: string }[] = []
  if (e.closed) badges.push({ tone: 'destructive', word: e.closed === 'holiday' ? 'Holiday in calendar' : 'Falls on a weekend' })
  if (e.role === 'new_trades') badges.push({ tone: 'success', word: 'New trades today' })
  if (e.role === 'expiring_today') badges.push({ tone: 'warning', word: 'Expiring today' })
  if (e.role === 'expiring_next_trading_day') badges.push({ tone: 'warning', word: e.expiry === nextDay(today) ? 'Expiring tomorrow' : 'Expiring next trading day' })
  if (e.lot_size_differs && e.lot_size !== null) badges.push({ tone: 'warning', word: `Lot size ${e.lot_size}` })
  return badges
}

/** The expiries shown before "Show all": the next six, and the first with another lot size if it is later. */
export function firstExpiries(expiries: ExpiryRow[]): ExpiryRow[] {
  const first = expiries.slice(0, FIRST_EXPIRIES)
  const other = expiries.find((e) => e.lot_size_differs)
  return other && !first.includes(other) ? [...first, other] : first
}

function subLine(d: InstrumentDetails): string {
  if (d.pick) {
    const need = d.pick.need
    const twoExpiries = need !== null && need.today > need.normal
    const today = need ? ` (${twoExpiries ? '2 expiries' : '1 expiry'}; ${fmtInt(need.normal)} on a normal day)` : ''
    const subscriptions = `${fmtInt(d.pick.streaming)} ${d.pick.streaming === 1 ? 'subscription' : 'subscriptions'}`
    const streaming = d.problems.length ? 'only its spot streams until it is tradable again' : `streaming ${subscriptions} today${today}`
    return `Picked ${fmtDateTime(d.pick.picked_at)} · ${streaming}`
  }
  const need = d.picking?.need
  if (!need) return 'Not picked · its subscriptions are known once its spot price is'
  const free = d.picking?.free
  const freeWords = free === null || free === undefined ? 'the limit is known after the first subscription' : `${fmtInt(free)} free at the busiest`
  return `Not picked · picking it streams ${fmtInt(need.normal)} subscriptions (${fmtInt(need.normal_strikes)} strikes × 2, plus spot), up to ${fmtInt(need.busiest)} on the day before its expiry; ${freeWords}`
}

export type DetailsProps = {
  details?: InstrumentDetails
  error: unknown
  onRetry: () => void
  today: Day
  onPick: () => Promise<void>
  onUnpick: () => Promise<void>
  /** the engine's words when the last pick was refused (rule P5) */
  pickRefused: string | null
}

export function DetailsCard({ details: d, error, onRetry, today, onPick, onUnpick, pickRefused }: DetailsProps) {
  const [busy, setBusy] = useState(false)
  const [showAll, setShowAll] = useState(false)
  if (!d)
    return (
      <Card className="gap-3 px-4">
        {error ? <ErrorState error={error} what="Could not read the instrument" onRetry={onRetry} /> : <Skeleton className="h-64" aria-busy="true" aria-label="Loading" />}
      </Card>
    )
  const act = (call: () => Promise<void>) => () => {
    setBusy(true)
    void call().finally(() => setBusy(false))
  }
  const shown = showAll ? d.expiries : firstExpiries(d.expiries)
  const readiness = d.pick ? readinessBadge(d.pick.readiness) : null
  return (
    <Card className="gap-3 pb-1">
      <div className="flex flex-wrap items-center gap-2 px-4">
        <span className="mr-0.5 text-lg font-semibold">{d.name}</span>
        <StatusBadge tone="neutral">{d.exchange} F&amp;O</StatusBadge>
        <StatusBadge tone="neutral">{d.kind === 'index' ? 'Index' : 'Stock'}</StatusBadge>
        {d.problems.length > 0 ? (
          <StatusBadge tone="destructive">Not tradable today</StatusBadge>
        ) : (
          readiness && (
            <StatusBadge tone={readiness.tone} title={readiness.why}>
              {readiness.word}
            </StatusBadge>
          )
        )}
        <span className="flex-1" />
        {d.pick ? (
          <Button variant="outline" disabled={busy} onClick={act(onUnpick)}>
            {busy ? <Spinner data-icon="inline-start" /> : <PinOffIcon data-icon="inline-start" />}
            Unpick
          </Button>
        ) : (
          <Button disabled={busy} onClick={act(onPick)}>
            {busy ? <Spinner data-icon="inline-start" /> : <PinIcon data-icon="inline-start" />}
            Pick to trade
          </Button>
        )}
      </div>
      <p className={cn('-mt-1.5 px-4 text-muted-foreground', d.picking && !d.picking.fits && 'text-destructive')}>{subLine(d)}</p>
      {pickRefused && !d.pick && (
        <DangerAlert className="mx-4 w-auto">
          <CircleXIcon />
          <AlertDescription>
            <b className="font-medium">Not picked.</b> {pickRefused}
          </AlertDescription>
        </DangerAlert>
      )}
      {d.problems.length > 0 && (
        <DangerAlert className="mx-4 w-auto">
          <CircleXIcon />
          <AlertDescription>
            <b className="font-medium">{d.problems.join(' ')}</b> Nothing new opens on {d.name} today.
          </AlertDescription>
        </DangerAlert>
      )}
      <KeyValues
        rows={[
          {
            name: 'Spot',
            value: d.spot ? (
              <>
                <span className="font-mono">{fmtPrice(d.spot.value)}</span>
                <span className="text-muted-foreground">
                  {d.spot.name}, {d.spot.exchange} cash segment
                </span>
              </>
            ) : (
              <span className="text-muted-foreground">not known</span>
            ),
          },
          {
            name: 'Lot size',
            value: (
              <>
                <span className="font-mono">{fmtInt(d.lot_size)}</span> units
                {d.lot_size_change && (
                  <span className="text-warning">
                    ({d.lot_size_change.lot_size} from the {fmtLongDate(d.lot_size_change.from_expiry)} expiry)
                  </span>
                )}
              </>
            ),
          },
          {
            name: 'Freeze quantity',
            value: (
              <>
                <span className="font-mono">{fmtInt(d.freeze_quantity)}</span>
                {d.largest_order && (
                  <span className="text-muted-foreground">
                    largest order {fmtInt(d.largest_order.lots)} lots ({fmtInt(d.largest_order.units)} units)
                  </span>
                )}
              </>
            ),
          },
          {
            name: 'Strike gap',
            value: (
              <>
                <span className="font-mono">{fmtDecimal(d.strike_gap)}</span> near spot
              </>
            ),
          },
          { name: 'Tick size', value: <span className="font-mono">{fmtDecimal(d.tick_size)}</span> },
          { name: 'Expiries', value: `${d.expiries.length} listed, ${d.expiry_kinds}` },
        ]}
      />
      <p className="-mb-1 px-4 text-xs font-medium">Expiries</p>
      <Table aria-label={`${d.name} expiries`}>
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="pl-4 text-muted-foreground">Expiry</TableHead>
            <TableHead className="text-muted-foreground">Kind</TableHead>
            <TableHead className="text-right text-muted-foreground">Lot</TableHead>
            <TableHead className="text-right text-muted-foreground">Freeze qty</TableHead>
            <TableHead className="pr-4 text-muted-foreground">Today</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {shown.map((e) => (
            <TableRow key={e.expiry} className={cn('h-7', e.lot_size_differs && 'bg-primary/9')}>
              <TableCell className="py-0 pl-4 font-mono">{fmtDate(e.expiry)}</TableCell>
              <TableCell className="py-0 text-muted-foreground">{e.kind === 'weekly' ? 'Weekly' : 'Monthly'}</TableCell>
              <TableCell className={cn('py-0 text-right font-mono', e.lot_size_differs && 'text-warning')}>{fmtInt(e.lot_size)}</TableCell>
              <TableCell className="py-0 text-right font-mono">{fmtInt(e.freeze_quantity)}</TableCell>
              <TableCell className="py-0 pr-4">
                <span className="flex flex-wrap gap-1">
                  {expiryBadges(e, today).map((b) => (
                    <StatusBadge key={b.word} tone={b.tone} title={b.word === 'Holiday in calendar' && e.holiday_name ? e.holiday_name : undefined}>
                      {b.word}
                    </StatusBadge>
                  ))}
                </span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      {d.expiries.length > FIRST_EXPIRIES && (
        <p className="flex items-center gap-2 px-4 pb-2.5 text-muted-foreground">
          {showAll
            ? `Showing all ${d.expiries.length}.`
            : shown.length > FIRST_EXPIRIES
              ? `Showing ${shown.length} of ${d.expiries.length}: the next ${FIRST_EXPIRIES} and the first with another lot size.`
              : `Showing the next ${FIRST_EXPIRIES} of ${d.expiries.length}.`}
          <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={() => setShowAll((v) => !v)}>
            {showAll ? 'Show fewer' : 'Show all'}
          </Button>
        </p>
      )}
    </Card>
  )
}
