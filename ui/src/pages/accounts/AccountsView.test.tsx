// The Client accounts page and its dialogs' contents in the states of the approved preview (brief ALG-6 test plan):
// no account yet, logged in, log in needed (amber, then red with the market open), a session the broker ended, an
// unlinked account, a login under way, no key store; the waiting, finished and refused or cancelled login. Drawn from plain values with React's own server renderer, so no browser is needed (a
// dialog's frame is drawn only in the real app, so its body is drawn here on its own).
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { HistoryRow, LoginOutcome, LoginView } from '@/lib/engine/types'
import { accountView, accountsStatus } from '@/test/rows'
import { OutcomeMessage, ServerField } from './AccountFormDialog'
import { AccountsView, type AccountsViewProps } from './AccountsPage'
import { DoneBody, WaitBody } from './LoginDialogs'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const HISTORY: HistoryRow[] = [
  { audit_id: 3, at: '2026-12-14T10:50:03Z', event: 'broker.logged_in', account_id: 'a', account_name: 'CLIENT-04', detail: 'client DEMO412, investor key' },
  { audit_id: 2, at: '2026-12-14T10:50:03Z', event: 'client_account.keys_saved', account_id: 'a', account_name: 'CLIENT-04', detail: 'in this computer’s key store' },
  { audit_id: 1, at: '2026-12-14T10:50:03Z', event: 'client_account.added', account_id: 'a', account_name: 'CLIENT-04', detail: 'XTS, https://xts.examplebroker.in' },
]

const nothing = () => undefined

