// Positions in the states of the approved previews (brief ALG-8b B1-B6; part 9b A1-A3, B1-B6; docs/design/screens/positions):
// holding; reversing at the 09:15 open with a leg waiting for its fill and last night's hedge kept until 09:16; P&L
// unknown with the LTP as last seen; a run that needs attention; nothing open; loading; could not read; the database
// lost; the market closed; no client account; and with a live run: all modes, Live only, Paper only, a live leg open at
// the broker, the broker differing, and Live picked before any run went live. Drawn from plain values with React's own
// server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { BrokerMatchView, ContractMatch, RunCard, RunOrderRow, RunsPublished } from '@/lib/engine/types'
import { LIVE_ID, livePutOrder } from '@/test/records'
import { TODAY, leg, ledgerCard, liveCard, published, runCard } from '@/test/runs'
import { PositionsScreen, type PositionsScreenProps } from './PositionsPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const ACCOUNT = ledgerCard().account_id
const ADC = runCard()
const EMA_ID = '0193f5a2-0000-7000-8000-000000000002'
const BANK_ID = '0193f5a2-0000-7000-8000-000000000003'

/** NIFTY EMA Band #1 holding Short since 09:15:05 (the 8a story at 11:24:31). */
const ema = (over: Partial<RunCard> = {}): RunCard =>
  runCard({
    run_id: EMA_ID,
    run_number: 2,
    label: 'NIFTY EMA Band #1',
    strategy_name: 'EMA Band',
    lots: 46,
    units: 2990,
    state: 'short',
    state_words: 'Short',
    light: { tone: 'ok', words: 'Following · holds Short', short: 'Short' },
    money: { ...ADC.money, trade_entered_at: '2026-12-15T03:45:05Z', trade_direction: 'short', trade_number: 4 },
    positions: [
      leg({ contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 42001, expiry: '2026-12-22', strike: '24300', side: 'sold', lots: 46, units: 2990, average_price: '196.05', last_price: '216.30', pnl: '-60547.50' }),
      leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 42002, expiry: '2026-12-22', strike: '24300', option: 'PE', side: 'bought', lots: 46, units: 2990, average_price: '194.50', last_price: '179.20', pnl: '-45747.00' }),
    ],
    positions_open: '-106294.50',
    schedule: [{ at: '2026-12-15T09:45:00Z', run_id: EMA_ID, label: 'NIFTY EMA Band #1', kind: 'hedge_buy', what: 'Buy hedge: CE about 3% above spot, 22 Dec, 46 lots', waits: false }],
    ...over,
  })

/** BANKNIFTY EMA Band #1, paused at 10:45:02 for want of margin: holds nothing. */
const bank = (over: Partial<RunCard> = {}): RunCard =>
  runCard({
    run_id: BANK_ID,
    run_number: 3,
    label: 'BANKNIFTY EMA Band #1',
    instrument: 'BANKNIFTY',
    strategy_name: 'EMA Band',
    lots: 50,
    units: 1500,
    status: 'paused',
    status_reason: 'margin_short',
    status_words: 'Paused: margin short',
    state: 'flat',
    state_words: 'Flat',
    light: { tone: 'error', words: 'Paused · margin short', short: 'Paused · margin short' },
    money: { ...ADC.money, has_trade: false, trade: null, trade_number: null, trade_direction: null, trade_entered_at: null, trade_entry_spot: null, points_since_entry: null },
    positions: [],
    positions_open: null,
    schedule: [],
    ...over,
  })

const LIVE = { tone: 'ok' as const, word: 'Live', sub: 'last tick 11:24:31', downSince: null }

const story = (runs: RunCard[], over: Partial<RunsPublished> = {}): RunsPublished =>
  published({ runs, last_match: { at: '2026-12-15T05:54:00Z', kind: 'minute', matched: runs.filter((r) => r.mode === 'paper').map((r) => r.run_id), not_matched: [] }, ...over })

/** NIFTY ADC TF #2 (run 5): live with 1 lot, holding Long since 09:59:03 (the 9a story). */
const live = (over: Partial<RunCard> = {}): RunCard =>
  liveCard({ run_id: LIVE_ID, run_number: 5, money: { ...liveCard().money, trade_entered_at: '2026-12-15T04:29:03Z' }, ...over })

