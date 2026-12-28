// The words of Logs and alerts (brief ALG-8c; approved previews docs/design/screens/logs-and-alerts): each rule's words
// as the previews show them. Sample values only.
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { ChainOrder, ChangedStep, DecidedStep, PlanStep } from '@/lib/engine/types'
import { logLine, marginShortChain, marginShortLine, nothingLine, reverseChain, reverseLine } from '@/test/logs'
import {
  alertLevel,
  auditDetails,
  auditTime,
  bellNote,
  bellTime,
  byDay,
  changedWords,
  childOf,
  decidedWords,
  decisionOutcome,
  decisionWhat,
  fieldValue,
  liveOrderWords,
  hiddenNote,
  lineLevel,
  logPagerWords,
  marginWords,
  messageWords,
  missingMargin,
  nearestStrikes,
  newWords,
  nothingToDoSwitch,
  ordersTitle,
  otherFields,
  parseDecisionNumber,
  planWords,
  quoteUsed,
  runsWords,
  shortTrace,
  statusWords,
  stepTime,
  triggerWords,
  verdictWords,
  waitedWords,
  warningsNote,
  whoWord,
} from './logWords'

const TODAY = '2026-12-15'
const step = <K extends string>(kind: K, steps = reverseChain().steps) => steps.find((s) => s.kind === kind)!

describe('alerts and the bell (rules B1 to B3)', () => {
  it('an error alert is urgent (red), the rest warnings (amber)', () => {
    expect(alertLevel('error')).toEqual({ word: 'Urgent', tone: 'bad' })
    expect(alertLevel('warning')).toEqual({ word: 'Warning', tone: 'warn' })
  })

  it('groups alerts by their IST day, today first, keeping the order given', () => {
    const groups = byDay(
      [
        { at: '2026-12-15T05:15:02Z' },
        { at: '2026-12-14T18:31:00Z' },
        { at: '2026-12-14T02:55:00Z' },
      ],
      TODAY,
    )
    expect(groups.map((g) => [g.label, g.rows.length])).toEqual([
      ['Today · Tue 15 Dec', 2],
      ['Mon 14 Dec', 1],
    ])
  })

  it('the bell shows an alert’s time today, with its day before; its note counts what is not seen', () => {
    expect(bellTime('2026-12-15T05:15:02.311Z', TODAY)).toBe('10:45:02')
    expect(bellTime('2026-12-14T02:55:00Z', TODAY)).toBe('Mon 14 Dec 08:25:00')
    expect(bellNote(1, 20)).toBe('1 not seen · the newest 20')
    expect(bellNote(0, 3)).toBe('All seen · the newest 3')
    expect(newWords(2)).toBe('2 new')
  })
})

describe('the Event log list (rule C1)', () => {
  it('says what started a decision', () => {
    expect(triggerWords('message')).toBe('Message')
    expect(triggerWords('kept_message')).toBe('Market open')
    expect(triggerWords('timer')).toBe('Timer')
    expect(triggerWords('owner')).toBe('You')
  })

  it('says what was decided, as the approved preview does', () => {
    expect(decisionWhat(marginShortLine())).toBe('Enter Long')
    expect(decisionWhat(reverseLine())).toBe('Reverse to Short, on the kept message D-5090')
    expect(decisionWhat(nothingLine(5252, 23))).toBe('Long · 11:23 candle: holds Long')
    expect(decisionWhat({ ...reverseLine(), trigger: 'timer', asked: 'hedge_sell_time', message: null })).toBe('Sell last night’s hedge')
  })

  it('names the run, or how many', () => {
    expect(runsWords(reverseLine())).toBe('NIFTY EMA Band #1')
    expect(runsWords({ ...reverseLine(), runs: [] })).toBeNull()
    expect(runsWords({ ...reverseLine(), runs: [...reverseLine().runs, ...marginShortLine().runs] })).toBe('2 runs')
  })

  it('says how a decision ended: Traded, Not placed and why, Kept for the open, No action', () => {
    expect(decisionOutcome(reverseLine())).toEqual({ word: 'Traded', tone: 'success' })
    expect(decisionOutcome(marginShortLine())).toEqual({ word: 'Not placed: margin short', tone: 'destructive' })
    expect(decisionOutcome(nothingLine(5252, 23))).toEqual({ word: 'No action', tone: 'neutral' })
    expect(decisionOutcome({ ...marginShortLine(), action: 'no_action', reason: 'market_closed', runs: [] })).toEqual({ word: 'Kept for the open', tone: 'info' })
  })

  it('goes to a number typed as 5092 or D-5092, and nothing else', () => {
    expect(parseDecisionNumber('5092')).toBe(5092)
    expect(parseDecisionNumber(' D-5092 ')).toBe(5092)
    expect(parseDecisionNumber('d 5092')).toBe(5092)
    expect(parseDecisionNumber('NIFTY')).toBeNull()
    expect(parseDecisionNumber('0')).toBeNull()
    expect(parseDecisionNumber('')).toBeNull()
  })

  it('counts the messages with nothing to do', () => {
    expect(nothingToDoSwitch(154)).toBe('Show the 154 messages with nothing to do')
    expect(nothingToDoSwitch(1)).toBe('Show the 1 message with nothing to do')
    expect(nothingToDoSwitch(0)).toBe('Show the messages with nothing to do')
    expect(nothingToDoSwitch(null)).toBe('Show the messages with nothing to do')
    expect(hiddenNote(1)).toBe('1 message with nothing to do is hidden. The switch above shows them.')
  })
})

