// The Client accounts page and its dialogs' contents in the states of the approved preview (brief ALG-6 test plan):
// no account yet, logged in, log in needed (amber, then red with the market open), a session the broker ended, an
// unlinked account, a login under way, no key store; the waiting, finished and refused or cancelled login; "Log in
// with" and the login with the key and secret (brief ALG-13 test plan). Drawn from plain values with React's own server
// renderer, so no browser is needed (a dialog's frame is drawn only in the real app, so its body is drawn here on its
// own).
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { SUGGESTED_API_VERSION, accountDialog, type FormError } from '@/lib/accountDialog'
import { brand } from '@/lib/brand'
import type { HistoryRow, LoginMethod, LoginOutcome, LoginView } from '@/lib/engine/types'
import { accountView, accountsStatus } from '@/test/rows'
import { LogInByItselfField, LoginMethodField, OutcomeMessage, PageNote, ServerRow, formParts, refusalMarks } from './AccountFormDialog'
import { AccountsView, type AccountsViewProps } from './AccountsPage'
import { DoneBody, LogOutText, WaitBody } from './LoginDialogs'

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
    expect(text).toContain('Each strategy run trades for one client account. Add one with its Interactive API key and secret from your broker.')
    expect(text).not.toContain('then log in on the broker’s page')
    expect(text.match(/Add account/g)).toHaveLength(1)
    expect(text).toContain('How the daily login works')
    expect(text).toContain('Nothing yet Accounts added, changed and unlinked, keys saved and removed, logins and logouts show here.')
  })

  it('a4 b2 logged in: the account’s row, where its keys are, how the login works and the history from the audit log', () => {
    const { text } = draw()
    expect(text).toContain('Login Session Algo ID · category Server Actions')
    expect(text).toContain('CLIENT-04 XTS DEMO412 Investor Logged in today 08:52:14 for today, Tue 15 Dec 21001 · 211 https://xts.examplebroker.in')
    expect(text).toContain('the key and secret only in this computer’s key store')
    expect(text).toContain(`With “Key and secret”, ${brand.product} sends the saved key and secret: no login page, nothing to type.`)
    expect(text).toContain('You type your user ID, password and TOTP there.')
    // who logs in, and when (brief ALG-25 J1, J2)
    expect(text).toContain(
      `The broker ends every API session before the next trading day. With “Key and secret”, ${brand.product} logs in by itself: at 08:25 IST on trading days, when you open it later in the day, and again when the broker ends the session; “Log in by itself” in Edit turns that off. With “Broker’s login page”, you log in each trading morning before 09:15 IST. A restart during the day needs no new login.`,
    )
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

describe('the account form’s server row (brief ALG-11 H4, ALG-12)', () => {
  type Row = { server?: string; apiVersion?: string; loginMethod?: LoginMethod; serverError?: string; apiVersionError?: string; refused?: boolean }
  const row = (mode: 'add' | 'edit' | 'link_again', { server = 'https://xts.examplebroker.in', apiVersion = 'interactive_1.0.1', loginMethod = 'broker_page', ...rest }: Row = {}) =>
    renderToStaticMarkup(
      <ServerRow
        mode={mode}
        server={server}
        apiVersion={apiVersion}
        loginMethod={loginMethod}
        onServerChange={nothing}
        onApiVersionChange={nothing}
        disabled={false}
        {...rest}
      />,
    )
  const NOT_ENCRYPTED =
    'Not encrypted: the key, the secret, the session, the broker’s login page (your user ID, password and TOTP) and every order go over the network as plain text, where anyone on the way can read or change them. Use https:// if your broker offers it.'
  const marked = (html: string) => [...html.matchAll(/<input[^>]*>/g)].filter((m) => m[0].includes('aria-invalid="true"')).map((m) => /id="([^"]+)"/.exec(m[0])?.[1])

  it('with http:// typed, the amber line runs under the row in place of the server’s help text, in Add, Edit and Link again', () => {
    for (const mode of ['add', 'edit', 'link_again'] as const) {
      const text = textOf(row(mode, { server: ' HTTP://203.0.113.25:3000' }))
      expect(text).toContain(NOT_ENCRYPTED)
      expect(text).not.toContain('From your broker, with the Interactive API key.')
    }
    expect(textOf(row('add', { server: 'http://203.0.113.25:3000' }))).toContain('From your broker. Leave it empty to send none.')
    expect(textOf(row('add', { server: 'http://203.0.113.25:3000', loginMethod: 'key_and_secret' }))).toContain(
      'Not encrypted: the key, the secret, the session and every order go over the network as plain text',
    )
  })

  it('with https:// typed, the help texts while adding and no amber line; a refusal of the server shows instead', () => {
    expect(textOf(row('add'))).toContain('From your broker, with the Interactive API key.')
    expect(textOf(row('edit'))).not.toContain('Not encrypted')
    const refused = textOf(
      row('add', { server: 'http://203.0.113.25:3000/interactive', serverError: 'Type only the server address, such as https://xts.example.com: the app adds the rest.' }),
    )
    expect(refused).toContain('Type only the server address')
    expect(refused).not.toContain('Not encrypted')
  })

  it('v3 v5 the API version sits beside the server, with its help while adding and a refusal under it', () => {
    const add = row('add')
    expect(textOf(add)).toContain('Interactive API server From your broker, with the Interactive API key. API version From your broker. Leave it empty to send none.')
    expect(add).toMatch(/<input[^>]*id="account-api-version"[^>]*placeholder="None: sent without one"[^>]*value="interactive_1.0.1"/)
    for (const mode of ['edit', 'link_again'] as const) expect(textOf(row(mode, { apiVersion: '' }))).not.toContain('Leave it empty')
    const words = 'Use only letters, digits, dots, underscores and hyphens, such as interactive_1.0.1.'
    const refused = row('add', { apiVersion: 'interactive 1.0.1', apiVersionError: words })
    expect(textOf(refused)).toContain(words)
    expect(marked(refused)).toEqual(['account-api-version'])
  })

  it('v7 a refused host lookup marks the server and the API version, not the key and secret', () => {
    expect(marked(row('add', { refused: true }))).toEqual(['account-server', 'account-api-version'])
    const detail =
      'Login refused. The broker said: “HostLookUp failed, Specified interactive_1.0.2 not found”. Nothing was kept. Check the server address and the API version.'
    const error: FormError = { field: null, detail, code: 'accounts.host_lookup_refused', traceId: '5e0b7c41a9d24f3e8c16b2a07d9f4e21' }
    expect(refusalMarks(error, null)).toEqual({ keys: false, serverRow: true })
    const outcome: LoginOutcome = {
      login_id: 'l1',
      account_id: null,
      account_name: 'CLIENT-01',
      purpose: 'add',
      at: '2026-12-18T03:41:02Z',
      result: { result: 'failed', code: 'accounts.host_lookup_refused', detail, trace_id: '5e0b7c41a9d24f3e8c16b2a07d9f4e21' },
    }
    expect(refusalMarks(null, outcome)).toEqual({ keys: false, serverRow: true })
    expect(textOf(renderToStaticMarkup(<OutcomeMessage outcome={outcome} />))).toContain(`${detail} Trace id 5e0b7c41a9d24f3e8c16b2a07d9f4e21`)
    const keys = { ...outcome, result: { ...outcome.result, code: 'accounts.login_refused' } } as LoginOutcome
    expect(refusalMarks(null, keys)).toEqual({ keys: true, serverRow: false })
    expect(refusalMarks({ ...error, code: 'accounts.invalid_api_version', field: 'apiVersion' }, null)).toEqual({ keys: false, serverRow: false })
  })

  it('v3 v6 a new form starts with interactive_1.0.1; Edit and Link again show the account’s own version', () => {
    const values = () => {
      const state = accountDialog.get()
      return state.kind === 'form' ? state.values.apiVersion : null
    }
    accountDialog.add()
    expect(values()).toBe(SUGGESTED_API_VERSION)
    expect(SUGGESTED_API_VERSION).toBe('interactive_1.0.1')
    accountDialog.edit(accountView({ api_version: 'interactive_1.0.3' }))
    expect(values()).toBe('interactive_1.0.3')
    accountDialog.linkAgain(accountView({ api_version: null, state: { state: 'unlinked' } }))
    expect(values()).toBe('')
    accountDialog.close()
  })
})

describe('“Log in with” (brief ALG-13)', () => {
  const choice = (value: LoginMethod) => renderToStaticMarkup(<LoginMethodField value={value} onChange={nothing} disabled={false} />)
  const picked = (html: string) => [...html.matchAll(/<input type="radio"[^>]*>/g)].filter((m) => m[0].includes('checked=""')).map((m) => /value="([^"]+)"/.exec(m[0])?.[1])

  it('w1 shows the two ways side by side, each with what it does, the account’s one picked', () => {
    const html = choice('key_and_secret')
    expect(textOf(html)).toContain(
      `Log in with Key and secret ${brand.product} logs in with the key and secret. No login page. Broker’s login page You type your user ID, password and TOTP on the broker’s own page.`,
    )
    expect(picked(html)).toEqual(['key_and_secret'])
    expect(picked(choice('broker_page'))).toEqual(['broker_page'])
  })

  it('w2 a new form starts on the key and secret; Edit and Link again show the account’s own choice', () => {
    const method = () => {
      const state = accountDialog.get()
      return state.kind === 'form' ? state.values.loginMethod : null
    }
    accountDialog.add()
    expect(method()).toBe('key_and_secret')
    accountDialog.edit(accountView())
    expect(method()).toBe('broker_page')
    accountDialog.linkAgain(accountView({ login_method: 'key_and_secret', state: { state: 'unlinked' } }))
    expect(method()).toBe('key_and_secret')
    accountDialog.close()
  })

  it('w5 w9 the Return URL, and the note that the page’s answer cannot be read yet, show only for the broker’s page', () => {
    for (const mode of ['add', 'edit', 'link_again'] as const) {
      expect(formParts(mode, 'key_and_secret', 'CLIENT-01').returnUrl).toBe(false)
      expect(formParts(mode, 'key_and_secret', 'CLIENT-01').needed).not.toContain('returnUrl')
      expect(formParts(mode, 'broker_page', 'CLIENT-01').returnUrl).toBe(true)
      expect(formParts(mode, 'broker_page', 'CLIENT-01').needed).toContain('returnUrl')
    }
    expect(formParts('add', 'key_and_secret', '').needed).toEqual(['name', 'server', 'key', 'secret'])
    expect(formParts('link_again', 'key_and_secret', 'CLIENT-01').needed).toEqual(['server', 'key', 'secret'])
    expect(formParts('edit', 'key_and_secret', 'CLIENT-01').needed).toEqual(['name', 'server'])
    expect(textOf(renderToStaticMarkup(<PageNote />))).toBe(
      ` For a key your broker registered as its third-party (OAuth) app. Not finished: ${brand.product} cannot read this page’s answer yet (K-57). `,
    )
  })

  it('w4 the form says what Log in does with each way; Edit names the way to log in among what is saved at once', () => {
    const keys = formParts('add', 'key_and_secret', '')
    expect(keys.description).toBe(
      'Enter the Interactive API details your broker gave you (not the Market Data ones). With the key and secret, Log in asks your broker for the session straight away.',
    )
    expect(keys.footer).toBe('Logs in with the key and secret: no login page.')
    expect(keys.busy).toBe('Logging in')
    const page = formParts('link_again', 'broker_page', 'CLIENT-01')
    expect(page.description).toContain('Logging in opens the broker’s own page, where you type your user ID, password and TOTP.')
    expect(page.footer).toBe('Opens your broker’s login page in a login window.')
    expect(page.busy).toBe('Opening the broker’s page')
    const edit = formParts('edit', 'key_and_secret', 'CLIENT-01')
    expect(edit.description).toBe(
      'A new name, API version, way to log in, return URL or live trading detail is saved straight away. A new server, key or secret needs a new login; until it works, CLIENT-01 keeps its current keys and session.',
    )
    expect(edit.footer).toBeNull()
  })

  it('w4 w5 logging in with the key and secret: the broker’s server, no login window to check', () => {
    const keys: LoginView = { ...waiting, account_name: 'CLIENT-01', stage: { stage: 'logging_in', server: 'xts.examplebroker.in' }, page_host: null }
    const html = renderToStaticMarkup(<WaitBody login={keys} />)
    expect(textOf(html)).toBe(
      ` Logging in with the key and secret ${brand.product} is asking your broker’s server, xts.examplebroker.in , for today’s API session. No login page, nothing to type at the broker. `,
    )
    expect(html).toContain('<span class="font-mono">xts.examplebroker.in</span>')
    expect(textOf(html)).not.toContain('login window')
  })
})