const contract = (over: Partial<ContractMatch>): ContractMatch => ({
  segment: 'NSEFO',
  instrument_id: 35021,
  contract: 'NIFTY 22 Dec 24300 CE',
  broker_units: 65,
  runs_units: 65,
  runs: [5],
  state: 'matches',
  lot_size: 65,
  ...over,
})

/** CLIENT-04's 11:24:00 match: the live run's legs match, and the broker holds a put no live run placed. */
const brokerMatch = (over: Partial<BrokerMatchView> = {}): BrokerMatchView => ({
  account_id: ACCOUNT,
  account_name: 'CLIENT-04',
  at: '2026-12-15T05:54:00Z',
  kind: 'minute',
  outcome: 'matched',
  contracts: [
    contract({}),
    contract({ instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', broker_units: -65, runs_units: -65 }),
    contract({ instrument_id: 35010, contract: 'NIFTY 22 Dec 24100 PE', broker_units: 65, runs_units: 0, runs: [], state: 'not_from_app' }),
  ],
  detail: null,
  ...over,
})

function draw(over: Partial<PositionsScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <PositionsScreen
      published={story([ADC, ema(), bank()])}
      error={null}
      accountId={ACCOUNT}
      openOrders={[]}
      prices={LIVE}
      mode="all"
      dbDown={false}
      today={TODAY}
      onMode={nothing}
      onRetry={nothing}
      onOpenRun={nothing}
      onRunning={nothing}
      onNewRun={nothing}
      onAccounts={nothing}
      onInteractive={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

/** 09:15:04: EMA Band reverses to Short; its call sells wait for a bid, last night's hedges are sold at 09:16. */
function reversing() {
  const sale = (runId: string, label: string) => ({ at: '2026-12-15T03:46:00Z', run_id: runId, label, kind: 'hedge_sale', what: 'Sell the hedge (22 Dec 23500 PE)', waits: false })
  const hedge = (over: Parameters<typeof leg>[0]) =>
    leg({ kind: 'hedge', contract: 'NIFTY 22 Dec 23500 PE', instrument_id: 43001, expiry: '2026-12-22', strike: '23500', option: 'PE', side: 'bought', average_price: '21.30', last_price: '17.60', ...over })
  const adc = runCard({
    positions: [
      leg({ last_price: '46.55', pnl: '-423172.75' }),
      leg({ kind: 'put_leg', contract: 'NIFTY 15 Dec 24250 PE', option: 'PE', side: 'sold', average_price: '125.85', last_price: '14.95', pnl: '555054.50' }),
      hedge({ pnl: '-18518.50' }),
    ],
    positions_open: '113363.25',
    schedule: [sale(ADC.run_id, 'NIFTY ADC TF #1'), ...ADC.schedule],
  })
  const reversingEma = ema({
    state: 'reversing',
    state_words: 'Reversing to Short (waiting for fills)',
    operation: 'reverse_to_short',
    decision_id: 5092,
    light: { tone: 'warn', words: 'Reversing to Short · waiting for fills', short: 'Reversing · waiting for fills' },
    positions: [
      leg({ contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 42001, expiry: '2026-12-22', strike: '24300', side: 'sold', lots: 46, units: 2990, average_price: null, last_price: '196.40', pnl: null, trade: null, waiting: true }),
      leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 42002, expiry: '2026-12-22', strike: '24300', option: 'PE', side: 'bought', lots: 46, units: 2990, average_price: '194.50', last_price: '194.20', pnl: '-897.00' }),
      hedge({ lots: 46, units: 2990, pnl: '-11063.00', trade: 3 }),
    ],
    positions_open: '-11960.00',
    schedule: [sale(EMA_ID, 'NIFTY EMA Band #1')],
  })
  const order = (over: Partial<RunOrderRow>): RunOrderRow => ({
    order_id: 'o1',
    mode: 'paper',
    sent_at: '2026-12-15T03:45:04.259Z',
    run_id: EMA_ID,
    run_label: 'NIFTY EMA Band #1',
    decision_id: 5092,
    trade: 4,
    what_for: 'Reverse to Short: open the Short',
    contract: 'NIFTY 22 Dec 24300 CE',
    side: 'sell',
    lots: 27,
    units: 1755,
    child: 1,
    children: 2,
    attempt: 1,
    status: 'open',
    filled_at: null,
    price: null,
    waited_ms: null,
    check_at: '2026-12-15T03:45:14.259Z',
    cancelled_at: null,
    latency_us: 4_250_000,
    latency_why: 'waited 4.21 s for fresh prices and the margin check',
    live: null,
    ...over,
  })
  const orders = [order({}), order({ order_id: 'o2', sent_at: '2026-12-15T03:45:04.260Z', lots: 19, units: 1235, child: 2, check_at: '2026-12-15T03:45:14.260Z' })]
  const runs = [adc, reversingEma, bank({ status: 'following', status_reason: null, status_words: 'Following', light: { tone: 'ok', words: 'Following · Flat', short: 'Flat' } })]
  return {
    published: published({
      at: '2026-12-15T03:45:04.700Z',
      runs,
      ledgers: [ledgerCard({ open: '101403.25' })],
      last_match: { at: '2026-12-15T03:45:00Z', kind: 'minute', matched: [ADC.run_id, BANK_ID], not_matched: [] },
    }),
    openOrders: orders,
  }
}

describe('Positions', () => {
  it('B1: the paper ledger’s open lines grouped by run, each with its subtotal, and the account’s open P&L', () => {
    const { text } = draw()
    expect(text).toContain('Open legs and hedges of the runs on CLIENT-04: paper runs from the paper ledger, live runs from the broker’s fills. P&L before charges. Times IST.')
    expect(text).toContain('NIFTY ADC TF #1 PAPER Long since Fri 11 Dec 10:31')
    expect(text).toContain('ADC TF · 77 lots · trade 4 +₹2,86,035.75')
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE Bought 77 5,005 131.10 71.45 −₹2,98,548.25')
    expect(text).toContain('Put leg NIFTY 15 Dec 24250 PE Sold 77 5,005 125.85 9.05 +₹5,84,584.00')
    expect(text).toContain('Hedge None now · bought at 15:15 (PE about 3% below spot, 22 Dec)')
    expect(text).toContain('NIFTY EMA Band #1 PAPER Short since 09:15:05')
    expect(text).toContain('EMA Band · 46 lots · trade 4 −₹1,06,294.50')
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Sold 46 2,990 196.05 216.30 −₹60,547.50')
    expect(text).toContain('Hedge None now · bought at 15:15 (CE about 3% above spot, 22 Dec)')
    // a run holding nothing is one line; a stopped one is left out
    expect(text).toContain('BANKNIFTY EMA Band #1 PAPER Paused · margin short')
    expect(text).toContain('EMA Band · 50 lots · holds nothing')
    expect(text).toContain('PAPER Open P&L, paper runs · the same as Paper trading’s open P&L +₹1,79,741.25')
    expect(text).toContain('Grouped by run, in the order of Running strategies; each run with its mode. Paper and live are never added together. Stopped runs hold nothing and are left out.')
    expect(text).toContain('Interactive API shows CLIENT-04’s own book at the broker: its positions with the broker’s prices, its order book and its margin.')
    // no live run: no broker column and no list of the broker's other positions
    expect(text).not.toContain('At the broker')
    const stopped = draw({ published: story([ADC, bank({ status: 'stopped', label: 'SENSEX ADC TF #1' })]) }).text
    expect(stopped).not.toContain('SENSEX ADC TF #1')
  })

  it('the summary: open P&L, open lines, the last match and the prices', () => {
    const { text } = draw()
    expect(text).toContain('Open P&L PAPER +₹1,79,741.25 legs only; no hedge held now')
    expect(text).toContain('Open lines 4 2 runs holding, 1 holding nothing')
    expect(text).toContain('Last match PAPER Paper ledger 11:24:00')
    expect(text).toContain('every run matched its record')
    expect(text).not.toContain('LIVE')
    expect(text).toContain('Prices Live')
    expect(text).toContain('last tick 11:24:31')
  })

  it('B6: a leg that expires today says what happens to it at the roll time', () => {
    const { text } = draw()
    expect(text).toContain('15 Dec expires today: both legs roll to 22 Dec at 13:30, strike chosen again, 77 lots')
    const stoppedRolls = runCard({ schedule: [{ ...ADC.schedule[0]!, what: 'Square off 15 Dec 24250 (expires today; rolls are stopped)' }] })
    expect(draw({ published: story([stoppedRolls]) }).text).toContain('15 Dec expires today: rolls are stopped, so both legs are squared off at 13:30')
    const noRoll = runCard({ schedule: [] })
    expect(draw({ published: story([noRoll]) }).text).toContain('15 Dec expires today: the legs settle at 15:30 at their intrinsic value if nothing closes them')
  })

  it('B3, B4: at the open a leg waiting for its fill counts no P&L, and last night’s hedge names its trade', () => {
    const { text } = draw(reversing())
    expect(text).toContain('NIFTY EMA Band #1 PAPER Reversing to Short (waiting for fills)')
    expect(text).toContain('EMA Band · 46 lots · D-5092 −₹11,960.00')
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Sell 46 2,990 waiting no bid yet no fill yet')
    expect(text).toContain('2 sell orders (27 and 19 lots) sent 09:15:04.259; they fill at the first bid; fill check at 09:15:14')
    expect(text).toContain('Hedge · trade 3 NIFTY 22 Dec 23500 PE Bought 46 2,990 21.30 17.60 −₹11,063.00')
    expect(text).toContain('Last night’s hedge, bought for the Long (trade 3, which has ended): sold at 09:16, and its P&L counts in trade 3')
    // ADC's hedge belongs to its open trade: only when it is sold
    expect(text).toContain('Hedge NIFTY 22 Dec 23500 PE Bought 77 5,005 21.30 17.60 −₹18,518.50 Last night’s hedge: sold at 09:16.')
    expect(text).toContain('PAPER Open P&L, paper runs · a leg waiting for its fill counts no P&L +₹1,01,403.25')
    expect(text).toContain('Open lines 6 2 runs holding, 1 waiting for a fill')
    expect(text).toContain('2 runs matched; NIFTY EMA Band #1 had orders out')
  })

  it('B2: Market Data down: the LTP as last seen with its time, every P&L unknown, never a guess', () => {
    const unknown = (card: RunCard) =>
      ({
        ...card,
        money: { ...card.money, unknown: true },
        light: { tone: 'error', words: `Holds ${card.state === 'long' ? 'Long' : 'Short'} · P&L unknown`, short: `${card.state === 'long' ? 'Long' : 'Short'} · P&L unknown` },
        positions: card.positions.map((p) => ({ ...p, last_price: null, seen_price: p.last_price, seen_at: '2026-12-15T05:53:12Z', pnl: null })),
        positions_open: null,
      }) as RunCard
    const { text } = draw({
      published: story([unknown(ADC), unknown(ema()), bank()], { ledgers: [ledgerCard({ open: null })] }),
      prices: { tone: 'bad', word: 'Down', sub: 'since 11:23:12, reconnecting', downSince: '2026-12-15T05:53:12Z' },
    })
    expect(text).toContain('P&L unknown: Market Data down since 11:23:12')
    expect(text).toContain('LTP as last seen, with its time. Nothing new opens and max loss cannot act until prices are back.')
    expect(text).toContain('NIFTY ADC TF #1 PAPER Long · P&L unknown')
    expect(text).toContain('ADC TF · 77 lots · trade 4 unknown')
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE Bought 77 5,005 131.10 71.45 · 11:23:12 unknown')
    expect(text).toContain('Open P&L PAPER unknown LTP as last seen')
    expect(text).toContain('PAPER Open P&L, paper runs · unknown until prices are back unknown')
    expect(text).toContain('Prices Down')
    expect(text).toContain('since 11:23:12, reconnecting')
    expect(text).not.toContain('+₹2,86,035.75')
  })

  it('B5: a run that needs attention says why, lists what the ledger holds and, in red, what it lacks', () => {
    const attention = ema({
      state: 'needs_attention',
      state_words: 'Needs attention',
      attention: { code: 'orders_out_at_restart', words: 'Orders were out when the app stopped' },
      light: { tone: 'error', words: 'Needs attention: orders were out when the app stopped', short: 'Needs attention' },
      positions: [
        leg({ contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 42001, expiry: '2026-12-22', strike: '24300', side: 'sold', lots: 46, units: 2990, average_price: null, last_price: null, pnl: null, trade: null, missing: true }),
        leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 42002, expiry: '2026-12-22', strike: '24300', option: 'PE', side: 'bought', lots: 46, units: 2990, average_price: '194.50', last_price: '190.85', pnl: '-10913.50' }),
        leg({ kind: 'hedge', contract: 'NIFTY 22 Dec 23500 PE', instrument_id: 43001, expiry: '2026-12-22', strike: '23500', option: 'PE', side: 'bought', lots: 46, units: 2990, average_price: '21.30', last_price: '17.20', pnl: '-12259.00', trade: 3 }),
      ],
      positions_open: '-23172.50',
      schedule: [],
    })
    const { text, html } = draw({
      published: story([ADC, attention, bank()], { last_match: { at: '2026-12-15T03:47:40Z', kind: 'start_up', matched: [ADC.run_id, BANK_ID], not_matched: [EMA_ID] } }),
    })
    expect(text).toContain('NIFTY EMA Band #1 needs attention')
    expect(text).toContain('Orders were out when the app stopped. Nothing is sent for this run until you check its positions: take them as the run’s record, or square them off.')
    expect(text).toContain('Check positions…')
    expect(text).toContain('NIFTY EMA Band #1 PAPER Needs attention: orders were out when the app stopped')
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Not held: the run’s record has it, the paper ledger does not')
    expect(html).toContain('data-state="mismatch"')
    expect(text).toContain('In red: what the run’s record says it holds and the paper ledger does not.')
    expect(text).toContain('Last night’s hedge: its 09:16 sale waits, as every timer of this run does, until you check its positions.')
    expect(text).toContain('Last match PAPER Paper ledger Start-up 09:17:40')
    expect(text).toContain('NIFTY EMA Band #1 not matched')
    expect(text).toContain('Open P&L PAPER +₹1,79,741.25 what the paper ledger holds')
  })

  it('nothing open: the empty state says which runs hold nothing and what fills the screen', () => {
    const flat = runCard({ state: 'flat', state_words: 'Flat', light: { tone: 'ok', words: 'Following · Flat', short: 'Flat' }, positions: [], positions_open: null, schedule: [] })
    const { text } = draw({ published: story([flat], { ledgers: [ledgerCard({ open: '0' })] }) })
    expect(text).toContain('Open P&L PAPER ₹0.00 nothing open')
    expect(text).toContain('Open lines 0 1 run holding nothing')
    expect(text).toContain('Nothing is open on CLIENT-04')
    expect(text).not.toContain('Nothing is open on CLIENT-04’s paper ledger')
    expect(text).toContain('NIFTY ADC TF #1 holds nothing now. A run’s legs and hedge show here from its next entry.')
    expect(text).toContain('Running strategies')
    const none = draw({ published: story([], { ledgers: [ledgerCard({ open: '0' })] }) }).text
    expect(none).toContain('No run is following on this account. A run’s legs and hedge show here from its first entry.')
    expect(none).toContain('New strategy run')
    // with the Mode filter on Paper, the paper ledger's own words (8b)
    const paper = draw({ published: story([flat], { ledgers: [ledgerCard({ open: '0' })] }), mode: 'paper' }).text
    expect(paper).toContain('Nothing is open on CLIENT-04’s paper ledger')
  })

  it('outside market hours the LTP is the last close, labelled Close', () => {
    const { text } = draw({ published: story([ADC], { market_open: false }), prices: { tone: 'off', word: 'Closed', sub: 'LTP is the last close', downSince: null } })
    expect(text).toContain('131.10 71.45 Close −₹2,98,548.25')
    expect(text).toContain('Prices Closed')
  })

  it('loading: grey bars, never zeros; could not read: why, with Try again', () => {
    const loading = draw({ published: undefined })
    expect(loading.html).toContain('aria-busy="true"')
    expect(loading.text).not.toContain('₹')
    const failed = draw({ published: undefined, error: new Error('engine not running') })
    expect(failed.text).toContain('Could not read the positions')
  })

  it('the database lost: the last figures stay, dimmed, with the time they stopped updating', () => {
    const { text, html } = draw({ dbDown: true })
    expect(text).toContain('The database is not reachable: not updating since 11:24:31')
    expect(text).toContain('The last figures stay, dimmed. No order is sent while it is down.')
    expect(html).toContain('opacity-60')
    expect(text).toContain('+₹1,79,741.25')
  })

  it('no client account: says where to add one', () => {
    const { text } = draw({ published: story([], { ledgers: [] }) })
    expect(text).toContain('No client account yet')
    expect(text).toContain('Client accounts')
  })
})

