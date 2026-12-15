// Instruments (brief ALG-5 part 5b, approved preview docs/design/screens/instruments): today's instrument list with
// every instrument that has options, one instrument's details and expiries, picking the instruments to trade within
// the subscription limit (rules I1-I3, P5), the trading calendar and the changes since the last list.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ChartLineIcon, DownloadIcon, TriangleAlertIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Meter, PageHeader } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { WarningAlert } from '@/components/app/surfaces'
import { EngineError, engine } from '@/lib/engine/api'
import { acceptStatus, useInstrumentDetails, useInstruments } from '@/lib/engine/marketData'
import type { ChangeRow, InstrumentDetails, InstrumentsView, SubscriptionsView } from '@/lib/engine/types'
import { fmtDate, fmtInt, fmtTime } from '@/lib/format'
import { usePref } from '@/lib/prefs'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { CalendarCard, ChangesCard } from './CalendarCard'
import { DetailsCard } from './DetailsCard'
import { ListCard, type Selected } from './ListCard'

/** Refusals of a pick that the details card explains in place (rules I2, P5); anything else is a toast. */
const PICK_REFUSALS = new Set(['instruments.pick_refused', 'instruments.no_list', 'instruments.not_listed', 'market_data.not_connected', 'market_data.no_spot'])

/** The lot size changes of picked instruments the user has dismissed today, by changeKey. */
const DISMISSED_PREF = 'instruments.dismissed-lot-changes'
const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.every((x) => typeof x === 'string')

/** One lot size change of one day's list, as the dismissed preference keeps it. */
export const changeKey = (day: string, r: ChangeRow) => `${day}|${r.exchange}|${r.name}|${r.from_expiry ?? 'every'}|${r.after ?? ''}`

/** Lot size changes of picked instruments in today's list that are not dismissed (rule L7, PICK 9). */
export function lotChangeBanners(view: InstrumentsView, dismissed: string[]): ChangeRow[] {
  const day = view.list?.trading_day
  if (!day) return []
  return view.changes.rows.filter((r) => r.change === 'lot_size' && r.picked && !dismissed.includes(changeKey(day, r)))
}

/** The instrument shown first: the selected one while it is listed, else the first picked, else the first. */
export function selectedOrDefault(view: InstrumentsView | undefined, selected: Selected | null): Selected | null {
  const rows = view?.rows ?? []
  if (selected && rows.some((r) => r.exchange === selected.exchange && r.name === selected.name)) return selected
  const first = rows.find((r) => r.picked) ?? rows[0]
  return first ? { exchange: first.exchange, name: first.name } : null
}

function Subscriptions({ s }: { s: SubscriptionsView }) {
  return (
    <div className="flex items-center gap-1.5" title="In use now; the busiest case is every picked instrument with two expiries streaming">
      <span className="text-muted-foreground">Subscriptions</span>
      <span className="font-mono">{fmtInt(s.in_use)}</span>
      <span className="text-muted-foreground">in use, up to</span>
      <span className="font-mono">{fmtInt(s.busiest)}</span>
      {s.limit === null ? (
        <span className="text-muted-foreground">(the limit is known after the first subscription)</span>
      ) : (
        <>
          <span className="text-muted-foreground">of</span>
          <span className="font-mono">{fmtInt(s.limit)}</span>
          <Meter used={s.in_use} busiest={s.busiest} limit={s.limit} />
        </>
      )}
    </div>
  )
}

/** Why there is no list to pick from, and when one comes (rules L1, L3). */
export function noListWords(view: InstrumentsView): string {
  const c = view.calendar
  const last = view.last_list_day ? ` The last list, from ${fmtDate(view.last_list_day)}, is not used for trading today.` : ''
  if (c.today_kind === 'weekend' || c.today_kind === 'holiday')
    return `Today is not a trading day, so no list is downloaded. The next one comes at 08:30 IST on ${fmtDate(c.next_trading_day)}, once Market Data is connected.`
  if (c.today_kind === 'unknown') return `Today is not in the trading calendar, so no list is downloaded until its holiday file is added.${last}`
  return `It is downloaded at 08:30 IST on each trading day once Market Data is connected, and tried again every 2 minutes.${last}`
}

function NoList({ view, onOpenMarketData }: { view: InstrumentsView; onOpenMarketData: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Instruments with options</CardTitle>
      </CardHeader>
      <Empty className="py-8">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <DownloadIcon />
          </EmptyMedia>
          <EmptyTitle>Today’s instrument list is not here yet</EmptyTitle>
          <EmptyDescription className="max-w-[470px]">{noListWords(view)}</EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button variant="outline" onClick={onOpenMarketData}>
            <ChartLineIcon data-icon="inline-start" />
            Open Market Data
          </Button>
        </EmptyContent>
      </Empty>
    </Card>
  )
}