function draw(over: Partial<AccountsViewProps> = {}) {
  const html = renderToStaticMarkup(
    <AccountsView
      status={accountsStatus()}
      history={HISTORY}
      error={null}
      historyError={null}
      today="2026-12-15"
      onRetry={nothing}
      onRetryHistory={nothing}
      onAdd={nothing}
      actions={{ logIn: nothing, logOut: nothing, edit: nothing, linkAgain: nothing, unlink: nothing }}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

const waiting: LoginView = {
  login_id: 'l1',
  account_id: null,
  account_name: 'CLIENT-04',
  purpose: 'add',
  stage: { stage: 'waiting' },
  page_host: 'xts.examplebroker.in/interactive/thirdparty',
  started_at: '2026-12-14T10:49:40Z',
  deadline: '2026-12-14T10:59:40Z',
}

describe('Client accounts page', () => {
  it('shows skeletons while the accounts are read, and the failure with its retry', () => {
    expect(draw({ status: undefined }).html).toContain('aria-busy="true"')
    expect(draw({ status: undefined, error: new Error('engine stopped') }).text).toContain('Could not read the client accounts engine stopped Retry')
  })

  it('no account yet: what an account is for and one way to add it; the history is empty', () => {
    const { text } = draw({ status: accountsStatus({ accounts: [] }), history: [] })
    expect(text).toContain('No client account yet')
    expect(text).toContain('Each strategy run trades for one client account. Add one with its Interactive API key and secret from your broker, then log in on the broker’s page.')
    expect(text.match(/Add account/g)).toHaveLength(1)
    expect(text).toContain('How the daily login works')
    expect(text).toContain('Nothing yet Accounts added, changed and unlinked, keys saved and removed, logins and logouts show here.')
  })

  it('a4 b2 logged in: the account’s row, where its keys are, how the login works and the history from the audit log', () => {
    const { text } = draw()
    expect(text).toContain('Login Session Algo ID · category Server Actions')
    expect(text).toContain('CLIENT-04 XTS DEMO412 Investor Logged in today 08:52:14 for today, Tue 15 Dec 21001 · 211 https://xts.examplebroker.in')
    expect(text).toContain('the key and secret only in this computer’s key store')
    expect(text).toContain('You type your user ID, password and TOTP there.')
    expect(text).toContain('A restart during the day needs no new login.')
    expect(text).toContain('Mon 14 Dec 16:20:03 CLIENT-04 Logged in client DEMO412, investor key')
    expect(text).toContain('Key and secret saved in this computer’s key store')
    expect(text).toContain('Account added XTS, https://xts.examplebroker.in')
    expect(text).toContain('Never the key, secret or session values.')
    // no key or secret value anywhere, and no banner
    expect(text).not.toContain('needs today’s login')
  })

  it('h4 an http:// server: the Not encrypted tag next to the address in the list; none for https://', () => {
    const plain = accountView({ server: 'http://203.0.113.25:3000' })
    const { html, text } = draw({ status: accountsStatus({ accounts: [plain] }) })
    expect(text).toContain('21001 · 211 http://203.0.113.25:3000 Not encrypted')
    expect(html).toContain('title="This address starts with http://: nothing on this connection is encrypted"')
    expect(draw().text).not.toContain('Not encrypted')
  })

  it('b5 log in needed: an amber banner with Log in, and the row says which day’s session ended', () => {
    const status = accountsStatus({
      accounts: [accountView({ state: { state: 'log_in_needed' }, logged_in_at: null, last_login_day: '2026-12-14' })],
      light: { level: 'warn', text: 'Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST', code: 'login_needed' },
    })
    const { html, text } = draw({ status })
    expect(text).toContain('CLIENT-04 needs today’s login: the broker ends every API session before the next trading day.')
    expect(text).toContain('Reminders at 08:45 and 09:05; at 09:15 the Broker light turns red.')
    expect(text).toContain('Log in needed for Tue 15 Dec Mon 14 Dec’s session has ended')
    expect(html).toContain('text-warning')
  })

  it('b5 still not logged in at the open: the banner turns red', () => {
    const status = accountsStatus({
      accounts: [accountView({ state: { state: 'log_in_needed' }, logged_in_at: null })],
      light: { level: 'error', text: 'Broker: CLIENT-04 is not logged in and the market is open', code: 'no_session_market_open' },
    })
    expect(draw({ status }).text).toContain('CLIENT-04 is not logged in and the market is open. Nothing can trade on CLIENT-04 until you log in')
  })

  it('b6 the broker ended the session: the banner says when, and the row offers Log in', () => {
    const status = accountsStatus({
      accounts: [accountView({ state: { state: 'ended', at: '2026-12-15T05:32:10Z', reason: 'the broker refused the session token: “Invalid Token” (e-session-0007)' }, logged_in_at: null })],
      light: { level: 'error', text: 'Broker: the broker ended CLIENT-04’s session at 11:02:10 IST', code: 'session_ended' },
    })
    const { text } = draw({ status })
    expect(text).toContain('The broker ended CLIENT-04’s session at 11:02:10 IST.')
    expect(text).toContain('Session ended at 11:02:10 The broker ended it at 11:02:10 IST')
  })

  it('a9 an unlinked account stays listed with Link again; c7 and b6 notes show under a name', () => {
    const status = accountsStatus({
      accounts: [
        accountView({ cannot_trade: ['BSE F&O'], check_failed: { at: '2026-12-15T05:33:00Z', reason: 'the server did not answer within 15 s' } }),
        accountView({ account_id: 'b', name: 'CLIENT-07', state: { state: 'unlinked' }, unlinked_at: '2026-12-15T06:00:00Z', logged_in_at: null }),
      ],
    })
    const { text } = draw({ status })
    expect(text).toContain('Cannot trade BSE F&O')
    expect(text).toContain('Last check failed at 11:03:00')
    expect(text).toContain('CLIENT-07 XTS DEMO412 Investor Unlinked since Tue 15 Dec — 21001 · 211 https://xts.examplebroker.in Link again')
  })

  it('b7 a login under way: no second login or new account can start', () => {
    const status = accountsStatus({
      accounts: [accountView({ state: { state: 'log_in_needed' }, logged_in_at: null })],
      login: { ...waiting, account_id: '0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e', purpose: 'log_in' },
      light: { level: 'warn', text: 'Broker: CLIENT-04 needs today’s login; its login is waiting', code: 'login_waiting' },
    })
    const { html } = draw({ status })
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Add account/)
    expect(html.match(/<button[^>]*disabled=""[^>]*><svg[^>]*lucide-log-in/g)?.length).toBe(2)
  })

  it('no key store: no account can be added', () => {
    const { html } = draw({ status: accountsStatus({ accounts: [], key_store: { kind: 'system', problem: 'no key store is running' } }) })
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Add account/)
  })
})