describe('Positions with live runs (part 9b)', () => {
  it('A1, A3, B1, B2, B5: all modes: each run with its badge, the broker’s units beside a live line, a LIVE and a PAPER figure', () => {
    const { text } = draw({ published: story([ADC, ema(), bank(), live()], { broker_matches: [brokerMatch()] }) })
    // a paper line has a dash where a live line has what the broker held at the last match
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE Bought 77 5,005 — 131.10 71.45 −₹2,98,548.25')
    expect(text).toContain('NIFTY ADC TF #2 LIVE Long since 09:59:03')
    expect(text).toContain('ADC TF · 1 lot · trade 1 · CLIENT-04 at the broker +₹932.75')
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Bought 1 65 +65 164.90 172.05 +₹464.75')
    expect(text).toContain('Put leg NIFTY 22 Dec 24300 PE Sold 1 65 −65 148.20 141.00 +₹468.00')
    expect(text).toContain('Hedge None now · bought at 15:15')
    // one total per mode, never one sum
    expect(text).toContain('LIVE Open P&L, live runs · the broker’s figures matched at 11:24:00 +₹932.75')
    expect(text).toContain('PAPER Open P&L, paper runs · the same as Paper trading’s open P&L +₹1,79,741.25')
    expect(text).toContain('Open P&L LIVE +₹932.75 PAPER +₹1,79,741.25 never added together')
    expect(text).toContain('Open lines 6 3 runs holding: 1 live, 2 paper; 1 holding nothing')
    expect(text).toContain('Last match LIVE Broker 11:24:00')
    expect(text).toContain('PAPER Paper ledger 11:24:00')
    expect(text).toContain('live runs with the broker, paper runs with their record')
    // what the broker holds that no live run placed: listed, never counted
    expect(text).toContain(`At the broker, not from ${brand.product} CLIENT-04’s positions that no live run placed, as the 11:24:00 match read them. Never counted for a run or in a total.`)
    expect(text).toContain('Contract Side Lots Units at the broker NIFTY 22 Dec 24100 PE Bought 1 +65')
  })

  it('A2: the Mode filter on Live shows the live runs and the broker’s other positions only', () => {
    const { text } = draw({ published: story([ADC, ema(), bank(), live()], { broker_matches: [brokerMatch()] }), mode: 'live' })
    expect(text).toContain('Live runs only. Paper runs show with All or Paper.')
    expect(text).toContain('NIFTY ADC TF #2 LIVE')
    expect(text).not.toContain('NIFTY ADC TF #1')
    expect(text).not.toContain('PAPER')
    expect(text).toContain('Open P&L LIVE +₹932.75 legs only; no hedge held now')
    expect(text).toContain('Open lines 2 1 live run holding')
    expect(text).toContain('Last match LIVE Broker 11:24:00')
    expect(text).toContain('every minute in market hours; matches; the next at 11:25:00')
    expect(text).toContain('LIVE Open P&L, live runs · the broker’s figures matched at 11:24:00 +₹932.75')
    expect(text).toContain('NIFTY 22 Dec 24100 PE Bought 1 +65')
  })

  it('A2: the Mode filter on Paper leaves the live run, the broker’s column and its other positions out', () => {
    const { text } = draw({ published: story([ADC, ema(), bank(), live()], { broker_matches: [brokerMatch()] }), mode: 'paper' })
    expect(text).toContain('Grouped by run, in the order of Running strategies. Stopped runs hold nothing and are left out.')
    expect(text).not.toContain('NIFTY ADC TF #2')
    expect(text).not.toContain('At the broker')
    expect(text).not.toContain('LIVE')
    expect(text).toContain('Call leg NIFTY 15 Dec 24250 CE Bought 77 5,005 131.10 71.45 −₹2,98,548.25')
    expect(text).toContain('Open P&L PAPER +₹1,79,741.25 legs only; no hedge held now')
    expect(text).toContain('Last match PAPER Paper ledger 11:24:00')
    expect(text).toContain('every run matched its record')
  })

  it('B3: a live leg open at the broker is not held: it sits out of the match, with its limit, try and check', () => {
    const entering = live({
      state: 'entering_long',
      state_words: 'Entering Long (waiting for fills)',
      operation: 'enter_long',
      decision_id: 6120,
      light: { tone: 'warn', words: 'Entering Long · waiting for fills', short: 'Entering · waiting for fills' },
      positions: [
        leg({ contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 35021, expiry: '2026-12-22', strike: '24300', lots: 1, units: 65, average_price: '182.45', last_price: '182.50', pnl: '3.25', trade: 1 }),
        leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 35022, expiry: '2026-12-22', strike: '24300', option: 'PE', side: 'sold', lots: 1, units: 65, average_price: null, last_price: null, pnl: null, trade: null, waiting: true }),
      ],
      positions_open: '3.25',
    })
    const put = livePutOrder({ status: 'open', filled_at: null, price: null, check_at: '2026-12-15T04:29:12.701Z' }, { state: 'open', filled_lots: 0, executions: 0 })
    const { text, html } = draw({
      published: story([entering], { at: '2026-12-15T04:29:03.700Z', broker_matches: [brokerMatch({ at: '2026-12-15T04:29:00Z', contracts: [] })] }),
      openOrders: [put],
      mode: 'live',
    })
    expect(text).toContain('NIFTY ADC TF #2 LIVE Entering Long (waiting for fills)')
    expect(text).toContain('ADC TF · 1 lot · D-6120 +₹3.25')
    // the call bought after the 09:59:00 match: the next match reads it
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Bought 1 65 next match 10:00:00 182.45 182.50 +₹3.25')
    expect(text).toContain('Put leg NIFTY 22 Dec 24300 PE Sell 1 65 sits out waiting — no fill yet')
    expect(html).toContain('data-state="waiting"')
    expect(text).toContain('Sell open at the broker · limit 168.35 (best bid 170.10 less 1%) · broker order 2190766871 · try 1 of 3 · check at 09:59:12. Not held until both legs fill.')
    expect(text).toContain('LIVE Open P&L, live runs · a leg waiting at the broker counts no P&L +₹3.25')
    expect(text).toContain('Open P&L LIVE +₹3.25 a leg waiting at the broker counts nothing yet')
    expect(text).toContain('Open lines 2 1 live run holding, 1 waiting for a fill')
    expect(text).toContain('Last match LIVE Broker 09:59:00')
    expect(text).toContain('every minute in market hours; matches; the next at 10:00:00')
  })

  it('B4: the broker differs: a banner names the contract and what to do, the line is red with both figures', () => {
    const differing = live({
      state: 'needs_attention',
      state_words: 'Needs attention',
      attention: { code: 'broker_differs', words: 'The broker’s positions differ from what the live runs hold' },
      light: { tone: 'error', words: 'Needs attention: The broker’s positions differ from what the live runs hold.', short: 'Needs attention' },
    })
    const match = brokerMatch({
      at: '2026-12-15T05:55:02Z',
      outcome: 'differs',
      contracts: [
        contract({}),
        contract({ instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', broker_units: 0, runs_units: -65, state: 'differs' }),
        contract({ instrument_id: 35010, contract: 'NIFTY 22 Dec 24100 PE', broker_units: 65, runs_units: 0, runs: [], state: 'not_from_app' }),
      ],
    })
    const { text, html } = draw({
      published: story([ADC, ema(), differing], { at: '2026-12-15T05:55:09Z', broker_matches: [match], last_match: { at: '2026-12-15T05:55:00Z', kind: 'minute', matched: [ADC.run_id, EMA_ID], not_matched: [] } }),
    })
    expect(text).toContain('NIFTY ADC TF #2 differs from the broker')
    expect(text).toContain(
      'At 11:25:02 CLIENT-04 held no NIFTY 22 Dec 24300 PE at the broker, where this run holds 1 lot sold. Nothing new opens on this run and its timers wait; the call is kept as it is. Check positions shows both sides and what you can do.',
    )
    expect(text).toContain('Check positions…')
    expect(text).toContain('NIFTY ADC TF #2 LIVE Needs attention: differs from the broker')
    expect(text).toContain('ADC TF · 1 lot · trade 1 · CLIENT-04 at the broker +₹932.75')
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Bought 1 65 +65 164.90 172.05 +₹464.75')
    expect(text).toContain('Put leg NIFTY 22 Dec 24300 PE Sold 1 65 0 the run −65 148.20 141.00 +₹468.00')
    expect(html.match(/data-state="mismatch"/g)).toHaveLength(1)
    expect(text).toContain('The broker holds none: read twice, the second time at 11:25:02.')
    expect(text).toContain('LIVE Open P&L, live runs · the run’s record; the broker differs since 11:25:02 +₹932.75')
    expect(text).toContain('Open P&L LIVE +₹932.75 PAPER +₹1,79,741.25 the live figure is the run’s record')
    expect(text).toContain('Last match LIVE Broker 11:25:02: differs')
    expect(text).toContain('PAPER Paper ledger 11:25:00')
    expect(text).toContain('NIFTY ADC TF #2’s put')
    expect(text).toContain('as the 11:25:02 match read them')
  })

  it('a missed minute match: the broker’s figures stay, dimmed, with when they are from', () => {
    // 11:40:05: no match since 11:24:00 (the account's session ended)
    const { text, html } = draw({ published: story([live()], { at: '2026-12-15T06:10:05Z', broker_matches: [brokerMatch()] }), mode: 'live' })
    expect(text).toContain('Call leg NIFTY 22 Dec 24300 CE Bought 1 65 +65 164.90 172.05 +₹464.75')
    expect(html).toContain('title="From the 11:24:00 match: the next match did not come"')
    expect(text).toContain('Last match LIVE Broker 11:24:00')
    expect(text).toContain('the next match did not come; the figures at the broker are from then')
    // after the close: dimmed too, and the next match is the next market day's
    const closed = draw({ published: story([live()], { at: '2026-12-15T10:05:00Z', market_open: false, broker_matches: [brokerMatch({ at: '2026-12-15T09:59:00Z' })] }), mode: 'live' })
    expect(closed.html).toContain('title="From the 15:29:00 match: the next match did not come"')
    expect(closed.text).toContain('every minute in market hours; matches; the next when the market opens')
    // a read that failed keeps the figures of the match before it
    const failed = draw({ published: story([live()], { broker_matches: [brokerMatch({ outcome: 'not_read', detail: 'the broker session ended (Invalid token)' })] }), mode: 'live' })
    expect(failed.html).toContain('title="From an earlier match: the 11:24:00 read failed"')
    expect(failed.text).toContain('Broker 11:24:00: not read')
  })

  it('A2: Live picked before any run went live says how a run goes live', () => {
    const { text } = draw({ mode: 'live' })
    expect(text).toContain('Open P&L LIVE ₹0.00 no live run')
    expect(text).toContain('Open lines 0 no live run on CLIENT-04')
    expect(text).toContain('Last match LIVE No match')
    expect(text).toContain('the broker is matched while a live run exists')
    expect(text).toContain('No live run on CLIENT-04 yet')
    expect(text).toContain('A run trades live once live trading is on (the switch in the header) and the run is started with Mode Live on New strategy run, with 1 lot first. The paper runs show with All or Paper.')
    expect(text).toContain('New strategy run')
    expect(text).not.toContain('NIFTY ADC TF #1')
  })
})
