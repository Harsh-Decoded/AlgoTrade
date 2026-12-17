// The Dashboard in every state of the approved previews (brief ALG-3 test plan: "UI: Dashboard stub renders all light
// states"; brief ALG-8 rule I7: market hours, the setup checklist, before the open, new orders stopped), drawn from plain
// values with React's own server renderer, so no browser is needed. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import { EngineError } from '@/lib/engine/api'
import type { AccountsStatus, AlertAddressStatus, DashboardSnapshot, Health, MarketDataStatus } from '@/lib/engine/types'
import { accepted, accountView, accountsStatus, addressStatus, connected, databaseLost, healthy, marketData, receipt, runLine, snapshot, traded } from '@/test/rows'
import { ledgerCard, liveCard, published, runCard } from '@/test/runs'
import { DashboardView, type DashboardRuns } from './DashboardPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }

/** Before any client account exists. */
const noAccounts = accountsStatus({ accounts: [], light: { level: 'off', text: 'Broker: no client account yet', code: 'no_account' } })

function draw(
  health: Health | null,
  data?: DashboardSnapshot,
  error: unknown = null,
  md: MarketDataStatus | null = marketData(),
  accounts: AccountsStatus | null = noAccounts,
  alertAddress: AlertAddressStatus | null = null,
  runs?: DashboardRuns,
) {
  const html = renderToStaticMarkup(
    <DashboardView
      onChain={() => undefined}
      health={health}
      data={data}
      isPending={!data && !error}
      error={error}
      onRetry={() => undefined}
      density="normal"
      marketData={md}
      accounts={accounts}
      alertAddress={alertAddress}
      today="2026-12-15"
      runs={runs}
    />,
  )
  // the words a person reads (and a screen reader hears), without the markup
  const text = html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)
  return { html, text }
}

