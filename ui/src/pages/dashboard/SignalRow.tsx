// The Dashboard's health signals (decision 0023, pick 7): the database, the alert receiver (brief ALG-7 rule H1, part
// 7b: the alert address's state, "This PC only" while none works, red while alerts are refused), Market Data (brief
// ALG-5, with the time of the newest spot price while prices are fresh) and the Interactive API (brief ALG-6 part 6b:
// the client accounts' sessions). Each is a name and its state in words on its tone; the detail shows on hover and is
// read out with the name.
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { StatusBadge, type Tone } from '@/components/app/badges'
import { receiverSignal } from '@/components/app/alertWords'
import { interactiveSignal } from '@/components/app/brokerWords'
import { marketDataSignal } from '@/components/app/marketWords'
import type { AccountsStatus, AlertAddressStatus, Health, MarketDataStatus } from '@/lib/engine/types'
import { fmtClock, istDay } from '@/lib/format'

type Signal = { name: string; word: string; tone: Tone; detail: string }

/** What the signals are made from besides the engine's health; each is null until it has loaded. */
export type SignalSources = {
  marketData?: MarketDataStatus | null
  /** the newest spot update, shown with fresh prices ("Fresh · 11:24:31") */
  newestPrice?: string | null
  /** the client accounts' status, for the Interactive API signal */
  accounts?: AccountsStatus | null
  /** the alert address's status, for the Alert receiver signal */
  alertAddress?: AlertAddressStatus | null
  /** the IST day, "2026-12-15" (a last message of another day is not "Receiving") */
  today?: string
}

/** The health signals. */
export function signalsOf(health: Health, sources: SignalSources = {}): Signal[] {
  const { marketData = null, newestPrice = null, accounts = null, alertAddress = null, today = istDay(Date.now()) ?? '' } = sources
  const db = health.database
  const database: Signal =
    db.state === 'up'
      ? { name: 'Database', word: 'Up', tone: 'success', detail: db.server }
      : { name: 'Database', word: 'Down', tone: 'destructive', detail: `Not reachable since ${fmtClock(db.since)}: ${db.problem}` }
  return [
    database,
    { name: 'Alert receiver', ...receiverSignal(health, alertAddress, today) },
    { name: 'Market Data', ...marketDataSignal(marketData, newestPrice) },
    { name: 'Interactive API', ...interactiveSignal(accounts, today) },
  ]
}

export function SignalRow({ health, ...sources }: { health: Health } & SignalSources) {
  return (
    <div role="group" aria-label="Health" className="flex flex-wrap gap-1.5">
      {signalsOf(health, sources).map((s) => (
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
