// The Interactive API page in the states of the approved preview (brief ALG-6 part 6b test plan): logged in with
// orders and positions, nothing traded yet, log in needed, a session the broker ended, a refresh that failed, no client
// account; also loading and the first margin read. Drawn from plain values with React's own server renderer, so no
// browser is needed. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { BrokerMatchView, ContractMatch, Light, RunsPublished, SessionLogRow } from '@/lib/engine/types'
import { accountView, accountsStatus, brokerView, marginView, niftyOption, positionRow } from '@/test/rows'
import { liveCard, published, runCard } from '@/test/runs'
import { InteractiveView, type InteractiveViewProps } from './InteractivePage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined

const row = (event_id: number, at: string, event: string, detail: string): SessionLogRow => ({
  event_id,
  account_id: '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e',
  account_name: 'CLIENT-04',
  at,
  event,
  detail,
  trace_id: `t${event_id}`,
})

const LOG: SessionLogRow[] = [
  row(4, '2026-12-15T03:22:14Z', 'broker_login.finished', 'client DEMO412, investor key; session for today'),
  row(3, '2026-12-15T03:21:40Z', 'broker_login.page_opened', 'the broker’s page, for CLIENT-04'),
  row(2, '2026-12-15T03:15:00Z', 'broker_login.reminder', 'log in to CLIENT-04 before 09:15'),
  row(1, '2026-12-15T03:00:00Z', 'broker_session.expired', 'Mon 14 Dec’s session is no longer valid'),
]

const warn: Light = { level: 'warn', text: 'Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST', code: 'log_in_needed' }
const red: Light = { level: 'error', text: 'Broker: CLIENT-04 has no session and the market is open', code: 'market_open' }