describe('“Log in by itself” (brief ALG-25 J11, approved preview)', () => {
  const field = (value: boolean, method: LoginMethod = 'key_and_secret') =>
    renderToStaticMarkup(<LogInByItselfField value={value} loginMethod={method} onChange={nothing} disabled={false} />)

  it('j11 on and off each say who logs in and when; the broker’s page has no switch', () => {
    expect(field(true)).toContain('aria-checked="true"')
    expect(textOf(field(true))).toContain(
      `Log in by itself On trading days at 08:25 IST, when you open ${brand.product} later in the day, and again when the broker ends the session.`,
    )
    expect(field(false)).toContain('aria-checked="false"')
    expect(textOf(field(false))).toContain(
      'Log in by itself You press Log in each trading morning before 09:15 IST, and again when the broker ends the session. Reminders as today.',
    )
    expect(textOf(field(true, 'broker_page'))).toBe(' No switch: this login needs you, with your password and TOTP. ')
  })

  it('pick 156 a new form starts with it on; Edit and Link again show the account’s own choice', () => {
    const byItself = () => {
      const state = accountDialog.get()
      return state.kind === 'form' ? state.values.logInByItself : null
    }
    accountDialog.add()
    expect(byItself()).toBe(true)
    accountDialog.edit(accountView({ log_in_by_itself: false }))
    expect(byItself()).toBe(false)
    accountDialog.linkAgain(accountView({ log_in_by_itself: false, state: { state: 'unlinked' } }))
    expect(byItself()).toBe(false)
    accountDialog.close()
  })
})