describe('the account form’s server field (brief ALG-11 H4)', () => {
  const field = (mode: 'add' | 'edit' | 'link_again', value: string, error?: string) =>
    textOf(renderToStaticMarkup(<ServerField mode={mode} value={value} onChange={nothing} disabled={false} error={error} />))
  const NOT_ENCRYPTED =
    'Not encrypted: the key, the secret, the session, the broker’s login page (your user ID, password and TOTP) and every order go over the network as plain text, where anyone on the way can read or change them. Use https:// if your broker offers it.'

  it('with http:// typed, the amber line takes the place of the help text in Add, Edit and Link again', () => {
    for (const mode of ['add', 'edit', 'link_again'] as const) {
      const text = field(mode, ' HTTP://203.0.113.25:3000')
      expect(text).toContain(NOT_ENCRYPTED)
      expect(text).not.toContain('From your broker, with the Interactive API key.')
    }
  })

  it('with https:// typed, the help text while adding and no amber line; a refusal of the field shows instead', () => {
    expect(field('add', 'https://xts.examplebroker.in')).toContain('From your broker, with the Interactive API key.')
    expect(field('edit', 'https://xts.examplebroker.in')).not.toContain('Not encrypted')
    const refused = field('add', 'http://203.0.113.25:3000/interactive', 'Type only the server address, such as https://xts.example.com: the app adds the rest.')
    expect(refused).toContain('Type only the server address')
    expect(refused).not.toContain('Not encrypted')
  })
})

describe('the login dialogs’ contents', () => {
  it('b2 b7 waiting: what to do in the login window and which server its title should show', () => {
    const text = textOf(renderToStaticMarkup(<WaitBody login={waiting} />))
    expect(text).toContain('Waiting for your login on the broker’s page')
    expect(text).toContain('takes the access token, closes the window and finishes the login')
    expect(text).toContain('it should be your broker’s server, xts.examplebroker.in . Closing that window cancels the login.')
  })

  it('finishing: the token came back and the session opens', () => {
    const text = textOf(renderToStaticMarkup(<WaitBody login={{ ...waiting, stage: { stage: 'finishing' } }} />))
    expect(text).toContain('Finishing the login')
    expect(text).not.toContain('Closing that window')
  })

  it('a4 b2 finished: client code, the day’s session, segments, where the keys are and the next login', () => {
    const outcome: LoginOutcome = {
      login_id: 'l1',
      account_id: 'a',
      account_name: 'CLIENT-04',
      purpose: 'add',
      at: '2026-12-14T10:50:03Z',
      result: {
        result: 'logged_in',
        client_code: 'DEMO412',
        key_kind: 'investor',
        session_day: '2026-12-14',
        segments: ['NSE cash', 'NSE F&O', 'BSE cash', 'BSE F&O'],
        cannot_trade: [],
        next_login_day: '2026-12-15',
      },
    }
    const text = textOf(renderToStaticMarkup(<DoneBody outcome={outcome} today="2026-12-14" keyStore="system" />))
    expect(text).toContain('Client code DEMO412 (investor key)')
    expect(text).toContain('Session for today, Mon 14 Dec; the broker ends it before the next trading day')
    expect(text).toContain('Segments NSE F&O, BSE F&O, NSE cash, BSE cash')
    expect(text).toContain('Key and secret saved in this computer’s key store')
    expect(text).toContain('Next login Tue 15 Dec before 09:15 IST; reminders at 08:45 and 09:05')
    const missing = { ...outcome, result: { ...outcome.result, segments: ['NSE F&O'], cannot_trade: ['BSE F&O'] } } as LoginOutcome
    expect(textOf(renderToStaticMarkup(<DoneBody outcome={missing} today="2026-12-14" keyStore="system" />))).toContain('Cannot trade BSE F&O: not among the account’s segments')
  })

  it('refused: the broker’s words, nothing kept, and the trace id; cancelled: why', () => {
    const refused: LoginOutcome = {
      login_id: 'l1',
      account_id: null,
      account_name: 'CLIENT-04',
      purpose: 'add',
      at: '2026-12-14T10:49:57Z',
      result: {
        result: 'failed',
        code: 'accounts.login_refused',
        detail: 'Login refused. The broker said: “Invalid appKey or secretKey”. Nothing was kept. Check that these are the Interactive API key and secret, not the Market Data ones.',
        trace_id: '4be0c29d13a7f6524be0c29d13a7f652',
      },
    }
    const text = textOf(renderToStaticMarkup(<OutcomeMessage outcome={refused} />))
    expect(text).toContain('Login refused. The broker said: “Invalid appKey or secretKey”. Nothing was kept.')
    expect(text).toContain('Trace id 4be0c29d13a7f6524be0c29d13a7f652')
    const cancelled = { ...refused, result: { result: 'cancelled', reason: 'window_closed' } } as LoginOutcome
    expect(textOf(renderToStaticMarkup(<OutcomeMessage outcome={cancelled} />))).toContain(
      'Login cancelled. The login window was closed before the broker returned. Nothing was kept. Press Log in to try again.',
    )
  })
})