describe('the chain (rules C2, C3)', () => {
  it('times a step on the chain’s day to the millisecond, with the weekday on another day', () => {
    expect(stepTime('2026-12-15T03:45:00.006Z', TODAY)).toBe('09:15:00.006')
    expect(stepTime('2026-12-14T10:00:02.104Z', TODAY)).toBe('Mon 15:30:02.104')
  })

  it('a kept message: received, kept for the open', () => {
    const m = step('message') as Extract<ReturnType<typeof step>, { kind: 'message' }>
    expect(messageWords(m)).toEqual({
      title: 'Message received, kept for the open',
      facts: 'EMA Band · NIFTY · Short · 15:25 candle · accepted in 2 ms (secret code, strategy, candle finished, not a repeat) · not traded when it came: kept for the 09:15 open',
    })
  })

  it('a run’s decision, at the open and on a message', () => {
    expect(decidedWords(step('decided') as DecidedStep)).toEqual({
      title: 'Decided at the open',
      text: 'NIFTY EMA Band #1 held Long; the kept message asks Short: Reverse to Short (the side differs)',
    })
    expect(decidedWords(step('decided', marginShortChain().steps) as DecidedStep)).toEqual({
      title: 'Decided',
      text: 'BANKNIFTY EMA Band #1 held nothing; the message asks Long: Enter Long (the side differs) · 3 ms after the message',
    })
  })

  it('your action, its reason said once', () => {
    const decided = step('decided') as DecidedStep
    expect(decidedWords({ ...decided, trigger: 'owner', asked: 'square_off_everything', action: 'square_off', reason: 'by_owner' })).toEqual({
      title: 'Your action: Square off everything',
      text: 'NIFTY EMA Band #1 held Long: Square off (by owner)',
    })
    expect(decidedWords({ ...decided, trigger: 'start_up', asked: 'match', action: 'no_action', reason: 'legs_differ' })).toEqual({
      title: 'The start-up check',
      text: 'NIFTY EMA Band #1 held Long: it could not tell what the run holds (legs differ)',
    })
  })

  it('an order plan: the strike, the expiry and why, the wait for prices', () => {
    const plan = planWords(step('plan') as PlanStep)
    expect(plan.title).toBe('Order plan: strike 24300 in 22 Dec')
    expect(plan.text).toContain('Waited 3.77 s for fresh prices. Expiry 22 Dec: the old expiry ends today, so a new position uses the next one.')
    expect(plan.text).toContain('Spot 24,281.60, ATM 24300; 8 strikes looked at, 8 with a call and a put traded in the last 60 s:')
  })

  it('the margin check: enough, or short with the money missing, worked out without floats', () => {
    expect(marginWords(step('plan') as PlanStep)).toEqual({
      title: 'Margin checked: enough',
      text: '₹52,03,520.00 needed · ₹62,14,955.20 available + ₹51,98,920.00 the legs it closes free',
      tone: 'ok',
    })
    const short = marginWords(step('plan', marginShortChain().steps) as PlanStep)
    expect(short).toEqual({ title: 'Margin short: nothing sent', text: '₹71,40,600.00 needed · ₹62,95,166.75 available · ₹8,45,433.25 missing', tone: 'error' })
    // y2: the broker's calculator gave no figure, so the orders went out without the check
    const refused = 'the broker refused the margin check: Request Failed (e-calculatemargin-0003)'
    const without = { ...(step('plan') as PlanStep), margin_required: null, margin_freed: null, margin_detail: refused }
    expect(marginWords(without)).toEqual({ title: 'Margin not known: sent without it', text: `T${refused.slice(1)}.`, tone: 'warn' })
    expect(marginWords({ ...without, margin_detail: null }), 'a plan that needs no margin').toBeNull()
    // y7: a live figure above what is available, while what the closing legs free is not known
    const freedUnknown = '₹1,15,000.00 needed and ₹42,118.50 available, but what the legs it closes free is not known'
    expect(marginWords({ ...without, margin_required: '115000.00', margin_detail: freedUnknown })).toEqual({
      title: 'Margin not known: sent without it',
      text: `${freedUnknown}.`,
      tone: 'warn',
    })
    expect(missingMargin({ margin_required: '0.30', margin_available: '0.10', margin_freed: '0.10' })).toBe('0.10')
    expect(missingMargin({ margin_required: '100', margin_available: '100', margin_freed: null })).toBeNull()
  })

  it('the strike table shows three strikes either side of the chosen one', () => {
    const plan = step('plan') as PlanStep
    const table = plan.strike_table as Extract<PlanStep['strike_table'], { rows: unknown[] }>
    const near = nearestStrikes(table.rows, table.chosen)
    expect(near.rows.map((r) => r.strike)).toEqual(['24150', '24200', '24250', '24300', '24350', '24400', '24450'])
    expect(near.hidden).toBe(1)
    expect(verdictWords('outside_window')).not.toBe('')
  })

  it('the orders: how many and how they ended, each child, its wait and the quote it used', () => {
    const orders = reverseChain().steps.filter((s) => s.kind === 'orders') as Extract<ReturnType<typeof step>, { kind: 'orders' }>[]
    const [close, open] = [orders[0]!, orders[1]!]
    expect(ordersTitle(close.what_for, close.rows)).toBe('Reverse to Short: close the Long: 4 orders, all filled')
    expect(childOf(close.rows[1]!, close.rows)).toBe('2 of 2')
    expect(waitedWords(open.rows[2]!)).toBe('waited 0.95 s')
    expect(waitedWords(open.rows[0]!)).toBeNull()
    expect(quoteUsed(close.rows[0]!)).toBe('ask at 09:15:04.096')
    expect(quoteUsed(close.rows[2]!)).toBe('bid at 09:15:04.140')
    const waiting: ChainOrder = { ...close.rows[0]!, filled_at: null }
    expect(ordersTitle('Enter Long', [waiting, close.rows[1]!])).toBe('Enter Long: 2 orders, 1 filled, 1 waiting')
  })

  it('a live order: its tag and the broker’s number, its try, its trades, the price it was sent at, and how it ended (brief ALG-9 G1)', () => {
    const base = reverseChain().steps.find((s) => s.kind === 'orders') as Extract<ReturnType<typeof step>, { kind: 'orders' }>
    const live = (over: Partial<NonNullable<ChainOrder['live']>>, row: Partial<ChainOrder> = {}): ChainOrder => ({
      ...base.rows[0]!,
      lots: 1,
      units: 65,
      child: 1,
      ...row,
      live: {
        tag: 'R3-48213',
        order_type: 'limit',
        limit_price: '166.55',
        best_price: '164.90',
        try_number: 1,
        tries_at_most: 3,
        broker_order_id: '2190766863',
        state: 'filled',
        detail: null,
        filled_lots: 1,
        answered_us: 41_000,
        trades: [{ trade_number: '7103', units: 65, price: '164.90', at: '2026-12-15T04:29:01.400Z' }],
        ...over,
      },
    })
    expect(liveOrderWords(live({}))).toEqual({ ref: 'R3-48213 · broker 2190766863', tries: 'try 1 of 3', state: null, trades: 'trade 7103', sent: 'limit 166.55 (best ask 164.90)' })
    expect(liveOrderWords(base.rows[0]!)).toBeNull()
    const market = liveOrderWords(live({ order_type: 'market', limit_price: null, best_price: null, try_number: 3, broker_order_id: null }))!
    expect([market.ref, market.tries, market.sent]).toEqual(['R3-48213', 'try 3 of 3', 'market'])
    const cancelled = live({ state: 'cancelled', filled_lots: 0, trades: [] }, { filled_at: null, cancelled_at: '2026-12-15T04:29:11.402Z' })
    expect(liveOrderWords(cancelled)!.state).toEqual({ text: 'cancelled 09:59:11.402', tone: 'muted', sub: 'not filled by its check' })
    const rejected = live({ state: 'rejected', detail: 'RMS: Margin Exceeds', trades: [] }, { filled_at: null, cancelled_at: '2026-12-15T04:29:01.090Z' })
    expect(liveOrderWords(rejected)!.state).toEqual({ text: 'rejected 09:59:01.090', tone: 'error', sub: 'RMS: Margin Exceeds' })
    expect(liveOrderWords(live({ state: 'part_filled', filled_lots: 1 }, { lots: 2, filled_at: null }))!.state).toMatchObject({ text: '1 of 2 lots filled', tone: 'warn' })
    expect(ordersTitle('Enter Long', [live({}), rejected])).toBe('Enter Long: 2 orders, 1 filled, 1 rejected')
    expect(ordersTitle('Enter Long', [cancelled, live({})])).toBe('Enter Long: 2 orders, 1 filled, 1 cancelled')
    const adjustment: ChainOrder = { ...base.rows[0]!, order_id: null, sent_at: null, adjustment: true }
    expect(ordersTitle('Check positions: record brought to the broker’s position', [adjustment])).toBe('Check positions: record brought to the broker’s position')
  })

  it('a run’s change: its state, or its status with the alert sent', () => {
    expect(changedWords(step('changed') as ChangedStep)).toEqual({ title: 'Reversing to Short → Short', text: 'both legs filled' })
    expect(changedWords(step('changed', marginShortChain().steps) as ChangedStep)).toEqual({
      title: 'Following → Paused (margin short) · alert sent',
      text: 'Paused: margin short · holds nothing',
    })
    expect(statusWords('stopped:max_loss')).toBe('Stopped (max loss)')
    expect(statusWords('following')).toBe('Following')
  })

  it('a trace id in short', () => {
    expect(shortTrace('5c1e93fa-0d2b-4c6e-9a51-7f30b2c4d8e1')).toBe('5c1e93fa…')
  })
})

