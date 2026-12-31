// The account at the broker in words (brief ALG-6 part 6b, rules C1-C6, approved preview of Interactive API): amounts,
// contracts, quantities and lots, order types and statuses, the session card, the banners, the session log, the
// Dashboard's Interactive API signal and the status bar's line. Sample values only.
import { describe, expect, it } from 'vitest'
import type { AccountView, BrokerReadEvent, Light } from '@/lib/engine/types'
import { accountView, accountsStatus, brokerView, marginView, niftyOption } from '@/test/rows'
import {
  brokerReadLine,
  contractName,
  instrumentWords,
  interactiveBanner,
  interactiveSignal,
  lastCheckWords,
  lastMarginWords,
  logBadge,
  logTime,
  orderStatusBadge,
  orderTypeWords,
  quantityWords,
  rupees,
  sessionStatus,
  sessionText,
  signedAmount,
} from './brokerWords'

const TODAY = '2026-12-15'
const ok: Light = { level: 'ok', text: 'Broker: CLIENT-04 logged in today at 08:52:14 IST', code: 'logged_in' }
const warn: Light = { level: 'warn', text: 'Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST', code: 'log_in_needed' }
const red: Light = { level: 'error', text: 'Broker: CLIENT-04 has no session and the market is open', code: 'market_open' }
const needs = (extra: Partial<AccountView> = {}) => accountView({ state: { state: 'log_in_needed' }, logged_in_at: null, last_login_day: '2026-12-14', segments: [], ...extra })
const ended = accountView({ state: { state: 'ended', at: '2026-12-15T05:32:07Z', reason: 'the broker refused the session token' }, logged_in_at: null, segments: [] })

describe('amounts', () => {
  it('c2 available margin in rupees with Indian grouping: cash + collateral − used = ₹5,74,999.50', () => {
    expect(rupees('574999.50')).toBe('₹5,74,999.50')
    expect(rupees('612430.25')).toBe('₹6,12,430.25')
    expect(rupees('-1250')).toBe('−₹1,250.00')
    expect(rupees(null)).toBe('—')
  })

  it('a signed MTM carries its sign in the text, not only in colour (standard 17.7)', () => {
    expect(signedAmount('848.25')).toEqual({ text: '+848.25', direction: 'up' })
    expect(signedAmount('-429')).toEqual({ text: '−429.00', direction: 'down' })
    expect(signedAmount('0')).toEqual({ text: '0.00', direction: null })
    expect(signedAmount(null)).toEqual({ text: '—', direction: null })
  })
})

describe('orders and positions (rule C3)', () => {
  it('names a contract from the day’s list as traders write it', () => {
    expect(contractName(niftyOption('24300.00', 'PE'))).toBe('NIFTY 22 Dec 2026 24300 PE')
    expect(instrumentWords({ contract: null, symbol: 'NIFTY26DEC24300CE', segment: 'NSEFO', instrument_id: 35021 })).toEqual({ name: 'NIFTY26DEC24300CE', known: true })
    expect(instrumentWords({ contract: null, segment: 'NSEFO', instrument_id: 35021 })).toEqual({ name: 'NSEFO 35021', known: false })
  })

  it('shows units with lots together (addendum F.5), signed for net positions', () => {
    expect(quantityWords(65, 65)).toEqual({ units: '65', lots: '1 lot' })
    expect(quantityWords(130, 65)).toEqual({ units: '130', lots: '2 lots' })
    expect(quantityWords(-65, 65, true)).toEqual({ units: '−65', lots: '1 lot' })
    expect(quantityWords(65, 65, true)).toEqual({ units: '+65', lots: '1 lot' })
    expect(quantityWords(5005, 65)).toEqual({ units: '5,005', lots: '77 lots' })
    expect(quantityWords(100, 65)).toEqual({ units: '100', lots: null })
    expect(quantityWords(0, 65, true)).toEqual({ units: '0', lots: null })
    expect(quantityWords(25, undefined)).toEqual({ units: '25', lots: null })
  })

  it('words the broker’s order types with their prices', () => {
    expect(orderTypeWords({ order_type: 'Market', price: null, stop_price: null })).toBe('Market')
    expect(orderTypeWords({ order_type: 'Limit', price: '118.00', stop_price: null })).toBe('Limit 118.00')
    expect(orderTypeWords({ order_type: 'StopLimit', price: '118', stop_price: '117.5' })).toBe('Stop limit 118.00, trigger 117.50')
    expect(orderTypeWords({ order_type: 'StopMarket', price: null, stop_price: '117.5' })).toBe('Stop market, trigger 117.50')
  })

  it('gives each order status its tone: filled green, cancelled grey, rejected red, still working amber', () => {
    expect(orderStatusBadge('Filled')).toEqual({ tone: 'success', word: 'Filled' })
    expect(orderStatusBadge('Cancelled')).toEqual({ tone: 'neutral', word: 'Cancelled' })
    expect(orderStatusBadge('Rejected')).toEqual({ tone: 'destructive', word: 'Rejected' })
    expect(orderStatusBadge('PartiallyFilled')).toEqual({ tone: 'warning', word: 'Partially filled' })
    expect(orderStatusBadge('PendingNew')).toEqual({ tone: 'warning', word: 'Pending new' })
    expect(orderStatusBadge('New')).toEqual({ tone: 'warning', word: 'New' })
  })
})