function draw(over: Partial<InteractiveViewProps> = {}) {
  const html = renderToStaticMarkup(
    <InteractiveView
      status={accountsStatus()}
      statusError={null}
      account={accountView()}
      view={brokerView()}
      viewError={null}
      log={LOG}
      logError={null}
      today="2026-12-15"
      checking={false}
      tryingNow={false}
      onRetryStatus={nothing}
      actions={{ checkMargin: nothing, tryNow: nothing, logIn: nothing, logOut: nothing, openAccounts: nothing, openRun: nothing, retryView: nothing, retryLog: nothing }}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

const ACCOUNT_ID = '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e'

const contract = (over: Partial<ContractMatch>): ContractMatch => ({
  segment: 'NSEFO',
  instrument_id: 35021,
  contract: 'NIFTY 22 Dec 24300 CE',
  broker_units: 65,
  runs_units: 65,
  runs: [3],
  state: 'matches',
  lot_size: 65,
  ...over,
})

/** NIFTY ADC TF #2 live on CLIENT-04 with 1 lot (and a paper run), matched at 11:24:00 or differing at 11:25:02. */
function liveDraw(outcome: 'matched' | 'differs'): Partial<InteractiveViewProps> {
  const differs = outcome === 'differs'
  const live = liveCard({
    account_id: ACCOUNT_ID,
    ...(differs ? { state: 'needs_attention', attention: { code: 'broker_differs', words: 'the run’s record and the broker differ' } } : {}),
  })
  const match: BrokerMatchView = {
    account_id: ACCOUNT_ID,
    account_name: 'CLIENT-04',
    at: differs ? '2026-12-15T05:55:02Z' : '2026-12-15T05:54:00Z',
    kind: 'minute',
    outcome,
    contracts: [
      contract({}),
      contract({ instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', runs_units: -65, broker_units: differs ? 0 : -65, state: differs ? 'differs' : 'matches' }),
      contract({ instrument_id: 35010, contract: 'NIFTY26DEC24100PE', runs_units: 0, broker_units: 130, runs: [], state: 'not_from_app' }),
    ],
    detail: null,
  }
  const runs: RunsPublished = published({ runs: [live, runCard({ account_id: ACCOUNT_ID })], broker_matches: [match] })
  const base = brokerView()
  const orders = base.orders!.rows.map((o) => (o.order_id === '1210483328' ? { ...o, from_app: true, run_number: 3, run_tag: 'R3-48214' } : o))
  const far = positionRow({ contract: niftyOption('24100.00', 'PE'), symbol: 'NIFTY26DEC24100PE', instrument_id: 35010, net_quantity: 130, buy_average: '118.00', mtm: '-1163.50' })
  const positions = base.positions!.rows.map((p) => (differs && p.instrument_id === 35022 ? { ...p, net_quantity: 0 } : p))
  return {
    runs,
    view: brokerView({
      orders: { read_at: base.orders!.read_at, rows: orders },
      positions: { read_at: base.positions!.read_at, rows: [...positions, far], total_mtm: '-315.25' },
    }),
  }
}

describe('Interactive API page', () => {
  it('shows skeletons while the accounts are read, and the failure with its retry', () => {
    expect(draw({ status: undefined }).html).toContain('aria-busy="true"')
    expect(draw({ status: undefined, statusError: new Error('engine stopped') }).text).toContain('Could not read the client accounts engine stopped Retry')
  })

  it('c1 logged in: the session, Check margin and Log in again, and the read-only promise', () => {
    const { text } = draw()
    expect(text).toContain(
      'Interactive API The broker session, margin, orders and positions of CLIENT-04 , the account picked in the header. Orders come only from strategy runs: live runs place theirs here. Check margin Log in again',
    )
    expect(text).toContain('Status Logged in today at 08:52:14 Provider XTS Server https://xts.examplebroker.in Client code DEMO412 (investor key)')
    expect(text).toContain('Session for today only; the broker ends it before the next trading day Next login Wed 16 Dec before 09:15 IST, by you; reminders at 08:45 and 09:05 Last check 11:24:14 IST, every minute in market hours')
    expect(text).toContain(
      'Segments NSE F&O, BSE F&O, NSE cash, BSE cash Live trading algo ID 21001 · category 211, sent on every live order Key and secret in this computer’s key store',
    )
  })

  it('h4 an http:// server: the Session card shows the address as typed with the Not encrypted tag', () => {
    const plain = accountView({ server: 'http://203.0.113.25:3000' })
    const { text } = draw({ status: accountsStatus({ accounts: [plain] }), account: plain })
    expect(text).toContain('Provider XTS Server http://203.0.113.25:3000 Not encrypted Client code DEMO412 (investor key)')
    expect(draw().text).not.toContain('Not encrypted')
  })

  it('c2 the margin card: available margin = net margin available, with cash, collateral, used and MTM', () => {
    const { text } = draw()
    expect(text).toContain('Available margin ₹5,74,999.50 Cash available ₹5,00,000.00 Collateral ₹2,00,000.00 Margin used ₹1,25,000.50 MTM (broker) +848.25')
    expect(text).toContain('Read at 11:24:25 IST · every 15 s on this page')
    expect(text).toContain('A live run checks the margin a trade needs against this, plus what its own close frees, before it sends an order (safety rule 1).')
    expect(text).toContain('When the broker’s calculator gives no figure, the order goes out without this check.')
  })

  it('c3 c4 the order book and positions, newest first, each “Not from AlgoTrade”, with no order action anywhere', () => {
    const { text } = draw()
    expect(text).toContain('Today’s orders at the broker for DEMO412, newest first. Refreshed every 10 s on this page; a live run reads it every second while its orders are out.')
    expect(text).toContain('10:12:45 1210483328 NIFTY 22 Dec 2026 24300 PE Sell 65 (1 lot) Market 201.70 Filled Not from AlgoTrade')
    expect(text).toContain('10:12:44 1210483327 NIFTY 22 Dec 2026 24300 CE Buy 65 (1 lot) Market 164.90 Filled Not from AlgoTrade')
    expect(text).toContain('09:41:03 1210471190 NIFTY 22 Dec 2026 24100 PE Buy 130 (2 lots) Limit 118.00 none Cancelled Not from AlgoTrade')
    expect(text).toContain('NIFTY 22 Dec 2026 24300 CE NRML +65 (1 lot) 164.90 none +419.25 Not from AlgoTrade')
    expect(text).toContain('NIFTY 22 Dec 2026 24300 PE NRML −65 (1 lot) none 201.70 +429.00 Not from AlgoTrade')
    expect(text).toContain('Total +848.25')
    expect(text).not.toMatch(/Place order|Modify|Cancel order|Square off|Buy now|Sell now/)
  })

  it('c5 c6 the position match says paper runs are matched with the paper ledger; the session log lists the account’s lines', () => {
    const { text } = draw()
    expect(text).toContain('Position match Paper runs are matched with the paper ledger Every minute in market hours')
    expect(text).toContain('Session log Logins, reminders and session problems for CLIENT-04, newest first (times IST).')
    expect(text).toContain('08:52:14 Logged in client DEMO412, investor key; session for today 08:51:40 Login window opened')
    expect(text).toContain('08:45:00 Reminder log in to CLIENT-04 before 09:15 08:30:00 Session check Mon 14 Dec’s session is no longer valid')
  })

  it('nothing traded yet: the empty order book and positions say what will show', () => {
    const { text } = draw({
      view: brokerView({ orders: { read_at: '2026-12-15T03:50:10Z', rows: [] }, positions: { read_at: '2026-12-15T03:50:10Z', rows: [], total_mtm: '0' } }),
    })
    expect(text).toContain('No orders today Orders placed for DEMO412 show here, from any app or terminal; AlgoTrade’s live runs place theirs here, its paper runs none.')
    expect(text).toContain('No positions DEMO412 holds nothing at the broker.')
  })

  it('reads the margin right after the login: skeletons until the first answer', () => {
    const { html } = draw({ view: brokerView({ margin: null, orders: null, positions: null, reading: ['margin', 'orders', 'positions'] }) })
    expect(html).toContain('aria-label="Reading the margin"')
  })

  it('b5 log in needed before the open: amber banner, Log in first, the last margin unused, nothing to show', () => {
    const account = accountView({ state: { state: 'log_in_needed' }, logged_in_at: null, last_login_day: '2026-12-14', segments: [] })
    const view = brokerView({ margin: null, orders: null, positions: null, last_margin: marginView({ read_at: '2026-12-14T10:14:58Z', available: '612430.25' }), last_check: { at: '2026-12-15T03:15:00Z', result: 'no_session' } })
    const { html, text } = draw({ status: accountsStatus({ accounts: [account], light: warn }), account, view })
    expect(text).toContain('Log in needed for today: the broker ends every API session before the next trading day. The market opens at 09:15 IST.')
    expect(text).not.toContain('Check margin')
    expect(text).toContain('Status Log in needed for Tue 15 Dec')
    expect(text).toContain('Session Mon 14 Dec’s session has ended Next login today, by you Last check 08:45:00 IST: no valid session')
    expect(text).toContain('Log in to read the margin Last read Mon 14 Dec, 15:44:58 IST: ₹6,12,430.25 available. That value is not used for any check.')
    expect(text).toContain('Log in to see today’s orders. Not logged in Orders show here once CLIENT-04 is logged in.')
    expect(text).toContain('Log in to see the positions. Not logged in Positions show here once CLIENT-04 is logged in.')
    expect(html).toContain('role="status"')
  })

  it('b6 a session the broker ended with the market open: red banner as an alert', () => {
    const account = accountView({ state: { state: 'ended', at: '2026-12-15T05:32:07Z', reason: 'the broker refused the session token' }, logged_in_at: null, segments: [] })
    const view = brokerView({ margin: null, orders: null, positions: null, last_check: { at: '2026-12-15T05:32:07Z', result: 'ended', reason: 'the broker refused the session token' } })
    const { html, text } = draw({ status: accountsStatus({ accounts: [account], light: red }), account, view })
    expect(html).toContain('role="alert"')
    expect(text).toContain('The broker ended CLIENT-04’s session at 11:02:07 IST.')
    expect(text).toContain('Status Ended by the broker at 11:02:07')
    expect(text).toContain('Last check 11:02:07 IST: the broker refused the session')
  })

  it('c2 a failed refresh: the old values stay, each card says from when, and Try now', () => {
    const view = brokerView({
      refresh_failed: { at: '2026-12-15T05:54:40Z', reason: 'the broker did not answer within 10 s', next_try_at: '2026-12-15T05:54:55Z', kinds: ['margin', 'orders', 'positions'] },
    })
    const { text } = draw({ view })
    expect(text).toContain('Could not refresh at 11:24:40 IST: the broker did not answer within 10 s.')
    expect(text).toContain('Next try at 11:24:55. The session itself is still valid (last check 11:24:14). Try now')
    expect(text).toContain('Margin From 11:24:25 IST; the last refresh failed.')
    expect(text).toContain('Broker order book From 11:24:30 IST; the last refresh failed.')
    expect(text).toContain('Broker positions From 11:24:30 IST; the last refresh failed.')
    expect(text).toContain('Available margin ₹5,74,999.50')
  })

  it('d1 the session card says whether the account’s live orders carry an algo ID', () => {
    const notSet = accountView({ algo: { choice: 'not_set' } })
    expect(draw({ account: notSet, status: accountsStatus({ accounts: [notSet] }) }).text).toContain(
      'Live trading algo ID not set: no run goes live on this account until it is (Client accounts)',
    )
    const notNeeded = accountView({ algo: { choice: 'not_needed' } })
    expect(draw({ account: notNeeded, status: accountsStatus({ accounts: [notNeeded] }) }).text).toContain('Live trading no algo ID: your broker needs none for these orders')
  })

  it('e6 e4 a live run on the account: the position match, and the orders and positions name the run with its tag', () => {
    const { text } = draw(liveDraw('matched'))
    expect(text).toContain('Position match Every minute in market hours (safety rule 6) Matches · 11:24:00')
    expect(text).toContain('Contract Live runs Broker Difference NIFTY 22 Dec 24300 CE +65 +65 none NIFTY 22 Dec 24300 PE −65 −65 none')
    expect(text).toContain(
      'Live runs NIFTY ADC TF #2 LIVE · 1 lot Not from AlgoTrade NIFTY 22 Dec 24100 PE +130: listed below, never counted for a run Paper runs 1, matched with the paper ledger Next 11:25:00',
    )
    expect(text).toContain('10:12:45 1210483328 NIFTY 22 Dec 2026 24300 PE Sell 65 (1 lot) Market 201.70 Filled LIVE NIFTY ADC TF #2 R3-48214')
    expect(text).toContain('09:41:03 1210471190 NIFTY 22 Dec 2026 24100 PE Buy 130 (2 lots) Limit 118.00 none Cancelled Not from AlgoTrade')
    expect(text).toContain('NIFTY 22 Dec 2026 24300 CE NRML +65 (1 lot) 164.90 none +419.25 LIVE NIFTY ADC TF #2')
    expect(text).toContain('NIFTY 22 Dec 2026 24100 PE NRML +130 (2 lots) 118.00 none −1,163.50 Not from AlgoTrade')
  })

  it('e6 q23 a difference with the broker: the run needs attention, Check positions on its run, and the row says Differs', () => {
    const { text } = draw(liveDraw('differs'))
    expect(text).toContain('Position match Every minute in market hours (safety rule 6) Differs · 11:25:02')
    expect(text).toContain('NIFTY 22 Dec 24300 PE −65 0 +65')
    expect(text).toContain(
      'NIFTY ADC TF #2 needs attention. Nothing new opens on it. Check positions on its run squares off what the broker holds for it or takes the broker’s position (Q-23). Running strategies',
    )
    expect(text).not.toContain('Next 11:2')
    expect(text).toContain('NIFTY 22 Dec 2026 24300 PE NRML 0 none 201.70 +429.00 Differs')
  })

  it('no client account yet: says where to add one', () => {
    const { text } = draw({ status: accountsStatus({ accounts: [] }), account: null, view: undefined, log: undefined })
    expect(text).toContain('The broker session, margin, orders and positions of the client account picked in the header.')
    expect(text).toContain('No client account yet Each strategy run trades for one client account. Add one in Connections > Client accounts')
    expect(text).toContain('Open Client accounts')
  })
})
