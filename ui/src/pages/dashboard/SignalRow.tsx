// The Dashboard's health signals (decision 0023, pick 7): the database, the alert receiver (brief ALG-7 rule H1: "This
// PC only" while no alert address is saved, red while alerts are refused), Market Data (brief ALG-5, with the time of
// the newest spot price while prices are fresh) and the Interactive API (brief ALG-6 part 6b: the client accounts'
// sessions). Each is a name and its state in words on its tone; the detail shows on hover and is read
// out with the name.
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { StatusBadge, type Tone } from '@/components/app/badges'
import { interactiveSignal } from '@/components/app/brokerWords'
import { marketDataSignal } from '@/components/app/marketWords'
import type { AccountsStatus, Health, MarketDataStatus } from '@/lib/engine/types'
import { hostPort } from '@/lib/engine/words'
import { fmtClock } from '@/lib/format'

type Signal = { name: string; word: string; tone: Tone; detail: string }

/**
 * The health signals; `newestPrice` is the newest spot update, shown with fresh prices ("Fresh · 11:24:31"); `accounts`
 * is the client accounts' status, for the Interactive API signal.
 */
export function signalsOf(
  health: Health,
  marketData: MarketDataStatus | null = null,
  newestPrice: string | null = null,
  accounts: AccountsStatus | null = null,
): Signal[] {
  const db = health.database
  const database: Signal =
    db.state === 'up'
      ? { name: 'Database', word: 'Up', tone: 'success', detail: db.server }
      : { name: 'Database', word: 'Down', tone: 'destructive', detail: `Not reachable since ${fmtClock(db.since)}: ${db.problem}` }
  const receiver: Signal =
    health.receiver === 'listening'
      ? { name: 'Alert receiver', word: 'This PC only', tone: 'neutral', detail: `Listening on ${hostPort(health.receiver_address)} only` }
      : { name: 'Alert receiver', word: 'Refusing alerts', tone: 'destructive', detail: 'The database is not reachable' }
  return [database, receiver, { name: 'Market Data', ...marketDataSignal(marketData, newestPrice) }, { name: 'Interactive API', ...interactiveSignal(accounts) }]
}

export function SignalRow({
  health,
  marketData = null,
  newestPrice = null,
  accounts = null,
}: {
  health: Health
  marketData?: MarketDataStatus | null
  newestPrice?: string | null
  accounts?: AccountsStatus | null
}) {
  return (
    <div role="group" aria-label="Health" className="flex flex-wrap gap-1.5">
      {signalsOf(health, marketData, newestPrice, accounts).map((s) => (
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