describe('the session and margin cards (rules C1, C2, B6)', () => {
  it('says how the session stands', () => {
    expect(sessionStatus(accountView(), TODAY, false)).toEqual({ tone: 'success', word: 'Logged in', note: 'today at 08:52:14' })
    expect(sessionStatus(needs(), TODAY, false)).toEqual({ tone: 'warning', word: 'Log in needed', note: 'for Tue 15 Dec' })
    expect(sessionStatus(ended, TODAY, false)).toEqual({ tone: 'destructive', word: 'Ended by the broker', note: 'at 11:02:07' })
    expect(sessionText(accountView())).toBe('for today only; the broker ends it before the next trading day')
    expect(sessionText(needs())).toBe('Mon 14 Dec’s session has ended')
    expect(sessionText(ended)).toBe('none')
  })

  it('says when the session was last checked and how it went', () => {
    expect(lastCheckWords({ at: '2026-12-15T05:54:14Z', result: 'valid' })).toEqual({ time: '11:24:14', words: 'IST, every minute in market hours' })
    expect(lastCheckWords({ at: '2026-12-15T03:15:00Z', result: 'no_session' })).toEqual({ time: '08:45:00', words: 'IST: no valid session' })
    expect(lastCheckWords({ at: '2026-12-15T05:32:07Z', result: 'ended', reason: 'x' })).toEqual({ time: '11:02:07', words: 'IST: the broker refused the session', tone: 'bad' })
    expect(lastCheckWords({ at: '2026-12-15T05:54:14Z', result: 'failed', reason: 'no answer within 10 s' }).tone).toBe('warn')
    expect(lastCheckWords(null)).toEqual({ time: null, words: 'not yet' })
  })

  it('c2 shows the last margin while logged out, saying no check uses it', () => {
    expect(lastMarginWords(marginView({ read_at: '2026-12-14T10:14:58Z', available: '612430.25' }), TODAY)).toBe(
      'Last read Mon 14 Dec, 15:44:58 IST: ₹6,12,430.25 available. That value is not used for any check.',
    )
    expect(lastMarginWords(marginView({ read_at: '2026-12-15T05:31:55Z' }), TODAY)).toBe('Last read 11:01:55 IST: ₹5,74,999.50 available. That value is not used for any check.')
    expect(lastMarginWords(null, TODAY)).toBe('No margin has been read for this account yet.')
  })
})

describe('the banners', () => {
  it('b5 before the open, an account without today’s login: amber, with the reminder times', () => {
    expect(interactiveBanner(needs(), undefined, warn, TODAY)).toEqual({
      tone: 'warning',
      title: 'Log in needed for today: the broker ends every API session before the next trading day.',
      text: 'The market opens at 09:15 IST. Nothing can trade on CLIENT-04 until you log in with your password and TOTP. Reminders at 08:45 and 09:05; at 09:15 the Broker light turns red.',
      action: 'log_in',
    })
    expect(interactiveBanner(needs(), undefined, red, TODAY)?.tone).toBe('destructive')
  })

  it('b6 a session the broker ended: red with the market open, and the likely causes', () => {
    const banner = interactiveBanner(ended, undefined, red, TODAY)
    expect(banner?.title).toBe('The broker ended CLIENT-04’s session at 11:02:07 IST.')
    expect(banner?.text).toBe(
      'Possible causes: this key logged in somewhere else (one session per key), or a logout elsewhere. The market is open and nothing can trade on CLIENT-04 until you log in again with your password and TOTP.',
    )
    expect(interactiveBanner(ended, undefined, warn, TODAY)?.text).toContain('Nothing can trade on CLIENT-04 until you log in again')
  })

  it('w1 an account that logs in with its key and secret: no password or TOTP in the banner', () => {
    expect(interactiveBanner(needs({ login_method: 'key_and_secret' }), undefined, red, TODAY)?.text).toBe('Nothing can trade on CLIENT-04 until you log in with its key and secret.')
    expect(interactiveBanner({ ...ended, login_method: 'key_and_secret' }, undefined, red, TODAY)?.text).toBe(
      'Possible causes: this key logged in somewhere else (one session per key), or a logout elsewhere. The market is open and nothing can trade on CLIENT-04 until you log in again with its key and secret.',
    )
  })

  it('c2 a failed refresh while the session holds keeps the old values, says from when, and when it tries again', () => {
    const view = brokerView({
      refresh_failed: { at: '2026-12-15T05:54:40Z', reason: 'the broker did not answer within 10 s', next_try_at: '2026-12-15T05:54:55Z', kinds: ['margin', 'orders', 'positions'] },
    })
    expect(interactiveBanner(accountView(), view, ok, TODAY)).toEqual({
      tone: 'warning',
      title: 'Could not refresh at 11:24:40 IST: the broker did not answer within 10 s.',
      text: 'Showing the margin from 11:24:25 and the orders and positions from 11:24:30. Next try at 11:24:55. The session itself is still valid (last check 11:24:14).',
      action: 'try_now',
    })
    expect(interactiveBanner(accountView(), brokerView(), ok, TODAY)).toBeNull()
  })
})

