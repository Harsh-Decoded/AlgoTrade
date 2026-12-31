import { describe, expect, it } from 'vitest'
import type { AccountView, Light } from '@/lib/engine/types'
import {
  accountBanner,
  algoWords,
  cancelledWords,
  historyBadge,
  loginBadge,
  loginHow,
  nextLoginWords,
  pageServer,
  pickClientWords,
  rowAction,
  segmentsText,
  sessionDayWords,
  sessionLine,
  sessionWords,
  stageWords,
} from './accountWords'

const TODAY = '2026-12-15'

function account(state: AccountView['state'], extra: Partial<AccountView> = {}): AccountView {
  return {
    account_id: '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e',
    name: 'CLIENT-04',
    provider: 'xts',
    server: 'https://xts.examplebroker.in',
    api_version: 'interactive_1.0.1',
    login_method: 'broker_page',
    log_in_by_itself: true,
    return_url: 'https://broker-login.invalid/return',
    client_code: 'DEMO412',
    key_kind: 'investor',
    state,
    logged_in_at: null,
    logged_in_by_app: false,
    app_login: null,
    last_login_day: '2026-12-14',
    segments: [],
    cannot_trade: [],
    check_failed: null,
    algo: { choice: 'not_set' },
    created_at: '2026-12-14T10:49:24Z',
    unlinked_at: null,
    ...extra,
  }
}

const amber: Light = { level: 'warn', text: '', code: 'login_needed' }
const red: Light = { level: 'error', text: '', code: 'no_session_market_open' }

describe('the accounts table (approved preview)', () => {
  it('b5 shows a login made today with its time and the session for today', () => {
    // 08:52:14 IST on Tue 15 Dec
    const a = account({ state: 'logged_in' }, { logged_in_at: '2026-12-15T03:22:14Z' })
    expect(loginBadge(a, TODAY, false)).toEqual({ tone: 'success', word: 'Logged in', note: 'today 08:52:14' })
    expect(sessionWords(a, TODAY)).toBe('for today, Tue 15 Dec')
    expect(rowAction(a)).toBe('open')
  })

  it('b5 says a session from an earlier day is for that day', () => {
    const a = account({ state: 'logged_in' }, { logged_in_at: '2026-12-11T10:50:03Z' })
    expect(loginBadge(a, '2026-12-12', false).note).toBe('Fri 11 Dec 16:20:03')
    expect(sessionWords(a, '2026-12-12')).toBe('for Fri 11 Dec')
  })

  it('b5 asks for today’s login and names the session that ended', () => {
    const a = account({ state: 'log_in_needed' })
    expect(loginBadge(a, TODAY, false)).toEqual({ tone: 'warning', word: 'Log in needed', note: 'for Tue 15 Dec' })
    expect(sessionWords(a, TODAY)).toBe('Mon 14 Dec’s session has ended')
    expect(rowAction(a)).toBe('log_in')
  })

  it('b6 shows a session the broker ended, with the time', () => {
    const a = account({ state: 'ended', at: '2026-12-15T05:32:10Z', reason: 'the broker refused the session token: “Invalid Token” (e-session-0007)' })
    expect(loginBadge(a, TODAY, false)).toEqual({ tone: 'destructive', word: 'Session ended', note: 'at 11:02:10' })
    expect(sessionWords(a, TODAY)).toBe('The broker ended it at 11:02:10 IST')
    expect(rowAction(a)).toBe('log_in')
  })

  it('a9 keeps an unlinked account listed with "Link again"', () => {
    const a = account({ state: 'unlinked' }, { unlinked_at: '2026-12-15T06:00:00Z' })
    expect(loginBadge(a, TODAY, false)).toEqual({ tone: 'neutral', word: 'Unlinked', note: 'since Tue 15 Dec' })
    expect(sessionWords(a, TODAY)).toBe('—')
    expect(rowAction(a)).toBe('link_again')
  })

  it('needs the keys typed again when the key store holds none', () => {
    const a = account({ state: 'keys_unavailable', problem: 'the key store holds no key for this account' })
    expect(loginBadge(a, TODAY, false).word).toBe('Keys unavailable')
    expect(sessionWords(a, TODAY)).toBe('The key store holds no key for this account. Type the key and secret again in Edit.')
    expect(rowAction(a)).toBe('edit')
  })

  it('needs no login on a day without trading', () => {
    const a = account({ state: 'no_login_needed', next_trading_day: '2026-12-21' })
    expect(loginBadge(a, '2026-12-19', false)).toEqual({ tone: 'neutral', word: 'No login needed', note: 'next login Mon 21 Dec' })
    expect(rowAction(a)).toBeNull()
  })
})

