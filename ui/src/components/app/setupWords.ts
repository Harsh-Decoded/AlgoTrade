// The setup checklist in words (brief ALG-8 screens; approved previews of the Dashboard, "Setup checklist", and of
// Running strategies, "No runs yet"). Pure, unit-tested.
import type { SetupFacts } from '@/lib/engine/setup'

export type SetupKey = 'market_data' | 'list' | 'alerts' | 'strategy' | 'login' | 'first_run' | 'market' | 'paper_money'
export type SetupStep = { key: SetupKey; done: boolean; words: string }

/** "NIFTY", "NIFTY and BANKNIFTY", "NIFTY, BANKNIFTY and SENSEX". */
const and = (names: string[]) => (names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`)

const loginStep = (f: SetupFacts): SetupStep => ({
  key: 'login',
  done: !!f.account?.loggedIn,
  words: f.account ? `${f.account.name} logged in today` : 'A client account, logged in today',
})

/** The Dashboard's six steps; the card goes once all are done. */
export function dashboardSteps(f: SetupFacts): SetupStep[] {
  return [
    { key: 'market_data', done: f.marketDataConnected, words: 'Market Data connected' },
    {
      key: 'list',
      done: f.listInUse && f.picked.length > 0,
      words: `Today’s instrument list and holiday list, with ${f.picked.length ? and(f.picked) : 'an instrument'} picked`,
    },
    { key: 'alerts', done: f.alertsArrive, words: 'TradingView alerts arrive at the alert address' },
    { key: 'strategy', done: f.strategyRow !== null, words: f.strategyRow ? `A strategy with an alert row: ${f.strategyRow.strategy} on ${f.strategyRow.instrument}` : 'A strategy with an alert row' },
    loginStep(f),
    { key: 'first_run', done: f.firstRun, words: 'The first strategy run, with paper money for its account' },
  ]
}

/** What the first run needs, on Running strategies while there is none. */
export function firstRunSteps(f: SetupFacts): SetupStep[] {
  return [
    { key: 'market', done: f.marketDataConnected && f.listInUse, words: 'Market Data connected, today’s list in use' },
    {
      key: 'strategy',
      done: f.strategyRow !== null,
      words: f.strategyRow ? `${f.strategyRow.strategy} has an alert row for ${f.strategyRow.instrument}` : 'A strategy with an alert row for a picked instrument',
    },
    loginStep(f),
    { key: 'paper_money', done: f.paperMoney, words: f.account ? `Paper money for ${f.account.name}` : 'Paper money for the client account' },
  ]
}

/** "4 of 6 done. This card goes once all six are done." */
export function setupProgressWords(steps: SetupStep[]): string {
  const done = steps.filter((s) => s.done).length
  return `${done} of ${steps.length} done. This card goes once all ${steps.length === 6 ? 'six' : steps.length} are done.`
}
