// The TradingView alerts screen's Received tab (brief ALG-7 part 7b, approved preview docs/design/screens/tradingview-
// alerts): today's messages, newest first, each with its result and why (rules C1-C10; Traded when a run sent orders on
// it, and each run's decision, brief ALG-8 B8), a page at a time; chips by result and a search by strategy, instrument or
// decision; and one message in full in a side sheet: who sent it, how fast
// it was answered, each check, its decision and the body with the secret code removed. Messages from senders that are not
// allowed never reach the list (rule F5); the Setup tab counts them. While the database is not reachable the rows stay,
// dimmed, as of when it went.
import { CheckIcon, ChevronRightIcon, SearchIcon, WebhookIcon, XIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { bodyText, clockHint, receivedWhy, senderWord, sideFacts, versionBadge } from '@/components/app/alertWords'
import { StatusBadge } from '@/components/app/badges'
import { ChainLink } from '@/components/app/chainLink'
import { KeyValues } from '@/components/app/data'
import { decisionLineWords } from '@/components/app/runWords'
import { EmptyState, ErrorState, LoadingRows } from '@/components/app/states'
import { InfoNote } from '@/components/app/text'
import type { ReceivedDetail, ReceivedPage, ReceivedRow, ResultFilter } from '@/lib/engine/types'
import { resultOf, sideWord } from '@/lib/engine/words'
import { fmtClock, fmtClockMs, fmtHm, fmtInt, fmtMicros, fmtTime } from '@/lib/format'
import { DENSITY_ROW, type Density } from '@/lib/prefs'
import { cn } from '@/lib/utils'

const SIDE_COLOUR: Record<string, string> = { Long: 'text-success', Short: 'text-destructive', Flat: 'text-muted-foreground' }

/** The chips in the preview's order. Traded: a run sent orders on it (brief ALG-8 B8). */
const CHIPS: { filter: ResultFilter; label: string }[] = [
  { filter: 'all', label: 'All' },
  { filter: 'traded', label: 'Traded' },
  { filter: 'no_action', label: 'No action' },
  { filter: 'ignored', label: 'Ignored' },
  { filter: 'rejected', label: 'Rejected' },
]


function Chip({ label, count, pressed, onClick }: { label: string; count?: number; pressed: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      onClick={onClick}
      className={cn(
        'inline-flex h-6.5 items-center gap-1.5 rounded-full border px-2.5 whitespace-nowrap text-muted-foreground outline-none hover:text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50',
        pressed && 'border-primary/50 bg-primary/12 font-medium text-foreground',
      )}
    >
      {label}
      {count !== undefined && <span className="font-mono">{fmtInt(count)}</span>}
    </button>
  )
}

function SideText({ row }: { row: ReceivedRow }) {
  const side = sideWord(row.side)
  if (!side) return <span className="text-muted-foreground">none</span>
  return <span className={cn('font-medium', row.outcome === 'rejected' ? 'text-muted-foreground' : SIDE_COLOUR[side])}>{side}</span>
}

/** Why: each run's decision on a message its runs got, one to a line (brief ALG-8 B8); otherwise the reason. */
function WhyLines({ row }: { row: ReceivedRow }) {
  const lines = row.outcome === 'accepted' ? (row.decision?.runs ?? []) : []
  if (lines.length === 0) return <>{receivedWhy(row)}</>
  return (
    <span className="flex flex-col py-1">
      {lines.map((line) => (
        <span key={line.run_id}>{decisionLineWords(line)}</span>
      ))}
    </span>
  )
}

function Row({ row, height, selected, onDetails, onChain }: { row: ReceivedRow; height: number; selected: boolean; onDetails: () => void; onChain: (decisionId: number) => void }) {
  const result = resultOf(row)
  // a rejected message's fields are only what was sent: shown muted
  const claimed = row.outcome === 'rejected' ? 'text-muted-foreground' : undefined
  return (
    <TableRow style={{ height }} data-state={selected ? 'selected' : undefined} className="cursor-pointer" onClick={onDetails}>
      <TableCell className="py-0 pl-4 font-mono">{fmtClockMs(row.received_at)}</TableCell>
      <TableCell className="py-0 font-mono text-muted-foreground" title={senderWord(row.sender)}>
        {row.from}
      </TableCell>
      <TableCell className={cn('py-0', claimed)}>{row.strategy ?? <span className="text-muted-foreground">none</span>}</TableCell>
      <TableCell className={cn('py-0', claimed)}>{row.instrument ?? <span className="text-muted-foreground">none</span>}</TableCell>
      <TableCell className="py-0">
        <SideText row={row} />
      </TableCell>
      <TableCell className={cn('py-0 font-mono', claimed)}>{row.candle_time ? fmtHm(row.candle_time) : <span className="font-sans text-muted-foreground">none</span>}</TableCell>
      <TableCell className="py-0">
        <StatusBadge tone={result.tone}>{result.badge}</StatusBadge>
      </TableCell>
      <TableCell className="py-0 whitespace-normal text-muted-foreground">
        <WhyLines row={row} />
      </TableCell>
      <TableCell className="py-0 font-mono">
        {row.outcome === 'accepted' && row.decision_id !== null && <ChainLink id={row.decision_id} onOpen={onChain} />}
      </TableCell>
      <TableCell className="py-0 pr-4 text-right">
        <Button
          size="icon-xs"
          variant="ghost"
          aria-label={`Details of the alert received at ${fmtClockMs(row.received_at)}`}
          onClick={(e) => {
            e.stopPropagation()
            onDetails()
          }}
        >
          <ChevronRightIcon />
        </Button>
      </TableCell>
    </TableRow>
  )
}

export type ReceivedCardProps = {
  /** the pages read so far, newest first; undefined until the first has loaded */
  pages?: ReceivedPage[]
  /** the first page could not be read */
  error: unknown
  onRetry: () => void
  /** Show more could not read the next page */
  moreError: unknown
  filter: ResultFilter
  onFilter: (filter: ResultFilter) => void
  /** the search as typed */
  search: string
  onSearch: (text: string) => void
  loadingMore: boolean
  onMore: () => void
  /** the message whose details are open */
  selected: string | null
  onDetails: (row: ReceivedRow) => void
  /** a decision number: its whole chain on Logs and alerts (brief ALG-8c C4) */
  onChain: (decisionId: number) => void
  /** while the database is not reachable: since when (the rows are as of then) */
  staleSince: string | null
  density: Density
}

/** The line under the title: since when today's messages show, or as of when while nothing updates. */
function receivedDescription(first: ReceivedPage | undefined, staleSince: string | null): string {
  const lead = 'Every message from TradingView, newest first, with its result.'
  if (staleSince) return `${lead} Today as of ${fmtClock(staleSince)}; older days stay in the records.`
  if (first?.first_at) return `${lead} Today since ${fmtHm(first.first_at)}; older days stay in the records.`
  return `${lead} Older days stay in the records.`
}

export function ReceivedCard({ pages, error, onRetry, moreError, filter, onFilter, search, onSearch, loadingMore, onMore, selected, onDetails, onChain, staleSince, density }: ReceivedCardProps) {
  const first = pages?.[0]
  const rows = pages?.flatMap((p) => p.rows) ?? []
  const more = pages?.[pages.length - 1]?.more ?? false
  const narrowed = filter !== 'all' || search.trim() !== ''
  if (first && !first.ever)
    return (
      <Card className="gap-3">
        <CardHeader>
          <CardTitle>Received</CardTitle>
        </CardHeader>
        <Empty className="py-8">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <WebhookIcon />
            </EmptyMedia>
            <EmptyTitle>No alerts received yet</EmptyTitle>
            <EmptyDescription>Make a TradingView alert with the alert address as its Webhook URL. Every message then shows here with its result, the reason and its decision.</EmptyDescription>
          </EmptyHeader>
        </Empty>
      </Card>
    )
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle>Received</CardTitle>
        <CardDescription className={cn(staleSince && 'text-warning')}>{receivedDescription(first, staleSince)}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-wrap items-center gap-1.5">
        {CHIPS.map((chip) => (
          <Chip
            key={chip.filter}
            label={chip.label}
            count={first?.counts[chip.filter]}
            pressed={filter === chip.filter}
            onClick={() => onFilter(chip.filter)}
          />
        ))}
        <InputGroup className="ml-1.5 w-[260px]">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput aria-label="Search the received alerts" placeholder="Strategy, instrument or decision" value={search} onChange={(e) => onSearch(e.target.value)} />
          {search && (
            <InputGroupAddon align="inline-end">
              <Button size="icon-xs" variant="ghost" aria-label="Clear the search" onClick={() => onSearch('')}>
                <XIcon />
              </Button>
            </InputGroupAddon>
          )}
        </InputGroup>
      </CardContent>
      <CardContent className="px-0">
        {!pages && !error && <LoadingRows rows={8} rowHeight={DENSITY_ROW[density]} className="px-4" />}
        {!pages && <ErrorState error={error} what="Could not read the received alerts" onRetry={onRetry} className="mx-4 mb-3 w-auto" />}
        {first && rows.length === 0 && (
          <EmptyState
            title={narrowed ? 'No messages match' : 'No messages today'}
            hint={narrowed ? 'Try another result or search; the counts above are for the whole day.' : 'Messages come at each finished candle while the market is open; older days stay in the records.'}
          />
        )}
        {rows.length > 0 && (
          <Table aria-label="Alerts received today" className={cn(staleSince && '[&_tbody]:opacity-60')}>
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className="pl-4 text-muted-foreground">Received (IST)</TableHead>
                <TableHead className="text-muted-foreground">From</TableHead>
                <TableHead className="text-muted-foreground">Strategy</TableHead>
                <TableHead className="text-muted-foreground">Instrument</TableHead>
                <TableHead className="text-muted-foreground">Side</TableHead>
                <TableHead className="text-muted-foreground">Candle</TableHead>
                <TableHead className="text-muted-foreground">Result</TableHead>
                <TableHead className="text-muted-foreground">Why</TableHead>
                <TableHead className="text-muted-foreground">Decision</TableHead>
                <TableHead className="pr-4">
                  <span className="sr-only">Details</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((row) => (
                <Row key={row.receipt_id} row={row} height={DENSITY_ROW[density]} selected={row.receipt_id === selected} onDetails={() => onDetails(row)} onChain={onChain} />
              ))}
            </TableBody>
          </Table>
        )}
        <ErrorState error={moreError} what="Could not read more alerts" onRetry={onMore} className="mx-4 mt-2 w-auto" />
        {more && (
          <div className="flex justify-center px-4 pt-2.5">
            <Button size="sm" variant="outline" disabled={loadingMore} onClick={onMore}>
              {loadingMore && <Spinner data-icon="inline-start" />}
              Show more
            </Button>
          </div>
        )}
        <InfoNote className="px-4 pt-3 pb-2.5">Messages from senders that are not allowed do not show here; Allowed senders on the Setup tab counts them.</InfoNote>
      </CardContent>
    </Card>
  )
}