describe('Dashboard stub', () => {
  it('shows only a loading skeleton while the engine starts', () => {
    const { html, text } = draw(null)
    expect(html).toContain('aria-busy="true"')
    expect(text).not.toContain('Database')
  })

  it('first start: every signal in words, and an empty alerts card naming where alerts arrive', () => {
    const { text } = draw(healthy, snapshot([]))
    expect(text).toContain('Database Up : PostgreSQL 18.7 on 127.0.0.1:54329')
    expect(text).toContain('Alert receiver This PC only : Listening on 127.0.0.1:8442 only')
    expect(text).toContain('Market Data Not set up')
    expect(text).toContain('Interactive API Not set up')
    expect(text).toContain('No alerts yet')
    expect(text).toContain('is listening on 127.0.0.1:8442 .')
  })

  it('Interactive API: the client accounts’ sessions in words, each account in the detail (brief ALG-6 part 6b, approved preview)', () => {
    const at = (accounts: AccountsStatus | null) => draw(healthy, snapshot([]), null, marketData(), accounts).text
    expect(at(null)).toContain('Interactive API Starting')
    expect(at(accountsStatus())).toContain('Interactive API Logged in · 1 account : CLIENT-04: logged in at 08:52:14 IST')
    const needs = accountsStatus({
      accounts: [accountView({ state: { state: 'log_in_needed' }, logged_in_at: null, last_login_day: '2026-12-14' })],
      light: { level: 'warn', text: 'Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST', code: 'log_in_needed' },
    })
    expect(at(needs)).toContain('Interactive API Log in needed · CLIENT-04 : CLIENT-04: log in before 09:15 IST')
    const open = { ...needs, light: { level: 'error' as const, text: 'Broker: CLIENT-04 is not logged in and the market is open', code: 'market_open' } }
    expect(at(open)).toContain('Interactive API No session · CLIENT-04 : CLIENT-04: nothing can trade until you log in')
  })

  it('Market Data: Starting until its status is read, then the connection in a word with the light’s words', () => {
    expect(draw(healthy, snapshot([]), null, null).text).toContain('Market Data Starting')
    expect(draw(healthy, snapshot([]), null, connected({ prices: { state: 'not_streaming' } })).text).toContain('Market Data Connected : Connected, prices fresh, today’s list in use')
    // with fresh prices: the newest spot update (brief ALG-5 part 5c, approved Dashboard preview v2)
    expect(draw(healthy, snapshot([]), null, connected()).text).toContain('Market Data Fresh : Connected, prices fresh, today’s list in use')
    const html = renderToStaticMarkup(
      <DashboardView onChain={() => undefined} health={healthy} data={snapshot([])} isPending={false} error={null} onRetry={() => undefined} density="normal" marketData={connected()} newestPrice="2026-12-14T05:54:31Z" />,
    )
    expect(html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ')).toContain('Market Data Fresh · 11:24:31')
  })

  it('Alert receiver with the alert address (brief ALG-7 part 7b, approved preview): the last message, or why it is not working', () => {
    const receiving = draw(healthy, snapshot([]), null, marketData(), noAccounts, addressStatus()).text
    expect(receiving).toContain('Alert receiver Receiving · 11:24:01 : alerts.yourdomain.example; last message 11:24:01 IST')
    const getting = addressStatus({ state: { state: 'getting' }, certificate: null, last_message: null })
    expect(draw(healthy, snapshot([]), null, marketData(), noAccounts, getting).text).toContain('Alert receiver Getting certificate : Let’s Encrypt is checking the address')
    expect(draw(databaseLost, snapshot([]), null, marketData(), noAccounts, addressStatus()).text).toContain('Alert receiver Refusing alerts')
  })

  it('alerts arriving: each row with its result, decision id and handling time, and the day’s counts', () => {
    const rows = [
      accepted({ received_at: '2026-12-14T05:54:05.112Z', decision_id: 1046 }),
      receipt({ outcome: 'ignored', reason: 'duplicate', strategy: 'DEMO', instrument: 'NIFTY', side: 'Long', decision_id: 1046, received_at: '2026-12-14T05:53:09.640Z' }),
      receipt({ outcome: 'rejected', reason: 'wrong_secret', strategy: 'DEMO', instrument: 'NIFTY', side: 'Long', received_at: '2026-12-14T05:49:47.902Z' }),
    ]
    const { text } = draw(healthy, snapshot(rows))
    expect(text).toContain('11:24:05.112 DEMO NIFTY Long 11:23 No action No strategy runs D-1046 3 ms')
    expect(text).toContain('Ignored same candle as D-1046 none')
    expect(text).toContain('Rejected wrong secret code none <1 ms')
    expect(text).toContain('1 accepted 1 ignored 1 rejected')
  })

  it('database lost: Down and Refusing alerts in words, rows kept but dimmed under "Not updating since"', () => {
    const { html, text } = draw(databaseLost, snapshot([accepted()]))
    expect(text).toContain('Database Down : Not reachable since 11:24:40 IST: connection refused')
    expect(text).toContain('Alert receiver Refusing alerts')
    expect(text).toContain('Not updating since 11:24:40 IST: the database is not reachable.')
    expect(text).toContain('D-1046')
    expect(html).toContain('[&amp;_tbody]:opacity-60')
  })

  it('a failed read: what failed, its code and trace id, and Retry (standard 9.10)', () => {
    const problem = { type: 'about:blank', title: 'Service Unavailable', status: 503, detail: 'The engine is not running.', code: 'desktop.not_running', trace_id: '93e84bc4c7be4093bedb0ad0a618eb77' }
    const { text } = draw(healthy, undefined, new EngineError(problem))
    expect(text).toContain("Could not read today's alerts")
    expect(text).toContain('desktop.not_running, trace id 93e84bc4c7be4093bedb0ad0a618eb77')
    expect(text).toContain('Retry')
  })
})

const nothing = () => undefined

/** The runs part of the Dashboard; any field can be overridden. */
const dashRuns = (over: Partial<DashboardRuns> = {}): DashboardRuns => ({
  published: published(),
  setup: null,
  logins: [],
  ledger: ledgerCard(),
  onStep: nothing,
  onOpenRun: nothing,
  onNewRun: nothing,
  onLogIn: nothing,
  ...over,
})

/** The preview's three runs: ADC TF Long on NIFTY, EMA Band Short on NIFTY, EMA Band paused for margin on BANKNIFTY. */
function threeRuns() {
  const adc = runCard()
  const ema = runCard({
    run_id: 'r2',
    run_number: 2,
    label: 'NIFTY EMA Band #1',
    lots: 46,
    state: 'short',
    light: { tone: 'ok', words: 'Following · holds Short', short: 'Short' },
    positions: [runCard().positions[0]!, runCard().positions[1]!].map((line) => ({ ...line, expiry: '2026-12-22', strike: '24300', lots: 46 })),
    money: { ...runCard().money, today: '74899.50', since_start: '-67873.00' },
    schedule: [{ at: '2026-12-15T09:45:00Z', run_id: 'r2', label: 'NIFTY EMA Band #1', kind: 'hedge_buy', what: 'Buy hedge: CE about 3% above spot, 22 Dec, 46 lots', waits: false }],
  })
  const bank = runCard({
    run_id: 'r3',
    run_number: 3,
    label: 'BANKNIFTY EMA Band #1',
    instrument: 'BANKNIFTY',
    status: 'paused',
    status_reason: 'margin_short',
    state: 'flat',
    light: { tone: 'error', words: 'Paused · margin short', short: 'Paused · margin short' },
    positions: [],
    money: { ...runCard().money, today: '0', since_start: '-8475.00' },
    schedule: [],
  })
  const stopped = runCard({ run_id: 'r4', label: 'NIFTY ADC TF old', status: 'stopped', stopped_at: '2026-12-11T09:00:00Z', positions: [], schedule: [] })
  const runs = [adc, ema, bank, stopped]
  return published({ runs, schedule: [...adc.schedule, ...ema.schedule].sort((a, b) => Date.parse(a.at) - Date.parse(b.at)) })
}

describe('Dashboard: strategy runs (brief ALG-8 rule I7, approved preview)', () => {
  it('market hours: every run that is not stopped, today’s P&L of all runs, today’s schedule and each run’s decision', () => {
    const rows = [
      accepted({ strategy: 'ADC TF', decision_id: 5252, decision: traded([runLine()]) }),
      accepted({ received_at: '2026-12-14T05:15:01.877Z', strategy: 'EMA Band', instrument: 'BANKNIFTY', decision_id: 5196, decision: traded([runLine({ label: 'BANKNIFTY EMA Band #1', held: 'flat', action: 'enter_long', reason: 'side_differs', outcome: 'margin_short', missing: '845433.25' })]) }),
      accepted({ received_at: '2026-12-14T05:14:01.310Z', strategy: 'ADC TF', decision_id: 5194, decision: traded() }),
    ]
    const { text } = draw(healthy, snapshot(rows), null, marketData(), noAccounts, null, dashRuns({ published: threeRuns() }))
    expect(text).toContain('Strategy runs Every run that is not stopped. P&L before charges. New strategy run')
    expect(text).toContain('Run State Position Today Since start Next')
    expect(text).toContain('NIFTY ADC TF #1 PAPER Long : Following · holds Long NIFTY 15 Dec 24250 · 77 lots +₹4,82,732.25 +₹2,14,714.50 13:30 roll to 22 Dec')
    expect(text).toContain('NIFTY EMA Band #1 PAPER Short : Following · holds Short NIFTY 22 Dec 24300 · 46 lots +₹74,899.50 −₹67,873.00 15:15 buy hedge')
    expect(text).toContain('BANKNIFTY EMA Band #1 PAPER Paused · margin short : Paused · margin short Nothing ₹0.00 −₹8,475.00 Resume or Modify')
    expect(text).toContain('1 stopped run: see Running strategies')
    expect(text).not.toContain('NIFTY ADC TF old PAPER')
    expect(text).toContain('Today’s P&L Before charges. Paper and live are never added together. PAPER 3 runs +₹5,57,631.75')
    expect(text).not.toContain('LIVE 1 run')
    expect(text).toContain('Since start now, minus at the last market close. On paper, CLIENT-04: ₹61,74,871.50 available.')
    expect(text).toContain('Today’s schedule Every run, IST 13:30 NIFTY ADC TF #1: Roll to 22 Dec: square off 15 Dec 24250')
    expect(text).toContain('15:15 NIFTY ADC TF #1: Buy hedge: PE about 3% below spot, 22 Dec, 77 lots 15:15 NIFTY EMA Band #1: Buy hedge: CE about 3% above spot, 22 Dec, 46 lots 15:30 Market closes: today’s P&L kept')
    expect(text).toContain('Alerts and decisions Every alert today, newest first, with each run’s decision.')
    // a message no run traded on is not Traded, whatever the runs decided (brief ALG-8 B8)
    expect(text).toContain('11:24:05.112 ADC TF NIFTY Long 11:23 Preparing NIFTY ADC TF #1: holds Long, nothing to do D-5252 3 ms')
    expect(text).toContain('10:45:01.877 EMA Band BANKNIFTY Long 11:23 Margin short BANKNIFTY EMA Band #1: enter Long; paused, short by ₹8,45,433.25 D-5196')
    expect(text).toContain('10:44:01.310 ADC TF NIFTY Long 11:23 Traded NIFTY ADC TF #1: enter Long D-5194')
    expect(text).not.toContain(`Set up ${brand.product}`)
  })

  it('a live run: its LIVE badge, and today’s P&L of paper and live runs on lines of their own, never added together (brief ALG-9 G5)', () => {
    const live = liveCard({ started_at: '2026-12-15T04:28:00Z' })
    const { text } = draw(healthy, snapshot([]), null, marketData(), noAccounts, null, dashRuns({ published: published({ runs: [runCard(), live], live_switch: { on: true, since: '2026-12-15T04:20:00Z' } }) }))
    expect(text).toContain('NIFTY ADC TF #2 LIVE Long')
    expect(text).toContain('Today’s P&L Before charges. Paper and live are never added together. PAPER 1 run +₹4,82,732.25 LIVE 1 run · CLIENT-04 at the broker +₹932.75')
    expect(text).toContain('Since start now, minus at the last market close. NIFTY ADC TF #2 went live at 09:58 today, so its day starts there.')
  })

  it('the setup checklist until all six steps are done, the empty runs card beside an empty schedule', () => {
    const setup = [
      { key: 'market_data' as const, done: true, words: 'Market Data connected' },
      { key: 'list' as const, done: true, words: 'Today’s instrument list and holiday list, with NIFTY picked' },
      { key: 'alerts' as const, done: true, words: 'TradingView alerts arrive at the alert address' },
      { key: 'strategy' as const, done: true, words: 'A strategy with an alert row: ADC TF on NIFTY' },
      { key: 'login' as const, done: false, words: 'CLIENT-04 logged in today' },
      { key: 'first_run' as const, done: false, words: 'The first strategy run, with paper money for its account' },
    ]
    const runs = dashRuns({ published: published({ runs: [], schedule: [], ledgers: [] }), setup, ledger: null })
    const { text } = draw(healthy, snapshot([accepted()]), null, marketData(), noAccounts, null, runs)
    expect(text).toContain(`Set up ${brand.product} 4 of 6 done. This card goes once all six are done.`)
    expect(text).toContain('Market Data connected : done')
    expect(text).toContain('CLIENT-04 logged in today : to do Log in The first strategy run, with paper money for its account : to do New strategy run')
    // as in the approved preview, the card's header offers New strategy run even before the first run
    expect(text).toContain('Strategy runs Every run that is not stopped. P&L before charges. New strategy run No strategy runs yet')
    expect(text).toContain('No strategy runs yet A run follows one strategy’s alerts on one instrument for one client account, on paper. New strategy run')
    expect(text).toContain('Today’s schedule Every run, IST Nothing scheduled: no runs yet.')
    expect(text).not.toContain('Today’s P&L')
  })

  it('before the open: the account’s runs wait for its login and the banner says so', () => {
    const logins = [{ accountId: 'a', name: 'CLIENT-04', title: 'CLIENT-04 needs today’s login', body: 'Its 3 runs send no order until then, not even the 09:16 hedge sales.' }]
    const { text } = draw(healthy, snapshot([]), null, marketData(), noAccounts, null, dashRuns({ logins }))
    expect(text).toContain('CLIENT-04 needs today’s login Its 3 runs send no order until then, not even the 09:16 hedge sales. Log in to CLIENT-04')
  })

  it('new orders stopped: the banner with both ways out, and a roll at its time squares off instead', () => {
    const stopped = published({ switch: { new_orders: 'stopped', hedge_buys_run: false, rolls_run: false, since: '2026-12-15T05:56:40Z' } })
    const { text } = draw(healthy, snapshot([]), null, marketData(), noAccounts, null, dashRuns({ published: stopped }))
    expect(text).toContain('New orders stopped since 11:26:40 Nothing new opens on any run. Hedge buys and rolls are stopped too. Closing still happens. Allow new orders… Square off everything…')
    expect(text).toContain('13:30 square off (rolls stopped)')
  })

  it('database lost: the runs’ figures stay, dimmed', () => {
    const { html } = draw(databaseLost, snapshot([]), null, marketData(), noAccounts, null, dashRuns())
    expect(html).toContain('flex flex-col gap-4 opacity-60')
  })
})
