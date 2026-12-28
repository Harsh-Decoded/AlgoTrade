import { describe, expect, it } from 'vitest'
import {
  atTheBroker,
  brokerMatchWords,
  brokerSquareOffWords,
  decisionLineWords,
  eventRef,
  eventTime,
  headWords,
  holdsBrief,
  holdsWords,
  lastMessageWords,
  liveOrdersSentence,
  liveOrdersShort,
  livePositionLamp,
  lotsWords,
  maxLossUsedWords,
  nextActionWords,
  noHedgeWords,
  positionWords,
  quitQuestion,
  runBanner,
  runDecisionWords,
  runLineWords,
  sideSinceWords,
  signalLamp,
  signedPoints,
  signedRupees,
  signedUnits,
  squareOffWords,
  sumAmounts,
  watchWords,
  whenWords,
} from './runWords'
import { runLine } from '@/test/rows'
import { eventLine, leg, LIMIT_ORDERS, liveCard, NOW, runCard, TODAY } from '@/test/runs'

describe('amounts (addendum F.5)', () => {
  it('signs P&L with the rupee symbol and Indian grouping, and colours it by its sign', () => {
    expect(signedRupees('214714.50')).toEqual({ text: '+₹2,14,714.50', tone: 'pos' })
    expect(signedRupees('-67873')).toEqual({ text: '−₹67,873.00', tone: 'neg' })
    expect(signedRupees('0.00')).toEqual({ text: '₹0.00', tone: 'zero' })
    expect(signedPoints('-35.55')).toEqual({ text: '−35.55', tone: 'neg' })
    expect(signedPoints('74.2')).toEqual({ text: '+74.20', tone: 'pos' })
  })

  it('adds amounts exactly, and an unknown one makes the sum unknown (rule E6)', () => {
    expect(sumAmounts(['214714.50', '-67873.00', '-8475.00', '-101325.00'])).toBe('37041.50')
    expect(sumAmounts(['0.1', '0.2'])).toBe('0.30')
    expect(sumAmounts(['-0.05', '0.01'])).toBe('-0.04')
    expect(sumAmounts([])).toBe('0.00')
    expect(sumAmounts(['1.00', null])).toBeNull()
  })

  it('shows lots and units together', () => {
    expect(lotsWords(77, 5005)).toBe('77 lots (5,005 units)')
    expect(lotsWords(1, 65)).toBe('1 lot (65 units)')
    expect(lotsWords(10, null)).toBe('10 lots')
  })
})

describe('times', () => {
  it('names the day only when it is not today', () => {
    expect(whenWords('2026-12-15T08:00:00Z', TODAY)).toBe('13:30')
    expect(whenWords('2026-12-15T08:00:00Z', TODAY, true)).toBe('Today 13:30')
    expect(whenWords('2026-12-16T03:46:00Z', TODAY)).toBe('Wed 09:16')
    expect(whenWords('2026-12-22T08:00:00Z', TODAY)).toBe('Tue 22 Dec 13:30')
  })

  it('writes event times to the millisecond, with the weekday for another day', () => {
    expect(eventTime('2026-12-15T03:46:00.204Z', TODAY)).toBe('09:16:00.204')
    expect(eventTime('2026-12-11T05:01:02.374Z', TODAY)).toBe('Fri 10:31:02.374')
  })

  it('links an event line to its decisions, folded lines from the first to the last', () => {
    expect(eventRef({ decision_id: 5092, first_decision_id: null, trigger: 'message' })).toBe('D-5092')
    expect(eventRef({ decision_id: 5098, first_decision_id: null, trigger: 'timer' })).toBe('D-5098 · timer')
    expect(eventRef({ decision_id: 5252, first_decision_id: 5100, trigger: 'message' })).toBe('D-5100 … D-5252')
    expect(eventRef({ decision_id: null, first_decision_id: null, trigger: null })).toBe('')
  })

  it('writes the missing-signal settings and the next timed action', () => {
    expect(watchWords({ alert_after_secs: 90, square_off_after_secs: 300 })).toBe('1 min 30 s, then square off after 5 min')
    const roll = runCard().schedule[0]!
    expect(nextActionWords(roll, TODAY)).toBe('13:30 roll NIFTY ADC TF #1 to 22 Dec')
    expect(nextActionWords({ ...roll, waits: true }, TODAY)).toBe('waiting: roll NIFTY ADC TF #1 to 22 Dec')
  })
})

