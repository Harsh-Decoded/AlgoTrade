// The Dashboard's health signals (decision 0023, pick 7): the database, the alert receiver and Market Data (brief
// ALG-5, with the time of the newest spot price while prices are fresh) now, the Interactive API once it is set up. Each is a name and its state in words on its tone; the detail
// shows on hover and is read out with the name.
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { StatusBadge, type Tone } from '@/components/app/badges'
import { marketDataSignal } from '@/components/app/marketWords'
import type { Health, MarketDataStatus } from '@/lib/engine/types'
import { fmtClock } from '@/lib/format'

type Signal = { name: string; word: string; tone: Tone; detail: string }

/** The health signals; `newestPrice` is the newest spot update, shown with fresh prices ("Fresh · 11:24:31"). */
export function signalsOf(health: Health, marketData: MarketDataStatus | null = null, newestPrice: string | null = null): Signal[] {
  const db = health.database
  const database: Signal =
    db.state === 'up'
      ? { name: 'Database', word: 'Up', tone: 'success', detail: db.server }
      : { name: 'Database', word: 'Down', tone: 'destructive', detail: `Not reachable since ${fmtClock(db.since)}: ${db.problem}` }
  const receiver: Signal =
    health.receiver === 'listening'
      ? { name: 'Alert receiver', word: 'Listening', tone: 'success', detail: health.receiver_address }
      : { name: 'Alert receiver', word: 'Refusing alerts', tone: 'warning', detail: 'Alerts are refused until the database is back' }
  const later = (name: string): Signal => ({ name, word: 'Not set up', tone: 'neutral', detail: 'Set up in Connections (not built yet)' })
  return [database, receiver, { name: 'Market Data', ...marketDataSignal(marketData, newestPrice) }, later('Interactive API')]
}

export function SignalRow({ health, marketData = null, newestPrice = null }: { health: Health; marketData?: MarketDataStatus | null; newestPrice?: string | null }) {
  return (
    <div role="group" aria-label="Health" className="flex flex-wrap gap-1.5">
      {signalsOf(health, marketData, newestPrice).map((s) => (
        <Tooltip key={s.name}>
          <TooltipTrigger
            render={<span />}
            className="inline-flex h-7 items-center gap-1.5 rounded-md border bg-card pr-1 pl-2.5"
          >
            {s.name}
            <StatusBadge tone={s.tone}>{s.word}</StatusBadge>
            <span className="sr-only">: {s.detail}</span>
          </TooltipTrigger>
          <TooltipContent>{s.detail}</TooltipContent>
        </Tooltip>
      ))}
    </div>
  )
}
