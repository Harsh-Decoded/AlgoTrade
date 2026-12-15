// "Instruments with options" (approved Instruments preview): every instrument of today's list with its spot, lot,
// freeze quantity, strike gap, nearest expiry and status, picked ones first; search, picked or all, and exchange.
import { useMemo, useState } from 'react'
import { PinIcon, SearchIcon } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { StatusBadge } from '@/components/app/badges'
import { rowStatusBadge } from '@/components/app/marketWords'
import type { InstrumentRow, InstrumentsView } from '@/lib/engine/types'
import { fmtDecimal, fmtInt, fmtPrice, fmtShortDate } from '@/lib/format'
import { cn } from '@/lib/utils'

export type Selected = { exchange: InstrumentRow['exchange']; name: string }

type Which = 'picked' | 'all'
type ExchangeFilter = 'both' | 'NSE' | 'BSE'

/** The rows the filters keep, in the engine's order (picked first, then by name). */
export function filterRows(rows: InstrumentRow[], query: string, which: Which, exchange: ExchangeFilter): InstrumentRow[] {
  const q = query.trim().toLowerCase()
  return rows.filter((r) => (which === 'all' || r.picked) && (exchange === 'both' || r.exchange === exchange) && (!q || r.name.toLowerCase().includes(q)))
}

const SEGMENTED =
  'rounded-md border bg-card p-0.5 [&_[data-slot=toggle-group-item]]:h-6 [&_[data-slot=toggle-group-item]]:px-2.5 [&_[data-slot=toggle-group-item]]:text-muted-foreground [&_[data-slot=toggle-group-item][aria-pressed=true]]:bg-muted [&_[data-slot=toggle-group-item][aria-pressed=true]]:font-medium [&_[data-slot=toggle-group-item][aria-pressed=true]]:text-foreground'

