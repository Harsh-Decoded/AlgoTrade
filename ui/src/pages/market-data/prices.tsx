// The Market Data page's price cards (briefs ALG-5 part 5c and ALG-15, approved previews docs/design/screens/market-data):
// the spot prices (the header's NIFTY 50 and SENSEX plus each picked instrument's spot) and, per picked instrument, the
// calls and puts streamed in its 4% window, with the strike the rules would choose now, or why they do not stream yet.
// Read every second while shown.
import { useState } from 'react'
import { CircleXIcon, ClockIcon, HourglassIcon, ListIcon, TriangleAlertIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { StatusBadge } from '@/components/app/badges'
import { Segmented } from '@/components/app/segmented'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { ErrorState, LoadingRows } from '@/components/app/states'
import {
  closedNote,
  expiryRoleBadge,
  nearestRows,
  noStrikeNote,
  readinessBadge,
  reconnectNote,
  signedChange,
  spotBadge,
  strikeTag,
  subscribingNote,
} from '@/components/app/marketWords'
import { brand } from '@/lib/brand'
import type { ExpiryWindow, MarketDataStatus, PickView, PricesView, RequestsView, SpotRow, StrikeRowView, WindowView } from '@/lib/engine/types'
import { fmtDate, fmtPrice, fmtStrike, fmtTime, istDay, toMs } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'

const SPOT_NOTE = 'The header shows NIFTY 50 and SENSEX; each picked instrument adds its own spot.'
const WINDOW_TITLE = 'Option prices in the 4% window'
/** Strikes shown before Show all (approved preview). */
const NEAREST = 9

const HEAD = 'text-muted-foreground'

function PricesState({ prices, error, onRetry, what }: { prices?: PricesView; error: unknown; onRetry: () => void; what: string }) {
  if (prices) return null
  if (error) return <ErrorState error={error} what={what} onRetry={onRetry} className="mx-4 mb-3 w-auto" />
  return <LoadingRows rows={3} rowHeight={29} className="px-4 pb-3" />
}

function SpotTableRow({ row }: { row: SpotRow }) {
  const badge = spotBadge(row.state)
  const change = signedChange(row.change, row.change_percent)
  const dim = row.state.state === 'stale' || row.state.state === 'ahead_of_clock'
  return (
    <TableRow className={cn('h-7', dim && 'text-muted-foreground')}>
      <TableCell className="py-0 pl-4">{row.name}</TableCell>
      <TableCell className="py-0 text-muted-foreground">
        {row.exchange} {row.kind}
      </TableCell>
      <TableCell className="py-0 text-right font-mono">{fmtPrice(row.price)}</TableCell>
      <TableCell
        className={cn(
          'py-0 text-right font-mono',
          !dim && change?.direction === 'up' && 'text-success',
          !dim && change?.direction === 'down' && 'text-destructive',
        )}
      >
        {change?.text ?? '—'}
      </TableCell>
      <TableCell className="py-0 text-right font-mono">{fmtPrice(row.close)}</TableCell>
      <TableCell className="py-0 font-mono">{fmtTime(row.updated_at)}</TableCell>
      <TableCell className="py-0 pr-4">
        <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
      </TableCell>
    </TableRow>
  )
}

export function SpotCard({ prices, error, onRetry }: { prices?: PricesView; error: unknown; onRetry: () => void }) {
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Spot prices</CardTitle>
        <CardDescription>{SPOT_NOTE}</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        <PricesState prices={prices} error={error} onRetry={onRetry} what="Could not read the prices" />
        {prices && prices.spots.length === 0 && (
          <Empty className="py-6">
            <EmptyHeader>
              <EmptyTitle>No spot prices yet</EmptyTitle>
              <EmptyDescription>Spot prices stream once Market Data has logged in and read the index list.</EmptyDescription>
            </EmptyHeader>
          </Empty>
        )}
        {prices && prices.spots.length > 0 && (
          <Table aria-label="Spot prices">
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className={cn(HEAD, 'pl-4')}>Instrument</TableHead>
                <TableHead className={HEAD}>Spot from</TableHead>
                <TableHead className={cn(HEAD, 'text-right')}>Spot (₹)</TableHead>
                <TableHead className={cn(HEAD, 'text-right')}>Change</TableHead>
                <TableHead className={cn(HEAD, 'text-right')}>Previous close</TableHead>
                <TableHead className={HEAD}>Updated (IST)</TableHead>
                <TableHead className={cn(HEAD, 'pr-4')}>State</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {prices.spots.map((row) => (
                <SpotTableRow key={`${row.exchange}:${row.name}`} row={row} />
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}

const windowKey = (w: Pick<WindowView, 'exchange' | 'name'>) => `${w.exchange}:${w.name}`

/** The expiry tabs: the one new trades use today first (approved preview), the rest by date as the engine sends them. */
const expiryTabs = (w: WindowView) => [...w.expiries].sort((a, b) => Number(b.chooses) - Number(a.chooses))

function TradeCells({ trade, side }: { trade: StrikeRowView['call']; side: 'call' | 'put' }) {
  const time = <TableCell className={cn('py-0 font-mono', side === 'call' && 'pl-4')}>{trade ? fmtTime(trade.at) : '—'}</TableCell>
  const price = <TableCell className="py-0 text-right font-mono">{trade ? fmtPrice(trade.price) : '—'}</TableCell>
  return side === 'call' ? (
    <>
      {time}
      {price}
    </>
  ) : (
    <>
      {price}
      {time}
    </>
  )
}

/** A strike's difference: the raw |CE − PE|, or "not used" when the rules leave the strike out now (rule P7). */
function differenceText(row: StrikeRowView, marketOpen: boolean) {
  const counted = row.verdict === 'chosen' || row.verdict === 'not_smallest' || row.verdict === 'outside_window'
  if (marketOpen && !counted) return <span className="text-muted-foreground">not used</span>
  return fmtPrice(row.difference)
}

function StrikeTableRow({ row, expiry, marketOpen }: { row: StrikeRowView; expiry: ExpiryWindow; marketOpen: boolean }) {
  const tag = strikeTag(row, expiry, marketOpen)
  const chosen = tag?.tone === 'success'
  return (
    <TableRow className={cn('h-7', chosen && 'bg-success/10 hover:bg-success/15', tag?.dim && 'text-muted-foreground')}>
      <TradeCells trade={row.call} side="call" />
      <TableCell className="py-0 text-center font-mono font-semibold">{fmtStrike(row.strike)}</TableCell>
      <TradeCells trade={row.put} side="put" />
      <TableCell className="py-0 text-right font-mono">{differenceText(row, marketOpen)}</TableCell>
      <TableCell className="py-0 pr-4">{tag && <StatusBadge tone={tag.tone}>{tag.word}</StatusBadge>}</TableCell>
    </TableRow>
  )
}

/** The newest trade among an expiry's rows, for the closed note ("the day’s last trades"). */
function newestTrade(rows: StrikeRowView[]): string | null {
  let newest: string | null = null
  for (const r of rows)
    for (const t of [r.call, r.put]) if (t && (!newest || toMs(t.at) > toMs(newest))) newest = t.at
  return newest
}

/** The one note over the strike table: closed, no strike, or the stream down (approved preview states). */
function WindowNote({ prices, md, expiry }: { prices: PricesView; md: MarketDataStatus; expiry: ExpiryWindow }) {
  if (!prices.market_open)
    return (
      <Alert className="mx-4 w-auto">
        <ClockIcon />
        <AlertDescription>{closedNote(prices.at, prices.next_open, newestTrade(expiry.rows))}</AlertDescription>
      </Alert>
    )
  const noStrike = noStrikeNote(expiry, prices.market_open)
  if (noStrike)
    return (
      <DangerAlert className="mx-4 w-auto">
        <CircleXIcon />
        <AlertDescription>
          <span className="font-medium">No strike:</span> {noStrike}
        </AlertDescription>
      </DangerAlert>
    )
  if (md.stream.state !== 'connected')
    return (
      <WarningAlert className="mx-4 w-auto">
        <TriangleAlertIcon />
        <AlertDescription>{reconnectNote(prices.feed.last_tick_at)}</AlertDescription>
      </WarningAlert>
    )
  return null
}

function WindowInfo({ window: w, expiry, marketOpen }: { window: WindowView; expiry: ExpiryWindow; marketOpen: boolean }) {
  const b = (text: string) => <span className="font-mono font-medium text-foreground">{text}</span>
  return (
    <div className="flex flex-wrap gap-x-4 gap-y-1.5 px-4 text-muted-foreground">
      <span>
        {marketOpen ? 'Spot' : 'Close'} {b(fmtPrice(w.spot))}
      </span>
      <span>ATM {b(fmtStrike(expiry.atm))}</span>
      <span>
        4% window {b(fmtStrike(expiry.window_low))} to {b(fmtStrike(expiry.window_high))}
      </span>
      <span>
        Streaming {b(fmtStrike(expiry.streaming_low))} to {b(fmtStrike(expiry.streaming_high))}: {expiry.strikes} strikes, {expiry.options} options
      </span>
    </div>
  )
}

function StrikeTable({ prices, md, window: w, expiry }: { prices: PricesView; md: MarketDataStatus; window: WindowView; expiry: ExpiryWindow }) {
  const [showAll, setShowAll] = useState(false)
  const rows = showAll ? expiry.rows : nearestRows(expiry.rows, expiry.atm, NEAREST)
  const shownAll = rows.length === expiry.rows.length
  return (
    <>
      <WindowInfo window={w} expiry={expiry} marketOpen={prices.market_open} />
      <WindowNote prices={prices} md={md} expiry={expiry} />
      <Table aria-label={`${w.name} calls and puts, ${fmtDate(expiry.expiry)} expiry`}>
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className={cn(HEAD, 'pl-4')}>CE last trade</TableHead>
            <TableHead className={cn(HEAD, 'text-right')}>CE LTP (₹)</TableHead>
            <TableHead className={cn(HEAD, 'text-center')}>Strike</TableHead>
            <TableHead className={cn(HEAD, 'text-right')}>PE LTP (₹)</TableHead>
            <TableHead className={HEAD}>PE last trade</TableHead>
            <TableHead className={cn(HEAD, 'text-right')}>Difference (₹)</TableHead>
            <TableHead className="pr-4">
              <span className="sr-only">What the rules make of it</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {rows.map((row) => (
            <StrikeTableRow key={row.strike} row={row} expiry={expiry} marketOpen={prices.market_open} />
          ))}
        </TableBody>
      </Table>
      <div className="flex flex-wrap items-center gap-x-2.5 px-4 pb-2 text-muted-foreground">
        <span>
          {showAll || shownAll ? `Showing all ${expiry.rows.length} strikes.` : `Showing ${rows.length} of ${expiry.rows.length} strikes, nearest ATM.`}
        </span>
        {expiry.rows.length > NEAREST && (
          <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={() => setShowAll(!showAll)}>
            {showAll ? 'Show nearest ATM' : 'Show all'}
          </Button>
        )}
        <span className="ml-auto">A strike counts only if its call and put both traded in the last 60 s.</span>
      </div>
    </>
  )
}

function WindowEmpty({ md }: { md: MarketDataStatus }) {
  const waiting = md.list.state !== 'in_use'
  return (
    <Empty className="py-8">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <ListIcon />
        </EmptyMedia>
        <EmptyTitle>{waiting ? 'Waiting for today’s instrument list' : 'No instrument picked'}</EmptyTitle>
        <EmptyDescription>
          {waiting
            ? `Option prices stream once ${brand.product} knows today’s strikes and expiries. Spot prices already stream.`
            : 'Pick the instruments to trade on the Instruments page; their calls and puts in the 4% window stream here.'}
        </EmptyDescription>
      </EmptyHeader>
      {!waiting && (
        <EmptyContent>
          <Button variant="outline" size="sm" onClick={() => workspace.open('/instruments')}>
            Open Instruments
          </Button>
        </EmptyContent>
      )}
    </Empty>
  )
}

/**
 * A picked instrument whose strikes do not show: why, and while they are subscribing, when the next request goes
 * (approved preview v3). A ready one only waits for the next read of the prices, at most a second away.
 */
function PickWaiting({ pick, requests }: { pick: PickView; requests: RequestsView | null }) {
  const { state } = pick.readiness
  if (state === 'ready') return <LoadingRows rows={3} rowHeight={29} className="px-4 pb-3" />
  return (
    <Empty role="status" className="py-8">
      <EmptyHeader className="max-w-lg">
        <EmptyMedia variant="icon">{state === 'waiting' || state === 'subscribing' ? <HourglassIcon /> : <TriangleAlertIcon />}</EmptyMedia>
        <EmptyTitle>
          {pick.name}: {readinessBadge(pick.readiness).why}
        </EmptyTitle>
        {state === 'subscribing' && <EmptyDescription>{subscribingNote(pick.name, requests)}</EmptyDescription>}
      </EmptyHeader>
    </Empty>
  )
}

export function WindowCard({ prices, md, error, onRetry }: { prices?: PricesView; md: MarketDataStatus; error: unknown; onRetry: () => void }) {
  const [picked, setPicked] = useState<string | null>(null)
  const [expiryOf, setExpiryOf] = useState<Record<string, string>>({})
  // The strikes come from today's list: before it is here no picked instrument has any.
  const pick = md.list.state === 'in_use' ? (md.picks.find((p) => windowKey(p) === picked) ?? md.picks[0]) : undefined
  const w = pick && prices?.windows.find((x) => windowKey(x) === windowKey(pick))
  const tabs = w ? expiryTabs(w) : []
  const shownExpiry = tabs.find((e) => w && e.expiry === expiryOf[windowKey(w)]) ?? tabs[0]
  const today = prices ? (istDay(prices.at) ?? '') : ''
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">{WINDOW_TITLE}</CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 px-0">
        <PricesState prices={prices} error={error} onRetry={onRetry} what="Could not read the option prices" />
        {prices && !pick && <WindowEmpty md={md} />}
        {prices && pick && (
          <>
            <div className="flex flex-wrap items-center gap-2 px-4">
              <Segmented
                label="Picked instrument"
                value={windowKey(pick)}
                options={md.picks.map((p) => ({ value: windowKey(p), label: p.name }))}
                onChange={setPicked}
              />
              <span className="ml-auto text-muted-foreground">Calls and puts {brand.product} streams for each picked instrument. Nothing is sent from here.</span>
            </div>
            {!w ? (
              <PickWaiting pick={pick} requests={md.requests} />
            ) : !shownExpiry ? (
              <p className="px-4 pb-3 text-muted-foreground">No expiry of {w.name} streams today.</p>
            ) : (
              <Tabs value={shownExpiry.expiry} onValueChange={(v: string) => setExpiryOf({ ...expiryOf, [windowKey(w)]: v })} className="gap-3">
                <TabsList variant="line" className="w-full justify-start border-b px-4">
                  {tabs.map((e) => {
                    const role = expiryRoleBadge(e, today)
                    return (
                      <TabsTrigger key={e.expiry} value={e.expiry} className="flex-none">
                        {fmtDate(e.expiry)}
                        {role && <StatusBadge tone={role.tone}>{role.word}</StatusBadge>}
                      </TabsTrigger>
                    )
                  })}
                </TabsList>
                <StrikeTable key={`${windowKey(w)}:${shownExpiry.expiry}`} prices={prices} md={md} window={w} expiry={shownExpiry} />
              </Tabs>
            )}
          </>
        )}
      </CardContent>
    </Card>
  )
}