describe('the login dialogs’ contents', () => {
  it('j7 Log out: until when nothing can trade; while the app is trying, it ends the tries', () => {
    const say = (byItself: boolean, trying: boolean) =>
      textOf(renderToStaticMarkup(<LogOutText name="CLIENT-01" loginMethod="key_and_secret" byItself={byItself} trying={trying} />))
    expect(say(true, false)).toBe(
      `${brand.product} ends its API session with the broker now and removes it from this computer’s key store. Nothing can trade on CLIENT-01 until the next login: yours, or ${brand.product}’s own when you open it again or at 08:25 IST on the next trading day. To stop trading for longer, stop its runs. Your login in the broker’s own trading terminal stays as it is.`,
    )
    expect(say(true, true)).toContain(`${brand.product} stops logging in now. Nothing can trade on CLIENT-01 until the next login`)
    expect(say(false, false)).toContain('Nothing can trade on CLIENT-01 until you log in again with its key and secret. Your login')
  })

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
    expect(text).toContain('Next login Tue 15 Dec before 09:15 IST, by you; reminders at 08:45 and 09:05')
    // j2: the next one is the app's own
    const byItself = accountView({ login_method: 'key_and_secret', app_login: { next_at: '2026-12-15T02:55:00Z', state: 'scheduled' } })
    expect(textOf(renderToStaticMarkup(<DoneBody outcome={outcome} account={byItself} today="2026-12-14" keyStore="system" />))).toContain(
      `Next login Tue 15 Dec at 08:25 IST, by ${brand.product}`,
    )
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
