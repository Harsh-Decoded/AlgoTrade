// The accounts the app logs in by itself, in words (brief ALG-25 rules J1-J11): every moment of the approved preview
// (docs/design/screens/client-accounts v4), on Client accounts, Interactive API and the Dashboard. Made-up account,
// Fri 1 Jan 2027.
import { describe, expect, it } from 'vitest'
import type { AccountState, AccountView, AppLoginState, Light } from '@/lib/engine/types'
import { accountView, accountsStatus } from '@/test/rows'
import { runCard } from '@/test/runs'
import { accountBanner, canLogOut, isAppLoginAhead, loginBadge, nextLogin, sessionLine, sessionWords } from './accountWords'
import { interactiveBanner, interactiveSignal, logBadge, sessionStatus, sessionText } from './brokerWords'
import { loginsNeeded } from './dashboardWords'

const TODAY = '2027-01-01'
const MONDAY = '2027-01-04'
/** A time today, IST. */
const ist = (time: string) => `${TODAY}T${time}+05:30`
const NEXT_AT = `${MONDAY}T02:55:00Z`

const amber: Light = { level: 'warn', text: '', code: 'login_needed' }
const red: Light = { level: 'error', text: '', code: 'no_session_market_open' }
const green: Light = { level: 'ok', text: '', code: 'logged_in' }

/** CLIENT-01 without a session unless `state` says so. */
function client(app: AppLoginState, state: AccountState = { state: 'log_in_needed' }, extra: Partial<AccountView> = {}): AccountView {
  return accountView({
    name: 'CLIENT-01',
    client_code: 'DEMO101',
    key_kind: 'dealer',
    login_method: 'key_and_secret',
    state,
    logged_in_at: null,
    last_login_day: '2026-12-31',
    segments: [],
    app_login: { next_at: NEXT_AT, ...app },
    ...extra,
  })
}
const loggedIn = (at: string) => client({ state: 'scheduled' }, { state: 'logged_in' }, { logged_in_at: ist(at), logged_in_by_app: true, last_login_day: TODAY })
const endedAt = (at: string): AccountState => ({ state: 'ended', at: ist(at), reason: 'the broker refused the session token: “Invalid Token”' })
const early = client({ state: 'scheduled' }, undefined, { app_login: { next_at: ist('08:25:00'), state: 'scheduled' } })
const noAnswer = (next: string | null): AppLoginState => ({ state: 'trying', under_way: next === null, cause: 'The broker does not answer', next_try_at: next && ist(next) })
const refused = client({
  state: 'refused',
  at: ist('08:25:02'),
  refusal: { by_broker: true, reason: 'Invalid App Key or Secret Key', advice: 'Check the key and secret', in_edit: true },
})
const stopped = client({ state: 'stopped', at: ist('11:29:58') }, endedAt('11:29:58'))
const loggedOut = client({ state: 'logged_out', at: ist('12:05:10') }, undefined, { last_login_day: TODAY })

/** What the three pages say about the account under the light. */
function pages(account: AccountView, light: Light) {
  const status = accountsStatus({ accounts: [account], light, next_trading_day: MONDAY })
  const runs = [runCard({ run_id: 'r1', account_id: account.account_id }), runCard({ run_id: 'r2', account_id: account.account_id })]
  const open = light.level === 'error'
  return {
    login: loginBadge(account, TODAY, open),
    session: sessionWords(account, TODAY),
    banner: accountBanner(account, light, TODAY),
    status: sessionStatus(account, TODAY, open),
    line: sessionText(account),
    next: nextLogin(account, MONDAY, TODAY),
    signal: interactiveSignal(status, TODAY).word,
    dashboard: loginsNeeded([account], runs).map((l) => `${l.title}. ${l.body}`),
  }
}