function LotChangeBanner({ row, onDismiss }: { row: ChangeRow; onDismiss: () => void }) {
  const from = row.from_expiry ? ` from the ${fmtDate(row.from_expiry)} expiry` : ''
  return (
    <WarningAlert className="w-auto" role="status">
      <TriangleAlertIcon />
      <AlertTitle>
        {row.name} lot size changes from {fmtInt(Number(row.before))} to {fmtInt(Number(row.after))}
        {from} (today’s list).
      </AlertTitle>
      <AlertDescription>
        Runs keep their lots; a position rolled into {row.from_expiry ? 'that expiry' : 'a new expiry'} trades {fmtInt(Number(row.after))} units a lot.
      </AlertDescription>
      <AlertAction>
        <Button size="sm" variant="outline" onClick={onDismiss}>
          Dismiss
        </Button>
      </AlertAction>
    </WarningAlert>
  )
}

export type InstrumentsViewProps = {
  view?: InstrumentsView
  error: unknown
  onRetry: () => void
  selected: Selected | null
  onSelect: (s: Selected) => void
  details?: InstrumentDetails
  detailsError: unknown
  onRetryDetails: () => void
  onPick: () => Promise<void>
  onUnpick: () => Promise<void>
  pickRefused: string | null
  dismissed: string[]
  onDismiss: (key: string) => void
  onOpenMarketData: () => void
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function InstrumentsPageView(p: InstrumentsViewProps) {
  const { view } = p
  const list = view?.list ?? null
  const description = list
    ? `From today’s instrument list, downloaded ${fmtTime(list.downloaded_at)} IST. Pick the instruments to trade.`
    : 'Pick the instruments to trade from today’s instrument list.'
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader title="Instruments" description={description} actions={view && list ? <Subscriptions s={view.subscriptions} /> : undefined} />
      {!view && !p.error && (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]" aria-busy="true" aria-label="Loading">
          <Skeleton className="h-96" />
          <Skeleton className="h-96" />
        </div>
      )}
      {!view && <ErrorState error={p.error} what="Could not read the instrument list" onRetry={p.onRetry} className="w-auto" />}
      {view && !list && (
        <>
          <NoList view={view} onOpenMarketData={p.onOpenMarketData} />
          <div className="grid items-start gap-4 lg:grid-cols-2">
            <CalendarCard calendar={view.calendar} />
          </div>
        </>
      )}
      {view && list && (
        <>
          {lotChangeBanners(view, p.dismissed).map((r) => (
            <LotChangeBanner key={changeKey(list.trading_day, r)} row={r} onDismiss={() => p.onDismiss(changeKey(list.trading_day, r))} />
          ))}
          <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
            <ListCard view={view} selected={p.selected} onSelect={p.onSelect} />
            {p.selected && (
              <DetailsCard
                key={`${p.selected.exchange} ${p.selected.name}`}
                details={p.details}
                error={p.detailsError}
                onRetry={p.onRetryDetails}
                today={view.calendar.today}
                onPick={p.onPick}
                onUnpick={p.onUnpick}
                pickRefused={p.pickRefused}
              />
            )}
          </div>
          <div className="grid items-start gap-4 lg:grid-cols-2">
            <CalendarCard calendar={view.calendar} />
            <ChangesCard view={view} />
          </div>
        </>
      )}
    </div>
  )
}

/** A failed action: what failed, the engine's words and the trace id (standard 9.10). */
function failed(what: string, error: unknown) {
  const body = error instanceof EngineError ? `${error.problem.detail} (trace id ${error.problem.trace_id})` : error instanceof Error ? error.message : String(error)
  toast.push({ tone: 'bad', title: what, body })
}

export function InstrumentsPage() {
  const qc = useQueryClient()
  const instruments = useInstruments()
  const [chosen, setChosen] = useState<Selected | null>(null)
  const selected = selectedOrDefault(instruments.data, chosen)
  const details = useInstrumentDetails(selected)
  // a refusal belongs to the instrument it was about
  const [refusal, setRefusal] = useState<{ of: Selected; text: string } | null>(null)
  const pickRefused = refusal && selected && refusal.of.exchange === selected.exchange && refusal.of.name === selected.name ? refusal.text : null
  const [dismissed, setDismissed] = usePref<string[]>(DISMISSED_PREF, [], isStrings)
  const today = instruments.data?.list?.trading_day
  const change = (what: 'pick' | 'unpick') => async () => {
    if (!selected) return
    setRefusal(null)
    try {
      const call = what === 'pick' ? engine.pickInstrument : engine.unpickInstrument
      acceptStatus(qc, await call(selected.exchange, selected.name))
    } catch (error) {
      if (what === 'pick' && error instanceof EngineError && PICK_REFUSALS.has(error.problem.code)) setRefusal({ of: selected, text: error.problem.detail })
      else failed(`Could not ${what} ${selected.name}`, error)
    }
  }
  return (
    <InstrumentsPageView
      view={instruments.data}
      error={instruments.error}
      onRetry={() => void instruments.refetch()}
      selected={selected}
      onSelect={setChosen}
      details={details.data}
      detailsError={details.error}
      onRetryDetails={() => void details.refetch()}
      onPick={change('pick')}
      onUnpick={change('unpick')}
      pickRefused={pickRefused}
      // only today's dismissals are kept, so the list does not grow
      dismissed={dismissed}
      onDismiss={(key) => setDismissed([...dismissed.filter((k) => today !== undefined && k.startsWith(`${today}|`)), key])}
      onOpenMarketData={() => workspace.open('/market-data')}
    />
  )
}