describe('the session log (rule C6)', () => {
  it('gives each line a badge in words', () => {
    expect(logBadge('broker_login.finished', '')).toEqual({ tone: 'success', word: 'Logged in' })
    expect(logBadge('broker_login.page_opened', '')).toEqual({ tone: 'neutral', word: 'Login window opened' })
    expect(logBadge('broker_login.reminder', 'log in to CLIENT-04 before 09:15')).toEqual({ tone: 'warning', word: 'Reminder' })
    expect(logBadge('broker_session.expired', 'Mon 14 Dec’s session is no longer valid')).toEqual({ tone: 'neutral', word: 'Session check' })
    expect(logBadge('broker.read_failed', '')).toEqual({ tone: 'warning', word: 'Refresh failed' })
    expect(logBadge('broker_session.ended', '')).toEqual({ tone: 'destructive', word: 'Session ended' })
    expect(logBadge('broker_session.margin_read', '')).toEqual({ tone: 'neutral', word: 'Margin read' })
  })

  it('shows today’s times alone, the week’s with the weekday, older ones with the date', () => {
    expect(logTime('2026-12-15T03:22:14Z', TODAY)).toBe('08:52:14')
    expect(logTime('2026-12-14T10:14:58Z', TODAY)).toBe('Mon 15:44:58')
    expect(logTime('2026-12-01T10:14:58Z', TODAY)).toBe('1 Dec 15:44:58')
  })
})

describe('the Dashboard signal and the status bar line', () => {
  it('words the Interactive API signal from the client accounts', () => {
    expect(interactiveSignal(undefined, TODAY).word).toBe('Starting')
    expect(interactiveSignal(accountsStatus({ accounts: [] }), TODAY)).toEqual({ tone: 'neutral', word: 'Not set up', detail: 'Add a client account in Connections' })
    expect(interactiveSignal(accountsStatus(), TODAY)).toEqual({ tone: 'success', word: 'Logged in · 1 account', detail: 'CLIENT-04: logged in at 08:52:14 IST' })
    expect(interactiveSignal(accountsStatus({ accounts: [needs()], light: warn }), TODAY)).toEqual({
      tone: 'warning',
      word: 'Log in needed · CLIENT-04',
      detail: 'CLIENT-04: log in before 09:15 IST',
    })
    expect(interactiveSignal(accountsStatus({ accounts: [needs()], light: red }), TODAY)).toEqual({
      tone: 'destructive',
      word: 'No session · CLIENT-04',
      detail: 'CLIENT-04: nothing can trade until you log in',
    })
  })

  it('puts a margin read, or a failed refresh with its next try, in the status bar', () => {
    const read: BrokerReadEvent = {
      kind: 'broker_read',
      account_id: 'a',
      account_name: 'CLIENT-04',
      read: 'margin',
      at: '2026-12-15T05:54:25Z',
      margin_available: '574999.50',
      failed: null,
      next_try_at: null,
    }
    expect(brokerReadLine(read)).toEqual({ text: 'CLIENT-04 margin read, ₹5,74,999.50 available' })
    expect(brokerReadLine({ ...read, read: 'orders', margin_available: null, failed: 'the broker did not answer within 10 s', next_try_at: '2026-12-15T05:54:55Z' })).toEqual({
      text: 'CLIENT-04 refresh failed, next try 11:24:55',
      tone: 'warn',
    })
  })
})