describe('the signal card', () => {
  it('says what the run holds and the last message, as the preview does', () => {
    const card = runCard()
    expect(holdsWords(card, TODAY)).toBe('Long in 15 Dec 24250 since Fri 11 Dec 10:31:02, spot 24,238.20')
    expect(holdsWords(runCard({ money: { ...card.money, trade_entry_spot: null } }), TODAY)).toBe('Long in 15 Dec 24250 since Fri 11 Dec 10:31:02')
    expect(lastMessageWords(card, TODAY)).toBe('11:24:01 · 11:23 candle · Long')
    expect(sideSinceWords(card, TODAY)).toBe('since Fri 11 Dec, 10:30 candle, NIFTY at 24,236.40')
  })

  it('never shows a position as held while its orders are out (addendum F.7)', () => {
    const card = runCard({ state: 'entering_short', positions: [leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', expiry: '2026-12-22', strike: '24300' })] })
    expect(holdsWords(card, TODAY)).toBe('Opening Short in 22 Dec 24300')
    expect(holdsWords(runCard({ state: 'flat', positions: [] }), TODAY)).toBe('Nothing')
    expect(holdsWords(runCard({ state: 'needs_attention' }), TODAY)).toBe('Unclear: see Check positions')
  })

  it('n4 says that the day’s messages ended while options still trade until 15:45', () => {
    const ended = runCard({ signal: { ...runCard().signal, watch: 'market_closed' } })
    expect(signalLamp(ended, NOW, true)).toEqual({ tone: 'off', word: 'Messages ended', title: 'The day’s last candle ends at 15:30 IST; the watch starts again at 09:15 IST' })
  })

  it('lights the watch: on time, late, market closed, paused by you in amber and after a failure in red', () => {
    expect(signalLamp(runCard(), NOW, true)).toEqual({ tone: 'ok', word: 'On time', title: 'Last message 30 s ago; late after 1 min 30 s' })
    const late = runCard({ signal: { ...runCard().signal, watch: 'late', received_at: '2026-12-15T05:53:01Z' } })
    expect(signalLamp(late, NOW, true)).toMatchObject({ tone: 'bad', word: 'Late 1 min 30 s', title: 'No message since 11:23:01 IST' })
    expect(signalLamp(runCard({ signal: { ...runCard().signal, watch: 'market_closed' } }), NOW, false).word).toBe('Market closed')
    expect(signalLamp(runCard({ status: 'paused', status_reason: 'by_owner' }), NOW, true).tone).toBe('warn')
    expect(signalLamp(runCard({ status: 'paused', status_reason: 'margin_short' }), NOW, true).tone).toBe('bad')
    expect(signalLamp(runCard({ status: 'stopped' }), NOW, true)).toMatchObject({ tone: 'off', word: 'Stopped' })
  })

  it('shows the hedge row when no hedge is held', () => {
    expect(noHedgeWords(runCard())).toBe('None now · next bought at 15:15')
    expect(noHedgeWords(runCard({ settings: { ...runCard().settings, hedge_on: false } }))).toBe('Off')
  })
})

describe('the confirmations (addendum F.4)', () => {
  it('names what a run holds in a dialog’s first line', () => {
    expect(holdsBrief(runCard(), TODAY)).toBe('Long in 15 Dec 24250, 77 lots')
    expect(holdsBrief(runCard({ state: 'flat', positions: [] }), TODAY)).toBe('nothing')
    expect(holdsBrief(runCard({ state: 'needs_attention' }), TODAY)).toBe('unclear (see Check positions)')
  })

  it('lists a run in a confirmation with what it holds and where', () => {
    expect(runLineWords(runCard())).toEqual({ holds: 'Long · 77 lots', where: 'NIFTY · CLIENT-04 · 15 Dec 24250' })
    const paused = runCard({ label: 'BANKNIFTY EMA Band #1', instrument: 'BANKNIFTY', state: 'flat', positions: [], status: 'paused', status_reason: 'margin_short', status_words: 'Paused: margin short' })
    expect(runLineWords(paused)).toEqual({ holds: 'Nothing', where: 'BANKNIFTY · CLIENT-04 · paused, margin short' })
    const opening = runCard({ state: 'entering_short', positions: [leg({ kind: 'put_leg', contract: 'NIFTY 22 Dec 24300 PE', expiry: '2026-12-22', strike: '24300', waiting: true })] })
    expect(runLineWords(opening).holds).toBe('Opening Short · 77 lots')
  })

  it('names a run’s position in a table', () => {
    expect(positionWords(runCard())).toBe('NIFTY 15 Dec 24250 · 77 lots')
    expect(positionWords(runCard({ state: 'flat', positions: [] }))).toBe('Nothing')
    expect(positionWords(runCard({ state: 'entering_short', positions: [leg({ kind: 'put_leg', expiry: '2026-12-22', strike: '24300', waiting: true })] }))).toBe('NIFTY 22 Dec 24300 · orders out')
  })

  it('squares off in the plan’s order: what was sold is bought back first', () => {
    const card = runCard()
    expect(squareOffWords(card.positions)).toBe('the PE is bought back first, then the CE sold')
    const hedge = leg({ kind: 'hedge', contract: 'NIFTY 22 Dec 23500 PE', option: 'PE', strike: '23500', expiry: '2026-12-22' })
    expect(squareOffWords([...card.positions, hedge])).toBe('the PE is bought back first, then the CE and the hedge sold')
    expect(squareOffWords([leg({ contract: 'NIFTY 22 Dec 24350 CE', expiry: '2026-12-22', strike: '24350' })])).toBe('the CE is sold')
    const twoCalls = [leg(), leg({ contract: 'NIFTY 22 Dec 24350 CE', expiry: '2026-12-22', strike: '24350', side: 'sold' })]
    expect(squareOffWords(twoCalls)).toBe('the 22 Dec 24350 CE is bought back first, then the 15 Dec 24250 CE sold')
    expect(squareOffWords([leg({ waiting: true })])).toBeNull()
  })
})

describe('the banner over a run', () => {
  it('says nothing while the run simply follows', () => {
    expect(runBanner(runCard(), [], NOW)).toBeNull()
  })

  it('needs attention: red, with Check positions', () => {
    const b = runBanner(runCard({ state: 'needs_attention', attention: { code: 'orders_out_at_restart', words: 'Orders were out when the app stopped.' } }), [], NOW)
    expect(b).toMatchObject({ tone: 'destructive', title: 'Needs attention: Orders were out when the app stopped', action: 'check_positions' })
  })

  it('paused for margin: red, with the figures from the event log and Paper trading', () => {
    const events = [eventLine({ event: 'run.margin_refused', reason: 'margin_short', tone: 'error', detail: 'margin ₹71,40,600.00 needed, ₹62,95,166.75 available, ₹8,45,433.25 missing' })]
    const b = runBanner(runCard({ status: 'paused', status_reason: 'margin_short', status_words: 'Paused: margin short', state: 'flat' }), events, NOW)
    // as the approved preview: when it paused, from the event log
    expect(b).toMatchObject({ tone: 'destructive', icon: 'wallet', title: 'Paused at 11:24:01: margin short', action: 'paper_trading' })
    expect(b?.body).toMatch(/^Margin ₹71,40,600.00 needed, ₹62,95,166.75 available, ₹8,45,433.25 missing\. The margin a trade needs/)
  })

  it('paused because the broker gave no margin: red, what happened first, then what to do (rule X5)', () => {
    const events = [eventLine({ event: 'run.margin_refused', reason: 'margin_not_checked', tone: 'error', detail: 'the broker refused the margin check: Request Failed (e-calculatemargin-0003)' })]
    const b = runBanner(runCard({ status: 'paused', status_reason: 'margin_not_checked', status_words: 'Paused: margin could not be checked', state: 'flat' }), events, NOW)
    expect(b).toMatchObject({ tone: 'destructive', icon: 'paused' })
    expect(b?.title).toMatch(/: margin could not be checked$/)
    expect(b?.body).toBe('The broker refused the margin check: Request Failed (e-calculatemargin-0003). No order was sent. Resume to try again: the next message is matched.')
    expect(b?.action).toBeUndefined()
  })

  it('paused by you: amber', () => {
    expect(runBanner(runCard({ status: 'paused', status_reason: 'by_owner', status_words: 'Paused: by you' }), [], NOW)?.tone).toBe('warning')
    const paused = [eventLine({ event: 'run.paused', reason: 'by_owner', trigger: 'owner', at: '2026-12-15T05:50:14Z' }), eventLine({ event: 'run.paused', at: '2026-12-15T04:00:00Z' })]
    expect(runBanner(runCard({ status: 'paused', status_reason: 'by_owner', status_words: 'Paused: by you' }), paused, NOW)?.title).toBe('Paused by you at 11:20:14')
    expect(runBanner(runCard({ status: 'paused', status_reason: 'by_owner', status_words: 'Paused: by you' }), [], NOW)?.title).toBe('Paused: by you')
  })

  it('waiting for fresh prices counts down the 10 seconds (Q-17)', () => {
    const preparing = { since: '2026-12-15T05:54:30Z', until: '2026-12-15T05:54:40Z', words: 'Reversing to Short', decision_id: 5092 }
    const b = runBanner(runCard({ preparing }), [], NOW)
    expect(b?.title).toBe('Reversing to Short: waiting for fresh prices, 9 s left')
    expect(b?.body).toContain('If none does by 11:24:40, it opens nothing')
  })

  it('a change not made for want of prices stays red until the next message', () => {
    expect(runBanner(runCard({ not_placed_at: '2026-12-15T03:45:10Z' }), [], NOW)?.title).toBe('Not done at 09:15:10: no fresh prices within 10 seconds')
  })

  it('n9 says when a change not made is tried again: at the next message, or at 09:15 after the day’s last one', () => {
    const notPlaced = runCard({ not_placed_at: '2026-12-15T10:01:11Z' })
    expect(runBanner(notPlaced, [], NOW)?.body).toContain('An alert was sent; the next message tries again.')
    const kept = { ...notPlaced, signal: { ...notPlaced.signal, kept: true } }
    expect(runBanner(kept, [], NOW)?.body).toContain('An alert was sent; the last message is matched at 09:15.')
  })

  it('waiting for the broker login offers the login', () => {
    const b = runBanner(runCard({ waiting: { code: 'waiting_for_broker_login', words: 'Waiting for the broker login (CLIENT-04)' } }), [], NOW)
    expect(b).toMatchObject({ tone: 'warning', title: 'Waiting for the broker login (CLIENT-04)', action: 'log_in' })
  })

  it('signals late: red, with the square-off time', () => {
    const signal = { ...runCard().signal, watch: 'late' as const, received_at: '2026-12-15T07:32:01Z', late_since: '2026-12-15T07:33:31Z', square_off_at: '2026-12-15T07:37:01Z' }
    const b = runBanner(runCard({ signal }), [], NOW)
    expect(b?.title).toBe('Signals late since 13:03:31')
    expect(b?.body).toBe('No message from ADC TF on NIFTY since 13:02:01. What it holds is kept and nothing new opens. If none comes by 13:07:01, the legs and the hedge are squared off and the run pauses.')
  })

  it('P&L unknown and waiting for fills', () => {
    expect(runBanner(runCard({ money: { ...runCard().money, unknown: true } }), [], NOW)?.title).toBe('P&L unknown')
    const waiting = runCard({ state: 'reversing', state_words: 'Reversing to Short (waiting for fills)', positions: [leg({ waiting: true, average_price: null })] })
    expect(runBanner(waiting, [], NOW)?.title).toBe('Reversing to Short: waiting for fills')
  })
})

describe("each run's decision on a message", () => {
  it('names the run and says what it decided', () => {
    expect(decisionLineWords(runLine())).toBe('NIFTY ADC TF #1: holds Long, nothing to do')
    const entering = runLine({ label: 'BANKNIFTY EMA Band #1', held: 'flat', action: 'enter_long', reason: 'side_differs' })
    expect(decisionLineWords(entering)).toBe('BANKNIFTY EMA Band #1: enter Long; preparing the orders')
    expect(decisionLineWords({ ...entering, outcome: 'placed' })).toBe('BANKNIFTY EMA Band #1: enter Long')
    expect(decisionLineWords({ ...entering, outcome: 'margin_short', missing: '845433.25' })).toBe('BANKNIFTY EMA Band #1: enter Long; paused, short by ₹8,45,433.25')
    expect(decisionLineWords({ ...entering, outcome: 'not_placed', detail: 'the app stopped before its orders were sent' })).toBe(
      'BANKNIFTY EMA Band #1: enter Long; nothing sent: the app stopped before its orders were sent',
    )
    expect(runDecisionWords({ held: 'flat', action: 'enter_long', reason: 'side_differs' })).toBe('enter Long')
    expect(runDecisionWords({ held: 'long', action: 'reverse_to_short', reason: 'side_differs' })).toBe('reverse to Short')
    expect(runDecisionWords({ held: 'long', action: 'square_off', reason: 'flat_signal' })).toBe('square off (Flat)')
    expect(runDecisionWords({ held: 'flat', action: 'no_action', reason: 'run_paused' })).toBe('not followed, paused')
    expect(runDecisionWords({ held: 'long', action: 'no_action', reason: 'market_closed' })).toBe('kept for the 09:15 open')
  })
})

describe('Quit (brief ALG-8 K1)', () => {
  it('asks only while a run is not stopped, naming the runs that hold positions', () => {
    const holding = runCard({ label: 'NIFTY ADC TF #1' })
    const entering = runCard({ label: 'NIFTY ADC TF #2', positions: [], operation: 'entering' })
    const empty = runCard({ label: 'NIFTY ADC TF #3', positions: [], operation: null })
    const stopped = runCard({ label: 'NIFTY ADC TF #4', status: 'stopped', positions: [], operation: null })
    expect(quitQuestion([])).toBeNull()
    expect(quitQuestion([stopped])).toBeNull()
    expect(quitQuestion([empty, stopped])).toEqual({ holders: [], held: 'No run holds a position.' })
    expect(quitQuestion([holding, empty, stopped])).toEqual({ holders: [holding], held: '1 run holds positions.' })
    expect(quitQuestion([holding, entering, empty])?.held).toBe('2 runs hold positions.')
  })
})

describe('max loss used (rule E5)', () => {
  it('the loss since start in rupees and paise against the whole-rupee limit, with its share once above zero, as the preview writes it', () => {
    expect(maxLossUsedWords('0', '500000', 0)).toBe('₹0 of ₹5,00,000')
    expect(maxLossUsedWords('0.00', '500000.00', 0)).toBe('₹0 of ₹5,00,000')
    expect(maxLossUsedWords('67873.00', '200000', 34)).toBe('₹67,873.00 of ₹2,00,000 (34%)')
    expect(maxLossUsedWords('101325', '100000', 101)).toBe('₹1,01,325.00 of ₹1,00,000 (101%)')
    expect(maxLossUsedWords(null, '200000', null)).toBe('cannot act without prices')
  })
})

describe('the words beside the run name', () => {
  it('say when a stopped run stopped and why, else the light (approved preview)', () => {
    const today = '2026-12-15'
    const maxLoss = runCard({ status: 'stopped', status_reason: 'max_loss', stopped_at: '2026-12-10T08:52:06Z' })
    expect(headWords(maxLoss, today)).toBe('Stopped Thu 10 Dec 14:22:06 · max loss reached')
    const byYou = runCard({ status: 'stopped', status_reason: 'by_owner', stopped_at: '2026-12-15T05:49:14Z' })
    expect(headWords(byYou, today)).toBe('Stopped 11:19:14 · by you')
    expect(headWords(runCard(), today)).toBe(runCard().light.words)
  })
})

describe('a live run (brief ALG-9)', () => {
  it('says how its orders go, in a sentence and in short (Q-22)', () => {
    expect(liveOrdersSentence(LIMIT_ORDERS)).toBe('a limit with up to 1% room, sent again at the new best price after 10 s and then once more with 2% room if not filled')
    expect(liveOrdersSentence({ ...LIMIT_ORDERS, retries_at_best: 2 })).toBe('a limit with up to 1% room, sent again at the new best price after 10 s (up to 2 times) and then once more with 2% room if not filled')
    expect(liveOrdersSentence({ ...LIMIT_ORDERS, retries_at_best: 0, limit_room_percent: '0.5' })).toBe('a limit with up to 0.5% room, then once more with 2% room if not filled in 10 s')
    expect(liveOrdersSentence({ ...LIMIT_ORDERS, order_type: 'market', retry_after_secs: 15 })).toBe('a limit with 2% room, sent once more if not filled in 15 s')
    expect(liveOrdersShort(LIMIT_ORDERS)).toBe('a limit with up to 1% room, then the retries')
    expect(liveOrdersShort({ ...LIMIT_ORDERS, order_type: 'market' })).toBe('a limit with 2% room, then once more')
    expect(signedUnits(65)).toBe('+65')
    expect(signedUnits(-1300)).toBe('−1,300')
    expect(signedUnits(0)).toBe('0')
  })

  it('its Broker match line: matches, differs, not read, not yet, and sits out while its orders are out (E6)', () => {
    expect(brokerMatchWords(runCard(), TODAY)).toBeNull()
    expect(brokerMatchWords(liveCard(), TODAY)).toEqual({ tone: 'ok', word: 'Matches the broker · 11:24:00', more: 'checked every minute in market hours against CLIENT-04’s positions' })
    const differs = liveCard({ broker_match: { outcome: 'differs', at: '2026-12-15T05:55:02Z', words: 'NIFTY 22 Dec 24300 PE: the runs hold -65, the broker 0' } })
    expect(brokerMatchWords(differs, TODAY)).toEqual({ tone: 'bad', word: 'Differs from the broker · 11:25:02', more: 'NIFTY 22 Dec 24300 PE: the runs hold −65, the broker 0' })
    expect(brokerMatchWords(liveCard({ operation: 'entering_long' }), TODAY)?.word).toBe('Sits out while orders are out')
    expect(brokerMatchWords(liveCard({ broker_match: { outcome: 'waiting', at: null, words: 'Waiting for CLIENT-04’s login' } }), TODAY)).toEqual({ tone: 'off', word: 'Not matched yet', more: 'Waiting for CLIENT-04’s login' })
  })

  it('its position: never held while orders are out, and each leg beside what the broker holds', () => {
    expect(livePositionLamp(runCard())).toBeNull()
    expect(livePositionLamp(liveCard())?.word).toBe('Matches the broker')
    expect(livePositionLamp(liveCard({ positions: [leg({ waiting: true })] }))?.word).toBe('Not held until both legs fill')
    expect(livePositionLamp(liveCard({ positions: [] }))?.word).toBe('Holds nothing')
    const [ce, pe] = liveCard().positions
    expect(atTheBroker(ce!)).toEqual({ text: '+65', differs: false })
    expect(atTheBroker({ ...pe!, broker_units: 0 })).toEqual({ text: '0', differs: true })
    expect(atTheBroker({ ...pe!, broker_units: null })).toBeNull()
  })

  it('Check positions squares off what the broker holds for the run, bought back first, with the run’s live orders (Q-23)', () => {
    const rows = [
      { contract: 'NIFTY 22 Dec 24300 CE', instrument_id: 35021, run_units: 65, broker_units: 65 },
      { contract: 'NIFTY 22 Dec 24300 PE', instrument_id: 35022, run_units: -65, broker_units: -65 },
    ]
    expect(brokerSquareOffWords(rows, 65, LIMIT_ORDERS)).toBe('The PE is bought back first, then the CE sold at the broker: 1 lot each, with the run’s live orders (a limit with up to 1% room, then the retries)')
    expect(brokerSquareOffWords([{ ...rows[0]!, broker_units: 0 }, rows[1]!], 65, null)).toBe('The PE is bought back at the broker: 1 lot')
    expect(brokerSquareOffWords([{ ...rows[0]!, broker_units: 0 }], 65, LIMIT_ORDERS)).toBeNull()
  })

  it('a live run waits for the match with the broker, and says the record and the broker differ (Q-23)', () => {
    const waiting = liveCard({ waiting: { code: 'waiting_for_broker_match', words: 'Waiting for the match with the broker’s positions (CLIENT-04)' } })
    expect(runBanner(waiting, [], NOW)).toMatchObject({ tone: 'warning', icon: 'hourglass', title: 'Waiting for the match with the broker’s positions (CLIENT-04)' })
    const differs = liveCard({
      state: 'needs_attention',
      attention: { code: 'broker_differs', words: 'the run’s record and the broker differ' },
      broker_match: { outcome: 'differs', at: '2026-12-15T05:55:02Z', words: 'NIFTY 22 Dec 24300 PE: the runs hold -65, the broker 0' },
    })
    expect(runBanner(differs, [], NOW)).toMatchObject({ tone: 'destructive', title: 'Needs attention: the run’s record and the broker differ', action: 'check_positions' })
  })
})