describe('an account the app logs in by itself, moment by moment (approved preview)', () => {
  it('j10 logged in at 08:25: by whom, and when the app logs in next', () => {
    expect(pages(loggedIn('08:25:03'), green)).toEqual({
      login: { tone: 'success', word: 'Logged in', note: 'today 08:25:03, by AlgoTrade' },
      session: 'for today, Fri 1 Jan',
      banner: null,
      status: { tone: 'success', word: 'Logged in', note: 'today at 08:25:03, by AlgoTrade' },
      line: 'for today only; the broker ends it before the next trading day',
      next: 'Mon 4 Jan at 08:25 IST, by AlgoTrade',
      signal: 'Logged in · 1 account',
      dashboard: [],
    })
  })

  it('j2 before 08:25: when the app logs in, and no banner asks you to', () => {
    expect(pages(early, amber)).toEqual({
      login: { tone: 'neutral', word: 'Logs in at 08:25' },
      session: 'Thu 31 Dec’s session has ended',
      banner: null,
      status: { tone: 'neutral', word: 'Logs in at 08:25' },
      line: 'Thu 31 Dec’s session has ended',
      next: 'today at 08:25 IST, by AlgoTrade',
      signal: 'Logs in at 08:25',
      dashboard: [],
    })
  })

  it('j5 no answer at 08:26: amber, why and when the next try is', () => {
    expect(pages(client(noAnswer('08:26:15')), amber)).toEqual({
      login: { tone: 'warning', word: 'Trying to log in', note: 'next try 08:26:15' },
      session: 'Thu 31 Dec’s session has ended',
      banner: {
        tone: 'warning',
        title: 'CLIENT-01 is not logged in yet: the broker does not answer.',
        text: 'AlgoTrade tries again at 08:26:15, then every 30 seconds at most. Nothing can trade on CLIENT-01 until a login works.',
      },
      status: { tone: 'warning', word: 'Trying to log in', note: 'next try 08:26:15' },
      line: 'Thu 31 Dec’s session has ended',
      next: 'as soon as the broker answers',
      signal: 'Trying to log in · CLIENT-01',
      dashboard: ['CLIENT-01 needs today’s login. Its 2 runs send no order until then.'],
    })
  })

  it('j3 j5 the session ended at 11:20 and the broker does not answer: red', () => {
    expect(pages(client(noAnswer('11:21:15'), endedAt('11:20:58')), red)).toEqual({
      login: { tone: 'destructive', word: 'Trying to log in', note: 'next try 11:21:15' },
      session: 'The broker ended it at 11:20:58 IST',
      banner: {
        tone: 'destructive',
        title: 'CLIENT-01 is not logged in and the market is open: the broker does not answer.',
        text: 'AlgoTrade tries again at 11:21:15, then every 30 seconds at most. Nothing can trade on CLIENT-01 until a login works.',
      },
      status: { tone: 'destructive', word: 'Trying to log in', note: 'next try 11:21:15' },
      line: 'none',
      next: 'as soon as the broker answers',
      signal: 'No session · CLIENT-01',
      dashboard: ['CLIENT-01 needs today’s login. Its 2 runs send no order until then.'],
    })
  })

  it('j6 refused: the broker’s words, what to check and when the app tries again', () => {
    expect(pages(refused, amber)).toEqual({
      login: { tone: 'destructive', word: 'Login refused', note: 'today 08:25:02' },
      session: 'Thu 31 Dec’s session has ended',
      banner: {
        tone: 'destructive',
        title: 'The broker refused CLIENT-01’s login at 08:25:02 IST: “Invalid App Key or Secret Key”.',
        text: 'Check the key and secret with Edit, or press Log in. AlgoTrade tries again only when you open it again, or on Mon 4 Jan at 08:25 IST. Nothing can trade on CLIENT-01 until a login works.',
      },
      status: { tone: 'destructive', word: 'Login refused', note: 'today at 08:25:02' },
      line: 'Thu 31 Dec’s session has ended',
      next: 'Mon 4 Jan at 08:25 IST, by AlgoTrade',
      signal: 'Log in needed · CLIENT-01',
      dashboard: ['CLIENT-01 needs today’s login. Its 2 runs send no order until then.'],
    })
  })

  it('j4 three endings in 10 minutes: the app has stopped, and why', () => {
    expect(pages(stopped, red)).toEqual({
      login: { tone: 'destructive', word: 'Session ended', note: 'at 11:29:58' },
      session: 'The broker ended it at 11:29:58 IST',
      banner: {
        tone: 'destructive',
        title: 'The broker ended CLIENT-01’s session 3 times in 10 minutes, last at 11:29:58 IST.',
        text: 'Probably another program or PC uses this key; only one session is allowed per key. AlgoTrade has stopped logging in. Close the other program, then press Log in. AlgoTrade tries again only when you open it again, or on Mon 4 Jan at 08:25 IST.',
      },
      status: { tone: 'destructive', word: 'Ended by the broker', note: 'at 11:29:58' },
      line: 'none',
      next: 'Mon 4 Jan at 08:25 IST, by AlgoTrade',
      signal: 'No session · CLIENT-01',
      dashboard: ['CLIENT-01 needs today’s login. Its 2 runs send no order until then.'],
    })
  })

  it('j7 you logged out: it stays so until your login, the next opening or 08:25', () => {
    expect(pages(loggedOut, red)).toEqual({
      login: { tone: 'neutral', word: 'Logged out', note: 'by you, today 12:05:10' },
      session: 'none',
      banner: {
        tone: 'destructive',
        title: 'You logged out of CLIENT-01 at 12:05:10 IST and the market is open.',
        text: 'Nothing can trade on CLIENT-01 until the next login: yours, or AlgoTrade’s own when you open it again or on Mon 4 Jan at 08:25 IST.',
      },
      status: { tone: 'neutral', word: 'Logged out', note: 'by you, today at 12:05:10' },
      line: 'none',
      next: 'Mon 4 Jan at 08:25 IST, by AlgoTrade',
      signal: 'No session · CLIENT-01',
      dashboard: ['CLIENT-01 needs today’s login. Its 2 runs send no order until then.'],
    })
  })

  it('Interactive API has the same banner with Log in; Edit is on the other page', () => {
    for (const [account, light] of [
      [client(noAnswer('08:26:15')), amber],
      [stopped, red],
      [loggedOut, red],
    ] as const)
      expect(interactiveBanner(account, undefined, light, TODAY)).toEqual({ ...accountBanner(account, light, TODAY), action: 'log_in' })
    expect(interactiveBanner(refused, undefined, amber, TODAY)?.text).toMatch(/^Check the key and secret with Edit on Client accounts, or press Log in\./)
    expect(interactiveBanner(early, undefined, amber, TODAY)).toBeNull()
  })
})