describe('the banners over the list', () => {
  it('b5 asks for the login before the open in amber, and in red once the market is open', () => {
    const a = account({ state: 'log_in_needed' })
    expect(accountBanner(a, amber, TODAY)).toMatchObject({ tone: 'warning', title: 'CLIENT-04 needs today’s login: the broker ends every API session before the next trading day.' })
    expect(accountBanner(a, red, TODAY)).toMatchObject({ tone: 'destructive', title: 'CLIENT-04 is not logged in and the market is open.' })
  })

  it('b6 says when the broker ended the session and why it can happen', () => {
    const a = account({ state: 'ended', at: '2026-12-15T05:32:10Z', reason: 'the broker refused the session token' })
    const banner = accountBanner(a, red, TODAY)
    expect(banner?.title).toBe('The broker ended CLIENT-04’s session at 11:02:10 IST.')
    expect(banner?.text).toContain('The broker refused the session token. It can happen at the broker’s daily end of sessions')
  })

  it('shows nothing for an account that is logged in', () => {
    expect(accountBanner(account({ state: 'logged_in' }), amber, TODAY)).toBeNull()
  })

  it('w1 says how the account logs in: with its key and secret, or on the broker’s page with the password and TOTP', () => {
    const keys = account({ state: 'log_in_needed' }, { login_method: 'key_and_secret' })
    expect(accountBanner(keys, red, TODAY)?.text).toBe('Nothing can trade on CLIENT-04 until you log in with its key and secret.')
    expect(accountBanner(keys, amber, TODAY)?.text).toBe(
      'The market opens at 09:15 IST. Nothing can trade on CLIENT-04 until you log in with its key and secret. Reminders at 08:45 and 09:05; at 09:15 the Broker light turns red.',
    )
    expect(accountBanner(account({ state: 'log_in_needed' }), red, TODAY)?.text).toBe('Nothing can trade on CLIENT-04 until you log in on the broker’s page with your password and TOTP.')
    expect(loginHow('key_and_secret', false)).toBe('with its key and secret')
    expect(loginHow('broker_page', false)).toBe('with your password and TOTP')
  })
})

describe('the login dialogs', () => {
  it('b7 names the server the login window’s title should show', () => {
    expect(pageServer('xts.examplebroker.in/interactive/thirdparty')).toBe('xts.examplebroker.in')
  })

  it('w4 w5 a login with the key and secret: no page, the broker’s server asked for the session', () => {
    expect(stageWords({ stage: 'logging_in', server: 'xts.examplebroker.in' }, 'TestApp')).toEqual({
      title: 'Logging in with the key and secret',
      text: 'TestApp is asking your broker’s server, xts.examplebroker.in, for today’s API session. No login page, nothing to type at the broker.',
    })
  })

  it('w10 the dealer key’s client choice fits a key with one client', () => {
    expect(pickClientWords('CLIENT-01')).toBe('The login worked with a dealer key. Pick the client CLIENT-01 trades for: every read, and every live order, names it.')
  })

  it('b2 tells what happens while the broker’s page waits and after it returns', () => {
    expect(stageWords({ stage: 'waiting' }, 'TestApp').title).toBe('Waiting for your login on the broker’s page')
    expect(stageWords({ stage: 'waiting' }, 'TestApp').text).toContain('TestApp takes the access token')
    expect(stageWords({ stage: 'finishing' }, 'TestApp').title).toBe('Finishing the login')
  })

  it('says why a login was cancelled', () => {
    expect(cancelledWords('window_closed')).toBe('The login window was closed before the broker returned. Nothing was kept. Press Log in to try again.')
    expect(cancelledWords('timed_out')).toContain('within 10 minutes')
  })

  it('c7 lists the traded F&O segments first', () => {
    expect(segmentsText(['NSE cash', 'NSE F&O', 'BSE cash', 'BSE F&O'])).toBe('NSE F&O, BSE F&O, NSE cash, BSE cash')
    expect(segmentsText([])).toBe('none given by the broker')
  })

  it('b5 tells for which day the session counts and when the next login is due', () => {
    expect(sessionDayWords('2026-12-14', '2026-12-14')).toBe('for today, Mon 14 Dec; the broker ends it before the next trading day')
    expect(nextLoginWords('2026-12-15')).toBe('Tue 15 Dec before 09:15 IST, by you; reminders at 08:45 and 09:05')
  })
})

