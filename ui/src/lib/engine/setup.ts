// What the setup checklist needs (brief ALG-8 screens; flow answer A3, "dashboard checklist, no setup wizard"): read
// from what the other pages already read, so it changes the moment a step is done. `null` until all of it has loaded.
import { usePickedAccount } from './accounts'
import { useAlertAddressStatus } from './alertAddress'
import { useMarketData } from './marketData'
import { useRuns } from './runs'
import { useStrategies } from './strategies'

export type SetupFacts = {
  marketDataConnected: boolean
  /** today's instrument list is in use */
  listInUse: boolean
  /** the instruments picked on the Instruments screen */
  picked: string[]
  /** a TradingView alert has arrived at the alert address, which works */
  alertsArrive: boolean
  /** the first active strategy's first alert row */
  strategyRow: { strategy: string; instrument: string } | null
  /** the header's client account */
  account: { accountId: string; name: string; loggedIn: boolean } | null
  /** the header's account has paper money */
  paperMoney: boolean
  /** a run exists on an account with paper money */
  firstRun: boolean
}

export function useSetupFacts(): SetupFacts | null {
  const md = useMarketData().data
  const strategies = useStrategies().data
  const address = useAlertAddressStatus().data
  const runs = useRuns().data
  const [account] = usePickedAccount()
  if (!md || !strategies || !address || !runs) return null
  const active = strategies.strategies.filter((s) => !s.retired_at && s.rows.length > 0)
  const first = active.find((s) => !s.development) ?? active[0] ?? null
  const funded = new Set(runs.ledgers.filter((l) => l.period !== null).map((l) => l.account_id))
  return {
    marketDataConnected: md.connection.state === 'connected',
    listInUse: md.list.state === 'in_use',
    picked: [...new Set(md.picks.map((p) => p.name))],
    alertsArrive: address.state.state === 'working' && address.last_message !== null,
    strategyRow: first ? { strategy: first.name, instrument: first.rows[0]!.instrument } : null,
    account: account ? { accountId: account.account_id, name: account.name, loggedIn: account.state.state === 'logged_in' } : null,
    paperMoney: !!account && funded.has(account.account_id),
    firstRun: runs.runs.some((r) => funded.has(r.account_id)),
  }
}