describe('between those moments', () => {
  it('a first try under way brings no banner; a later one says the app is trying again now', () => {
    const first = client({ state: 'trying', under_way: true, cause: null, next_try_at: null })
    expect(isAppLoginAhead(first)).toBe(true)
    expect(pages(first, amber)).toMatchObject({ login: { word: 'Trying to log in', note: undefined }, banner: null, dashboard: [], signal: 'Trying to log in · CLIENT-01' })
    expect(accountBanner(client(noAnswer(null)), amber, TODAY)?.text).toMatch(/^AlgoTrade is trying again now, then every 30 seconds at most\./)
  })

  it('j2 after the close: the next login is on the next trading day, and nothing is asked of you', () => {
    const afterClose = client({ state: 'scheduled' })
    expect(pages(afterClose, amber)).toMatchObject({ login: { tone: 'neutral', word: 'Logs in at 08:25', note: 'on Mon 4 Jan' }, banner: null, signal: 'Logs in on Mon 4 Jan at 08:25', dashboard: [] })
    expect(interactiveSignal(accountsStatus({ accounts: [afterClose], light: amber }), TODAY).detail).toBe('CLIENT-01: logs in on Mon 4 Jan at 08:25 IST')
    // j3: an ending seen after the close is shown as before
    const ended = client({ state: 'scheduled' }, endedAt('15:47:00'))
    expect(pages(ended, amber)).toMatchObject({ login: { word: 'Session ended', note: 'at 15:47:00' }, banner: { title: 'The broker ended CLIENT-01’s session at 15:47:00 IST.' } })
  })

  it('j6 a refusal by the app itself, and one from the day before', () => {
    const own = client({ state: 'refused', at: '2026-12-31T09:30:02Z', refusal: { by_broker: false, reason: 'the key logs in as client DEMO7, not DEMO101', advice: 'Check the key and secret', in_edit: true } })
    expect(accountBanner(own, amber, TODAY)?.title).toBe('CLIENT-01’s login at Thu 31 Dec 15:00:02 IST cannot be used: the key logs in as client DEMO7, not DEMO101.')
  })

  it('a day without trading says when the app logs in next', () => {
    const weekend = client({ state: 'scheduled' }, { state: 'no_login_needed', next_trading_day: MONDAY })
    expect(nextLogin(weekend, MONDAY, '2027-01-02')).toBe('Mon 4 Jan at 08:25 IST, by AlgoTrade')
    expect(accountBanner(weekend, green, '2027-01-02')).toBeNull()
  })

  it('j7 Log out works with a session, and while the app is trying to get one', () => {
    expect(canLogOut(loggedIn('08:25:03'))).toBe(true)
    expect(canLogOut(client(noAnswer('08:26:15')))).toBe(true)
    for (const account of [early, refused, stopped, loggedOut]) expect(canLogOut(account)).toBe(false)
  })

  it('several accounts: the Dashboard names the ones that need you first', () => {
    const signal = (accounts: AccountView[]) => interactiveSignal(accountsStatus({ accounts, light: amber }), TODAY).word
    const other = { account_id: 'b', name: 'CLIENT-02' }
    expect(signal([client(noAnswer('08:26:15')), { ...refused, ...other }])).toBe('Log in needed · CLIENT-02')
    expect(signal([client(noAnswer('08:26:15')), { ...early, ...other }])).toBe('Trying to log in · CLIENT-01')
    expect(signal([early, { ...early, ...other }])).toBe('Logs in at 08:25')
  })
})

