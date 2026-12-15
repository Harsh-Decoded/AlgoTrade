// The header's connection lights (decision 0023, pick 7): Data follows Market Data (brief ALG-5, rule H1: the
// connection and today's list; price freshness joins it with live prices), Broker follows the client accounts' daily
// logins (brief ALG-6, rule D1: off until an account exists), TradingView follows the alert address (brief ALG-7, rule
// H1, PICK 26: red while alerts are refused or the address does not work, amber while a certificate is being got, an
// alert row is quiet or a renewal fails with under 14 days left, grey "this PC only" while no address works, with the
// last alert's time, addendum F.3). Pure, rendered by TopBar and unit-tested.
import { tradingViewLight } from '@/components/app/alertWords'
import type { LightTone } from '@/components/app/lights'
import { lightTone } from '@/components/app/marketWords'
import type { AlertAddressStatus, Health, Light } from '@/lib/engine/types'

export type LightView = { tone: LightTone; label: string; detail: string }

export function headerLights(
  health: Health | null,
  lastAlertAt: string | null,
  data: Light | null = null,
  broker: Light | null = null,
  alertAddress: AlertAddressStatus | null = null,
): LightView[] {
  return [
    data ? { tone: lightTone(data.level), label: 'Data', detail: data.text } : { tone: 'off', label: 'Data', detail: 'Market Data: not set up' },
    broker ? { tone: lightTone(broker.level), label: 'Broker', detail: broker.text } : { tone: 'off', label: 'Broker', detail: 'Broker: no client account yet' },
    { label: 'TradingView', ...tradingViewLight(health, alertAddress, lastAlertAt) },
  ]
}
