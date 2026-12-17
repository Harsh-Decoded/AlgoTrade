// Positions in the states of the approved preview (brief ALG-8b B1-B6; docs/design/screens/positions): holding;
// reversing at the 09:15 open with a leg waiting for its fill and last night's hedge kept until 09:16; P&L unknown with
// the LTP as last seen; a run that needs attention; nothing open; loading; could not read; the database lost; the
// market closed; no client account. Drawn from plain values with React's own server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { PaperOrderRow, RunCard, RunsPublished } from '@/lib/engine/types'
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
  published({ runs, last_match: { at: '2026-12-15T05:54:00Z', kind: 'minute', matched: runs.map((r) => r.run_id), not_matched: [] }, ...over })

function draw(over: Partial<PositionsScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <PositionsScreen
      published={story([ADC, ema(), bank()])}
      error={null}
      accountId={ACCOUNT}
      openOrders={[]}
      prices={LIVE}
      dbDown={false}
      today={TODAY}
      onRetry={nothing}
      onOpenRun={nothing}
      onRunning={nothing}
      onNewRun={nothing}
      onAccounts={nothing}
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
  const order = (over: Partial<PaperOrderRow>): PaperOrderRow => ({
    order_id: 'o1',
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
    expect(text).toContain('Open legs and hedges of the paper runs on CLIENT-04, from the paper ledger. P&L before charges. Times IST.')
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
    expect(text).toContain('Open P&L on CLIENT-04 · the same as Paper trading’s open P&L +₹1,79,741.25')
    expect(text).toContain('Grouped by run, in the order of Running strategies. Stopped runs hold nothing and are left out.')
    expect(text).toContain(`The broker’s own positions for CLIENT-04 (placed outside ${brand.product}) are on Interactive API.`)
    const stopped = draw({ published: story([ADC, bank({ status: 'stopped', label: 'SENSEX ADC TF #1' })]) }).text
    expect(stopped).not.toContain('SENSEX ADC TF #1')
  })

  it('G4 (brief ALG-9): paper runs only until part 9b, and says so while a run is live or live trading is on', () => {
    const live = liveCard({ account_id: ADC.account_id })
    const { text } = draw({ published: published({ runs: [ADC, live] }) })
    expect(text).toContain('Paper runs only Live orders and fills come here with part 9b; the broker’s own view is on Interactive API.')
    expect(text).toContain('NIFTY ADC TF #1 PAPER')
    expect(text).not.toContain('NIFTY ADC TF #2')
    expect(draw().text).not.toContain('Paper runs only')
    expect(draw({ published: published({ live_switch: { on: true, since: null } }) }).text).toContain('Paper runs only')
  })

  it('the summary: open P&L, open lines, the last match and the prices', () => {
    const { text } = draw()
    expect(text).toContain('Open P&L +₹1,79,741.25 legs only; no hedge held now')
    expect(text).toContain('Open lines 4 2 runs holding, 1 holding nothing')
    expect(text).toContain('Last match 11:24:00')
    expect(text).toContain('every run matched its record')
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
    expect(text).toContain('Open P&L on CLIENT-04 · a leg waiting for its fill counts no P&L +₹1,01,403.25')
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
    expect(text).toContain('Open P&L unknown LTP as last seen')
    expect(text).toContain('Open P&L on CLIENT-04 · unknown until prices are back unknown')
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
    expect(text).toContain('Last match Start-up 09:17:40')
    expect(text).toContain('NIFTY EMA Band #1 not matched')
    expect(text).toContain('Open P&L +₹1,79,741.25 what the paper ledger holds')
  })

  it('nothing open: the empty state says which runs hold nothing and what fills the screen', () => {
    const flat = runCard({ state: 'flat', state_words: 'Flat', light: { tone: 'ok', words: 'Following · Flat', short: 'Flat' }, positions: [], positions_open: null, schedule: [] })
    const { text } = draw({ published: story([flat], { ledgers: [ledgerCard({ open: '0' })] }) })
    expect(text).toContain('Open P&L ₹0.00 nothing open')
    expect(text).toContain('Open lines 0 1 run holding nothing')
    expect(text).toContain('Nothing is open on CLIENT-04’s paper ledger')
    expect(text).toContain('NIFTY ADC TF #1 holds nothing now. A run’s legs and hedge show here from its next entry.')
    expect(text).toContain('Running strategies')
    const none = draw({ published: story([], { ledgers: [ledgerCard({ open: '0' })] }) }).text
    expect(none).toContain('No paper run is following on this account. A run’s legs and hedge show here from its first entry.')
    expect(none).toContain('New strategy run')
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
