// Dashboard stub (ALG-3 walking skeleton): the health signal row and today's alerts with their decisions. The full
// Dashboard (setup checklist, strategy runs with P&L, today's schedule) comes later with its own brief and preview.
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { newestUpdate } from '@/components/app/marketWords'
import { useAccounts } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useMarketData, useTickers } from '@/lib/engine/marketData'
import type { AccountsStatus, AlertAddressStatus, DashboardSnapshot, Health, MarketDataStatus } from '@/lib/engine/types'
import { useToday } from '@/hooks/use-today'
import { useDensity, type Density } from '@/lib/prefs'
import { AlertsCard } from './AlertsCard'
import { SignalRow } from './SignalRow'

function Loading() {
  return (
    <div className="flex flex-col gap-4" aria-busy="true" aria-label="Loading">
      <Skeleton className="h-7 w-full max-w-lg" />
      <Card>
        <CardHeader>
          <Skeleton className="h-4 w-44" />
          <Skeleton className="h-3 w-full max-w-md" />
        </CardHeader>
        <CardContent className="flex flex-col gap-1.5">
          {Array.from({ length: 9 }, (_, i) => (
            <Skeleton key={i} className="h-7" />
          ))}
        </CardContent>
      </Card>
    </div>
  )
}

export type DashboardViewProps = {
  /** null while the engine starts */
  health: Health | null
  data?: DashboardSnapshot
  isPending: boolean
  error: unknown
  onRetry: () => void
  density: Density
  /** null until it has loaded */
  marketData?: MarketDataStatus | null
  /** The newest spot update from the header's tickers; null without prices. */
  newestPrice?: string | null
  /** The client accounts, for the Interactive API signal; null until they have loaded. */
  accounts?: AccountsStatus | null
  /** The alert address, for the Alert receiver signal; null until it has loaded. */
  alertAddress?: AlertAddressStatus | null
  /** The IST day, "2026-12-15". */
  today?: string
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function DashboardView({ health, data, isPending, error, onRetry, density, marketData = null, newestPrice = null, accounts = null, alertAddress = null, today }: DashboardViewProps) {
  return (
    <div className="flex w-full flex-col gap-4 p-4">
      <h1 className="sr-only">Dashboard</h1>
      {!health || (isPending && !data) ? (
        <Loading />
      ) : (
        <>
          <SignalRow health={health} marketData={marketData} newestPrice={newestPrice} accounts={accounts} alertAddress={alertAddress} today={today} />
          <AlertsCard data={data} error={error} onRetry={onRetry} health={health} density={density} />
        </>
      )}
    </div>
  )
}

export function DashboardPage() {
  const health = useHealth()
  const q = useDashboard()
  const marketData = useMarketData().data ?? null
  const newestPrice = useTickers((t) => newestUpdate(t.tickers)).data ?? null
  const accounts = useAccounts().data ?? null
  const alertAddress = useAlertAddressStatus().data ?? null
  const today = useToday()
  const [density] = useDensity('normal')
  return (
    <DashboardView
      health={health}
      data={q.data}
      // no data and no error yet: loading (also while the engine starts and the query waits)
      isPending={q.isPending && !q.error}
      error={q.error}
      onRetry={() => void q.refetch()}
      density={density}
      marketData={marketData}
      newestPrice={newestPrice}
      accounts={accounts}
      alertAddress={alertAddress}
      today={today}
    />
  )
}
