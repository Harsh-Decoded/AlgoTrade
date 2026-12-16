// "Alerts and decisions": every request that reached the alert receiver today (IST), newest first, with what was
// decided (decision 0023, pick 8): an accepted alert's Result (Traded when a run sent orders on it, brief ALG-8 B8) and
// each run's decision on it, with the decision number. While the database is lost the rows stay, dimmed, under "Not
// updating since".
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { StatusBadge } from '@/components/app/badges'
import { ChainLink } from '@/components/app/chainLink'
import { decisionLineWords } from '@/components/app/runWords'
import { EmptyState, ErrorState } from '@/components/app/states'
import { brand } from '@/lib/brand'
import { hasArrived } from '@/lib/engine/dashboard'
import type { DashboardSnapshot, Health, ReceiptRow } from '@/lib/engine/types'
import { resultOf, sideWord } from '@/lib/engine/words'
import { fmtClock, fmtClockMs, fmtHm, fmtInt, fmtMicros } from '@/lib/format'
import { DENSITY_ROW, type Density } from '@/lib/prefs'
import { cn } from '@/lib/utils'

const SIDE_COLOUR: Record<string, string> = { Long: 'text-success', Short: 'text-destructive', Flat: 'text-muted-foreground' }

const hostPort = (address: string) => address.split('/')[0] ?? address

/** "no strategy runs" as the Decision column's sentence: "No strategy runs". */
const sentence = (words: string) => words.charAt(0).toUpperCase() + words.slice(1)

function Row({ r, height, onChain }: { r: ReceiptRow; height: number; onChain: (decisionId: number) => void }) {
  const result = resultOf(r)
  const lines = r.decision?.runs ?? []
  const side = sideWord(r.side)
  const rejected = r.outcome === 'rejected'
  // a rejected request's claimed fields are only what was sent: shown muted
  const claimed = rejected ? 'text-muted-foreground' : undefined
  return (
    // a row that arrives while the page is open flashes once
    <TableRow style={{ height }} className={cn(hasArrived(r.receipt_id) && 'flash-new')}>
      <TableCell className="py-0 pl-4 font-mono">{fmtClockMs(r.received_at)}</TableCell>
      <TableCell className={cn('py-0', claimed)}>{r.strategy ?? <span className="text-muted-foreground">none</span>}</TableCell>
      <TableCell className={cn('py-0', claimed)}>{r.instrument ?? <span className="text-muted-foreground">none</span>}</TableCell>
      <TableCell className="py-0">
        {side ? <span className={cn('font-medium', rejected ? 'text-muted-foreground' : SIDE_COLOUR[side])}>{side}</span> : <span className="text-muted-foreground">none</span>}
      </TableCell>
      <TableCell className={cn('py-0 font-mono', claimed)}>{r.candle_time ? fmtHm(r.candle_time) : <span className="font-sans text-muted-foreground">none</span>}</TableCell>
      <TableCell className="py-0">
        <span className="flex items-center gap-1.5">
          <StatusBadge tone={result.tone}>{result.badge}</StatusBadge>
          {r.outcome !== 'accepted' && <span className="text-muted-foreground">{result.why}</span>}
        </span>
      </TableCell>
      <TableCell className="py-0 whitespace-normal">
        {r.outcome === 'accepted' && r.decision_id !== null ? (
          <span className="flex items-baseline gap-1.5 py-1">
            <span className="flex flex-col">
              {lines.length ? lines.map((line) => <span key={line.run_id}>{decisionLineWords(line)}</span>) : <span>{sentence(result.why)}</span>}
            </span>
            <ChainLink id={r.decision_id} onOpen={onChain} />
          </span>
        ) : (
          <span className="text-muted-foreground">none</span>
        )}
      </TableCell>
      <TableCell className="py-0 pr-4 text-right font-mono">{fmtMicros(r.handled_us)}</TableCell>
    </TableRow>
  )
}

export function AlertsCard({ data, error, onRetry, health, density, onChain }: { data?: DashboardSnapshot; error: unknown; onRetry: () => void; health: Health; density: Density; onChain: (decisionId: number) => void }) {
  const stale = health.database.state === 'down'
  const rows = data?.receipts ?? []
  const description = stale ? (
    <span className="text-warning">Not updating since {fmtClock(health.database.since)}: the database is not reachable.</span>
  ) : rows.length ? (
    'Every alert today, newest first, with each run’s decision.'
  ) : (
    `Every alert that reaches ${brand.product} shows here, with what was decided.`
  )
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Alerts and decisions</CardTitle>
        <CardDescription>{description}</CardDescription>
        {data && rows.length > 0 && (
          <CardAction className="flex items-center gap-3.5 text-muted-foreground">
            <span>
              <span className="font-mono text-foreground">{fmtInt(data.counts.accepted)}</span> accepted
            </span>
            <span>
              <span className="font-mono text-foreground">{fmtInt(data.counts.ignored)}</span> ignored
            </span>
            <span>
              <span className="font-mono text-foreground">{fmtInt(data.counts.rejected)}</span> rejected
            </span>
          </CardAction>
        )}
      </CardHeader>
      <CardContent className="px-0">
        {!data && <ErrorState error={error} what="Could not read today's alerts" onRetry={onRetry} className="mx-4 mb-3 w-auto" />}
        {data && rows.length === 0 && (
          <EmptyState
            title="No alerts yet"
            hint={
              <>
                Alerts show here the moment they arrive, each with its decision. {brand.product} is listening on{' '}
                <span className="font-mono">{hostPort(health.receiver_address)}</span>.
              </>
            }
          />
        )}
        {rows.length > 0 && (
          <Table aria-label="Alerts and decisions today" className={cn(stale && '[&_tbody]:opacity-60')}>
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className="pl-4 text-muted-foreground">Received (IST)</TableHead>
                <TableHead className="text-muted-foreground">Strategy</TableHead>
                <TableHead className="text-muted-foreground">Instrument</TableHead>
                <TableHead className="text-muted-foreground">Side</TableHead>
                <TableHead className="text-muted-foreground">Candle (IST)</TableHead>
                <TableHead className="text-muted-foreground">Result</TableHead>
                <TableHead className="text-muted-foreground">Decision</TableHead>
                <TableHead className="pr-4 text-right text-muted-foreground">Handled in</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((r) => (
                <Row key={r.receipt_id} r={r} height={DENSITY_ROW[density]} onChain={onChain} />
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