function Segmented<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <ToggleGroup aria-label={label} value={[value]} onValueChange={(v: string[]) => v[0] !== undefined && onChange(v[0] as T)} spacing={0.5} className={SEGMENTED}>
      {options.map((o) => (
        <ToggleGroupItem key={o.value} value={o.value}>
          {o.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

function Row({ r, selected, onSelect }: { r: InstrumentRow; selected: boolean; onSelect: () => void }) {
  const status = rowStatusBadge(r.status)
  return (
    <TableRow
      data-state={selected ? 'selected' : undefined}
      className="h-7 cursor-pointer data-[state=selected]:bg-primary/9 data-[state=selected]:hover:bg-primary/12"
      onClick={onSelect}
    >
      <TableCell className="w-7 py-0 pl-4">{r.picked && <PinIcon className="size-3.5 text-primary" aria-label="Picked" />}</TableCell>
      <TableCell className="py-0">
        <button type="button" className="rounded-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring/30" aria-pressed={selected} onClick={onSelect}>
          {r.name}
        </button>
      </TableCell>
      <TableCell className="py-0">{r.exchange}</TableCell>
      <TableCell className="py-0 text-muted-foreground">{r.kind === 'index' ? 'Index' : 'Stock'}</TableCell>
      <TableCell className="py-0 text-right font-mono">{fmtPrice(r.spot)}</TableCell>
      <TableCell className="py-0 text-right font-mono">
        {fmtInt(r.lot_size)}
        {r.lot_size_later !== null && <span className="text-warning"> → {fmtInt(r.lot_size_later)}</span>}
      </TableCell>
      <TableCell className="py-0 text-right font-mono">{fmtInt(r.freeze_quantity)}</TableCell>
      <TableCell className="py-0 text-right font-mono">{fmtDecimal(r.strike_gap)}</TableCell>
      <TableCell className={cn('py-0 font-mono', r.nearest_expiry_closed && 'text-destructive')}>{fmtShortDate(r.nearest_expiry)}</TableCell>
      <TableCell className="py-0 pr-4">
        {status ? (
          <StatusBadge tone={status.tone} title={status.why}>
            {status.word}
          </StatusBadge>
        ) : (
          <span className="text-muted-foreground">Not picked</span>
        )}
      </TableCell>
    </TableRow>
  )
}

export function ListCard({ view, selected, onSelect }: { view: InstrumentsView; selected: Selected | null; onSelect: (s: Selected) => void }) {
  const [query, setQuery] = useState('')
  const [which, setWhich] = useState<Which>('all')
  const [exchange, setExchange] = useState<ExchangeFilter>('both')
  const rows = useMemo(() => filterRows(view.rows, query, which, exchange), [view.rows, query, which, exchange])
  const picked = view.rows.filter((r) => r.picked).length
  const total = view.rows.length
  const nse = view.rows.filter((r) => r.exchange === 'NSE').length
  const footer = query.trim()
    ? `${fmtInt(rows.length)} of ${fmtInt(total)} match “${query.trim()}”`
    : rows.length === total
      ? `${fmtInt(total)} instruments with options (NSE ${fmtInt(nse)}, BSE ${fmtInt(total - nse)}). Picked ones come first.`
      : `Showing ${fmtInt(rows.length)} of ${fmtInt(total)} instruments with options (NSE ${fmtInt(nse)}, BSE ${fmtInt(total - nse)}). Picked ones come first.`
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Instruments with options</CardTitle>
        <CardDescription>Only these can be traded: a synthetic future needs a call and a put.</CardDescription>
      </CardHeader>
      <div className="flex flex-wrap items-center gap-2 px-4">
        <InputGroup className="max-w-[300px] flex-1">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput aria-label="Search instruments" placeholder="Search instruments" value={query} onChange={(e) => setQuery(e.target.value)} />
        </InputGroup>
        <Segmented
          label="Show"
          value={which}
          onChange={setWhich}
          options={[
            { value: 'picked', label: `Picked ${picked}` },
            { value: 'all', label: `All ${fmtInt(total)}` },
          ]}
        />
        <Segmented
          label="Exchange"
          value={exchange}
          onChange={setExchange}
          options={[
            { value: 'both', label: 'NSE and BSE' },
            { value: 'NSE', label: 'NSE' },
            { value: 'BSE', label: 'BSE' },
          ]}
        />
      </div>
      <CardContent className="max-h-[440px] overflow-auto px-0">
        <Table aria-label="Instruments with options">
          <TableHeader className="sticky top-0 z-10 bg-card">
            <TableRow className="hover:bg-transparent">
              <TableHead className="w-7 pl-4">
                <span className="sr-only">Picked</span>
              </TableHead>
              <TableHead className="text-muted-foreground">Instrument</TableHead>
              <TableHead className="text-muted-foreground">Exch.</TableHead>
              <TableHead className="text-muted-foreground">Kind</TableHead>
              <TableHead className="text-right text-muted-foreground">Spot (₹)</TableHead>
              <TableHead className="text-right text-muted-foreground">Lot</TableHead>
              <TableHead className="text-right text-muted-foreground">Freeze qty</TableHead>
              <TableHead className="text-right text-muted-foreground">Strike gap</TableHead>
              <TableHead className="text-muted-foreground">Nearest expiry</TableHead>
              <TableHead className="pr-4 text-muted-foreground">Status</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((r) => (
              <Row
                key={`${r.exchange} ${r.name}`}
                r={r}
                selected={selected?.exchange === r.exchange && selected.name === r.name}
                onSelect={() => onSelect({ exchange: r.exchange, name: r.name })}
              />
            ))}
          </TableBody>
        </Table>
        {rows.length === 0 && <p className="px-4 py-6 text-center text-muted-foreground">No instrument matches. Clear the search or show all.</p>}
      </CardContent>
      <p className="px-4 pt-0.5 pb-2.5 text-muted-foreground">{footer}</p>
    </Card>
  )
}