describe('the account history and the session log', () => {
  it('names each audit event as the preview does', () => {
    expect(historyBadge('broker.logged_in')).toEqual({ tone: 'success', word: 'Logged in' })
    expect(historyBadge('client_account.keys_saved')).toEqual({ tone: 'neutral', word: 'Key and secret saved' })
    expect(historyBadge('client_account.added')).toEqual({ tone: 'neutral', word: 'Account added' })
  })

  it('writes the status bar’s line for each session log event, with a tone when it needs attention', () => {
    const line = (event: string, detail = '') => sessionLine({ event, detail, account_name: 'CLIENT-04' })
    expect(line('broker_login.page_opened', 'the broker’s page, for CLIENT-04')).toEqual({ text: 'Login window opened for CLIENT-04' })
    expect(line('broker_login.dealer_key')).toEqual({ text: 'CLIENT-04: dealer key, pick the client' })
    expect(line('broker_login.finished', 'client DEMO412, investor key; session for today')).toEqual({ text: 'CLIENT-04 logged in' })
    expect(line('broker_login.failed', 'the broker refused the session login: “Invalid appKey or secretKey” (e-session-0001)')).toEqual({
      text: 'CLIENT-04 login refused by the broker',
      tone: 'bad',
    })
    expect(line('broker_login.failed', 'session login: the server did not answer within 15 s').tone).toBe('bad')
    expect(line('broker_login.cancelled', 'the login window was closed before the broker returned')).toEqual({ text: 'CLIENT-04 login cancelled', tone: 'warn' })
    expect(line('broker_login.reminder', 'log in to CLIENT-04 before 09:15')).toEqual({ text: 'Log in to CLIENT-04 before 09:15', tone: 'warn' })
    expect(line('broker_login.reminder', 'CLIENT-04 is not logged in and the market is open').tone).toBe('bad')
    expect(line('broker_session.ended', 'the broker refused the session token')).toEqual({ text: 'The broker ended CLIENT-04’s session', tone: 'bad' })
    expect(line('broker_session.logged_out', 'the account was unlinked')).toEqual({ text: 'CLIENT-04 unlinked' })
    expect(line('broker_session.logged_out', 'you logged out')).toEqual({ text: 'CLIENT-04 logged out' })
    // part 6b: a failed refresh and the day's last margin (rules C2 and C6)
    expect(line('broker.read_failed', 'no answer within 10 s; next try 11:24:55')).toEqual({ text: 'CLIENT-04 refresh failed, next try 11:24:55', tone: 'warn' })
    expect(line('broker_session.margin_read', 'last read of the day: ₹6,12,430.25 available')).toEqual({
      text: 'CLIENT-04 margin, last read of the day: ₹6,12,430.25 available',
    })
  })
})

describe('live trading details (brief ALG-9 D1)', () => {
  it('says what an account’s live orders carry for the broker’s algo ID, and names the history entry', () => {
    expect(algoWords({ choice: 'set', id: '21001', category: '211' })).toEqual({ words: 'algo ID 21001 · category 211, sent on every live order', set: true })
    expect(algoWords({ choice: 'set', id: '21001', category: null })).toEqual({ words: 'algo ID 21001, sent on every live order', set: true })
    expect(algoWords({ choice: 'not_needed' })).toEqual({ words: 'no algo ID: your broker needs none for these orders', set: true })
    expect(algoWords({ choice: 'not_set' }).set).toBe(false)
    expect(historyBadge('client_account.algo_changed')).toEqual({ tone: 'neutral', word: 'Live trading details set' })
  })
})