/** One message's facts, beside its name. */
function DetailFacts({ row, detail, today, onChain }: { row: ReceivedRow; detail: ReceivedDetail; today: string; onChain: (decisionId: number) => void }) {
  const result = resultOf(row)
  const side = sideWord(row.side)
  const facts = detail.message ? sideFacts(row, detail.message, today) : null
  const version = detail.message?.script_version ?? null
  const badge = detail.message ? versionBadge(detail.message.version) : null
  return (
    <KeyValues
      className="px-0"
      rows={[
        {
          name: 'From',
          value: (
            <>
              <span className="font-mono">{row.from}</span>
              <span className="text-muted-foreground">{senderWord(row.sender)}</span>
            </>
          ),
        },
        { name: 'Answered', value: <span>{`in ${fmtMicros(row.handled_us)}, HTTP ${detail.http_status}`}</span> },
        {
          name: 'Side',
          value: (
            <>
              {side ? <SideText row={row} /> : <span className="text-muted-foreground">none</span>}
              {facts && <span className="text-muted-foreground">{facts}</span>}
            </>
          ),
        },
        {
          name: 'Candle',
          value: row.candle_time ? (
            <>
              <span className="font-mono">{fmtHm(row.candle_time)}</span>
              {row.candle_end && <span className="text-muted-foreground">ended {fmtTime(row.candle_end)}</span>}
            </>
          ) : (
            <span className="text-muted-foreground">none</span>
          ),
        },
        // read from the alert row, which only a followed message has; the message below shows any other's
        ...(detail.message
          ? [
              {
                name: 'Script version',
                value: version ? (
                  <>
                    <span className="font-mono">{version}</span>
                    {badge && <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>}
                  </>
                ) : (
                  <span className="text-muted-foreground">none</span>
                ),
              },
            ]
          : []),
        {
          name: 'Decision',
          value:
            row.outcome === 'accepted' && row.decision_id !== null ? (
              <>
                <ChainLink id={row.decision_id} onOpen={onChain} />
                {row.decision?.runs.length ? (
                  <span className="flex flex-col">
                    <span>{result.badge}</span>
                    {row.decision.runs.map((line) => (
                      <span key={line.run_id} className="text-muted-foreground">
                        {decisionLineWords(line)}
                      </span>
                    ))}
                  </span>
                ) : (
                  <span>{`${result.badge}: ${result.why}`}</span>
                )}
              </>
            ) : (
              <span>{`${result.badge}: ${receivedWhy(row)}`}</span>
            ),
        },
      ]}
    />
  )
}