describe('an account whose logins are yours (j1, j11)', () => {
  const yours = (state: AccountState, extra: Partial<AccountView> = {}) => accountView({ state, app_login: null, ...extra })

  it('says so in Next login, and reads as before otherwise', () => {
    expect(nextLogin(yours({ state: 'logged_in' }), MONDAY, TODAY)).toBe('Mon 4 Jan before 09:15 IST, by you; reminders at 08:45 and 09:05')
    expect(nextLogin(yours({ state: 'log_in_needed' }), MONDAY, TODAY)).toBe('today, by you')
    const needed = yours({ state: 'log_in_needed' }, { logged_in_at: null, last_login_day: '2026-12-31' })
    expect(pages(needed, amber)).toMatchObject({
      login: { tone: 'warning', word: 'Log in needed', note: 'for Fri 1 Jan' },
      banner: { title: 'CLIENT-04 needs today’s login: the broker ends every API session before the next trading day.' },
      signal: 'Log in needed · CLIENT-04',
    })
    expect(canLogOut(needed)).toBe(false)
  })
})

describe('the session log', () => {
  it('j4 the stop has its own badge and its line in the status bar', () => {
    expect(logBadge('broker_login.stopped', 'the 3rd ended session in 10 minutes')).toEqual({ tone: 'destructive', word: 'Stopped logging in' })
    expect(sessionLine({ event: 'broker_login.stopped', detail: 'the 3rd ended session in 10 minutes', account_name: 'CLIENT-01' })).toEqual({
      text: 'CLIENT-01: AlgoTrade stopped logging in, the 3rd ended session in 10 minutes',
      tone: 'bad',
    })
  })
})