describe('the App log (rules D1 to D3)', () => {
  it('a line’s level in words, a cut line marked', () => {
    expect(lineLevel({ level: 'WARN', unreadable: false })).toEqual({ word: 'Warning', tone: 'warn' })
    expect(lineLevel({ level: 'ERROR', unreadable: false }).tone).toBe('bad')
    expect(lineLevel({ level: null, unreadable: true }).word).not.toBe('')
  })

  it('shows a field’s text without quotes and a line’s own fields on one line', () => {
    expect(fieldValue('"no_action"')).toBe('no_action')
    expect(fieldValue('5252')).toBe('5252')
    expect(otherFields(logLine())).toBe('action no_action · reason same_side')
  })

  it('the pager counts the lines, with what was searched', () => {
    expect(logPagerWords(1, 100, 1486, '', true)).toBe('1–100 of 1,486 lines · Older')
    expect(logPagerWords(1, 24, 24, '5092', false)).toBe('1–24 of 24 lines with 5092')
    expect(logPagerWords(101, 100, null, '', true)).toBe('101–200 lines · Older')
    expect(logPagerWords(1, 1, null, 'signals', true)).toBe('1 line with signals · Older')
    expect(logPagerWords(1, 1, 1, '', false)).toBe('1 of 1 line')
    expect(logPagerWords(1, 0, 0, '', false)).toBe('0 of 0 lines')
  })

  it('the Warnings and errors note', () => {
    expect(warningsNote(2, 0, true)).toBe('2 warnings and no errors today. Each warning that needs you also raised an alert (Alerts tab).')
    expect(warningsNote(0, 0, false)).toBe('No warnings and no errors.')
  })
})

describe('the Audit log (rule E1)', () => {
  it('names who wrote an entry', () => {
    expect(whoWord('operator')).toBe('You')
    expect(whoWord('system')).toBe(brand.product)
    expect(whoWord('tradingview')).toBe('TradingView')
  })

  it('shows its details as written, a change as before → after', () => {
    expect(auditDetails({ action: 'no_action', reason: 'same_side' })).toEqual([
      { name: 'action', value: 'no_action' },
      { name: 'reason', value: 'same_side' },
    ])
    expect(auditDetails({ address: { before: null, after: 'alerts.yourdomain.example:443' } })).toEqual([{ name: 'address', value: 'none → alerts.yourdomain.example:443' }])
    expect(auditDetails({ lots: 50 })).toEqual([{ name: 'lots', value: '50' }])
    expect(auditDetails(null)).toEqual([])
  })

  it('times an entry to the millisecond, with its date over all days', () => {
    expect(auditTime('2026-12-15T05:54:01.205Z', false)).toBe('11:24:01.205')
    expect(auditTime('2026-12-15T03:22:14.310Z', true)).toBe('15 Dec 08:52:14.310')
  })
})
