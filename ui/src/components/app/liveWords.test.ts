import { describe, expect, it } from 'vitest'
import { accountNeeds, liveChecks } from './liveWords'
import { accountView, addressStatus, connected, notSetStatus } from '@/test/rows'

const TODAY = '2026-12-14'

describe('the Turn on live trading checks (brief ALG-9 A2, B2)', () => {
  it('names each linked account’s login and algo ID, Market Data with today’s list, and where messages arrive', () => {
    const checks = liveChecks([accountView({ logged_in_at: '2026-12-14T03:22:14Z' })], connected(), addressStatus(), TODAY)
    expect(checks.accounts).toEqual([
      {
        accountId: accountView().account_id,
        name: 'CLIENT-04',
        login: { tone: 'ok', words: '08:52:14' },
        algo: { tone: 'ok', words: '21001 · category 211' },
        loggedIn: true,
        algoReady: true,
      },
    ])
    expect(checks.market).toEqual({ tone: 'ok', words: 'Connected · today’s list in use', ready: true })
    expect(checks.alerts).toEqual({ tone: 'ok', words: 'TradingView messages arrive at alerts.yourdomain.example · 11:24:01' })
    expect(accountNeeds(checks.accounts[0]!)).toBeNull()
  })

  it('says what an account still needs: today’s login, its algo ID or both', () => {
    const notReady = accountView({ state: { state: 'log_in_needed' }, logged_in_at: null, algo: { choice: 'not_set' } })
    const [account] = liveChecks([notReady], connected(), null, TODAY).accounts
    expect(account!.login.tone).toBe('bad')
    expect(account!.algo).toEqual({ tone: 'bad', words: 'Not set: Client accounts' })
    expect(accountNeeds(account!)).toBe('until it is logged in and its algo ID is set')
    const noAlgoNeeded = liveChecks([accountView({ algo: { choice: 'not_needed' } })], connected(), null, TODAY).accounts[0]!
    expect(noAlgoNeeded.algo).toEqual({ tone: 'ok', words: 'Not needed for its orders' })
  })

  it('leaves unlinked accounts out; Market Data without today’s list is not ready; the alert address is shown, not required', () => {
    const checks = liveChecks([accountView({ state: { state: 'unlinked' } })], connected(), notSetStatus(), '2026-12-15')
    expect(checks.accounts).toEqual([])
    expect(checks.market).toEqual({ tone: 'bad', words: 'Connected · today’s list not in use yet', ready: false })
    expect(checks.alerts).toEqual({ tone: 'warn', words: 'Not set up: TradingView alerts' })
    expect(liveChecks([], null, null, TODAY).market.ready).toBe(false)
  })
})