export function DetailBody({ row, detail, error, onRetry, today, onChain }: { row: ReceivedRow; detail?: ReceivedDetail; error: unknown; onRetry: () => void; today: string; onChain: (decisionId: number) => void }) {
  if (!detail)
    return error ? (
      <ErrorState error={error} what="Could not read this alert" onRetry={onRetry} />
    ) : (
      <div className="flex flex-col gap-2" aria-busy="true" aria-label="Loading">
        <Skeleton className="h-28" />
        <Skeleton className="h-24" />
        <Skeleton className="h-40" />
      </div>
    )
  const allPassed = detail.checks.every((c) => c.passed)
  const hint = clockHint(row)
  return (
    <>
      <DetailFacts row={row} detail={detail} today={today} onChain={onChain} />
      {detail.checks.length > 0 && (
        <section className="flex flex-col gap-2" aria-label={allPassed ? 'Checks passed' : 'Checks'}>
          <h3 className="font-medium">{allPassed ? 'Checks passed' : 'Checks, up to the one that decided'}</h3>
          <ul className="flex flex-col gap-1">
            {detail.checks.map((check, i) => (
              <li key={i} className="flex items-start gap-1.5">
                {check.passed ? (
                  <CheckIcon className="mt-0.5 size-3.5 flex-none text-success" aria-label="Passed" />
                ) : (
                  <XIcon className="mt-0.5 size-3.5 flex-none text-destructive" aria-label="Failed" />
                )}
                <span className={cn(!check.passed && 'text-destructive')}>{check.text}</span>
              </li>
            ))}
          </ul>
          {hint && <p className="text-muted-foreground">{hint}</p>}
        </section>
      )}
      <section className="flex flex-col gap-2" aria-label="Message as received">
        <h3 className="font-medium">Message as received, secret code removed</h3>
        <pre className="rounded-lg bg-muted px-3 py-2.5 font-mono text-xs/relaxed break-words whitespace-pre-wrap">{bodyText(detail.body) || ' '}</pre>
      </section>
    </>
  )
}

/** One message in full, at the right of the screen. */
export function DetailSheet({ row, detail, error, onRetry, today, onClose, onChain }: { row: ReceivedRow | null; detail?: ReceivedDetail; error: unknown; onRetry: () => void; today: string; onClose: () => void; onChain: (decisionId: number) => void }) {
  const result = row ? resultOf(row) : null
  return (
    <Sheet open={row !== null} onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="gap-0 data-[side=right]:w-[470px] data-[side=right]:sm:max-w-[470px]">
        {row && result && (
          <>
            <SheetHeader className="border-b px-4 py-3.5 pr-12">
              <SheetTitle>Alert received {fmtClockMs(row.received_at)} IST</SheetTitle>
              <SheetDescription className="flex flex-wrap items-center gap-1.5">
                <span>{[row.strategy ?? 'no strategy', row.instrument ?? 'no instrument'].join(' · ')} ·</span>
                <StatusBadge tone={result.tone}>{result.badge}</StatusBadge>
              </SheetDescription>
            </SheetHeader>
            <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-3.5">
              <DetailBody row={row} detail={detail} error={error} onRetry={onRetry} today={today} onChain={onChain} />
            </div>
          </>
        )}
      </SheetContent>
    </Sheet>
  )
}
