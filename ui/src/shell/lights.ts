// The header's connection lights (decision 0023, pick 7): Data follows Market Data (brief ALG-5, rule H1: the
// connection and today's list; price freshness joins it with live prices), Broker follows the client accounts' daily
// logins (brief ALG-6, rule D1: off until an account exists), TradingView follows the alert receiver. Pure, rendered by
// TopBar and unit-tested.
import type { LightTone } from '@/components/app/lights'
import { lightTone } from '@/components/app/marketWords'
import type { Health, Light } from '@/lib/engine/types'
import { fmtClock } from '@/lib/format'

export type LightView = { tone: LightTone; label: string; detail: string }

/** "127.0.0.1:8443/hooks/tradingview" → "127.0.0.1:8443". */
export const hostPort = (address: string) => address.split('/')[0] ?? address

export function headerLights(health: Health | null, lastAlertAt: string | null, data: Light | null = null, broker: Light | null = null): LightView[] {
  const tradingView: LightView = !health
    ? { tone: 'off', label: 'TradingView', detail: 'TradingView: starting' }
    : health.receiver === 'refusing'
      ? { tone: 'warn', label: 'TradingView', detail: 'TradingView: refusing alerts, the database is not reachable' }
      : { tone: 'ok', label: 'TradingView', detail: `TradingView: listening on ${hostPort(health.receiver_address)}; last alert ${lastAlertAt ? fmtClock(lastAlertAt) : 'none'}` }
  return [
    data ? { tone: lightTone(data.level), label: 'Data', detail: data.text } : { tone: 'off', label: 'Data', detail: 'Market Data: not set up' },
    broker ? { tone: lightTone(broker.level), label: 'Broker', detail: broker.text } : { tone: 'off', label: 'Broker', detail: 'Broker: no client account yet' },
    tradingView,
  ]
}
