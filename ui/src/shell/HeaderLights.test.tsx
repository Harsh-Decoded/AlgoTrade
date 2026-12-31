// The header's three lights in each engine state, as drawn (decision 0023, pick 7): each light says its state in
// words to a screen reader and on hover, so colour is never the only sign (standard 17.7). And the index tickers
// (brief ALG-5 part 5c, approved preview): price, signed change, and how old the prices are when not fresh. And the
// client account picker (brief ALG-6 rule A2).
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { AlertAddressStatus, Health, MarketDataStatus } from '@/lib/engine/types'
import { accountView, addressStatus, databaseLost, healthy, notSetStatus } from '@/test/rows'
import { AccountPickerView, HeaderLights, LiveSwitchButton, TickerStrip } from './TopBar'

function lights(health: Health | null, data: MarketDataStatus['light'] | null = null, alertAddress: AlertAddressStatus | null = null) {
  const html = renderToStaticMarkup(<HeaderLights health={health} lastAlertAt={null} data={data} alertAddress={alertAddress} />)
  return [...html.matchAll(/role="img" aria-label="([^"]+)" data-tone="([^"]+)"/g)].map((m) => `${m[2]} ${m[1]}`)
}

describe('HeaderLights', () => {
  it('starting', () => {
    expect(lights(null)).toEqual(['off Market Data: not set up', 'off Broker: no client account yet', 'off TradingView: starting'])
  })
  it('running, before an alert address is saved (brief ALG-7 rule H1): grey, this PC only', () => {
    expect(lights(healthy)[2]).toBe('off TradingView: listening on this PC only (127.0.0.1:8442); last alert none')
  })
  it('Market Data: the engine’s light, red for its error level', () => {
    expect(lights(healthy, { level: 'error', text: 'Market Data: login refused', code: 'login_refused' })[0]).toBe('bad Market Data: login refused')
    expect(lights(healthy, { level: 'ok', text: 'Market Data: connected, market closed today', code: 'market_closed_today' })[0]).toBe('ok Market Data: connected, market closed today')
  })
  it('database lost: red', () => {
    expect(lights(databaseLost)[2]).toBe('bad TradingView: refusing alerts, the database is not reachable')
    expect(lights(databaseLost, null, addressStatus())[2]).toBe('bad TradingView: refusing alerts, the database is not reachable')
  })
  it('with the alert address (brief ALG-7 part 7b, rule H1): grey until it is saved, then the engine’s light', () => {
    expect(lights(healthy, null, notSetStatus())[2]).toBe('off TradingView: listening on this PC only (127.0.0.1:8442); last alert none')
    expect(lights(healthy, null, addressStatus())[2]).toBe('ok TradingView: alerts arrive at alerts.yourdomain.example; last message 11:24:01 IST')
    const failing = addressStatus({ state: { state: 'not_working', problem: { kind: 'check_failed', text: 'Let’s Encrypt could not reach it', at: '2026-12-15T05:50:00Z' } }, light: { level: 'error', code: 'not_working', text: 'TradingView: the alert address is not working: Let’s Encrypt could not reach it' } })
    expect(lights(healthy, null, failing)[2]).toBe('bad TradingView: the alert address is not working: Let’s Encrypt could not reach it')
  })
})

describe('TickerStrip', () => {
  const text = (html: string) => html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim()

  it('no feed before Market Data has prices', () => {
    const html = renderToStaticMarkup(<TickerStrip rows={[{ name: 'NIFTY 50', price: null, change_percent: null }]} note={{ title: 'Prices start once Market Data is set up' }} />)
    expect(text(html)).toBe('NIFTY 50 No feed : Prices start once Market Data is set up')
  })

  it('the price and the signed change on its colour, then how old the prices are', () => {
    const rows = [
      { name: 'NIFTY 50', price: '24231.20', change_percent: '0.39' },
      { name: 'SENSEX', price: '79880.45', change_percent: '-0.12' },
    ]
    const html = renderToStaticMarkup(<TickerStrip rows={rows} note={{ note: '41 s ago', title: 'No updates since 10:02:11 IST' }} />)
    expect(text(html)).toBe('NIFTY 50 24,231.20 +0.39% SENSEX 79,880.45 −0.12% 41 s ago : No updates since 10:02:11 IST')
    expect(html).toContain('text-success">+0.39%')
    expect(html).toContain('text-destructive">−0.12%')
  })
})

describe('the header’s account picker (rule A2)', () => {
  it('stays disabled until an account exists', () => {
    const html = renderToStaticMarkup(<AccountPickerView accounts={[]} picked={null} today="2026-12-15" marketOpen={false} onPick={() => undefined} />)
    expect(html).toContain('aria-label="Client account: none yet"')
    expect(html).toMatch(/<button[^>]*disabled=""/)
  })

  it('names the picked account', () => {
    const a = accountView()
    const html = renderToStaticMarkup(<AccountPickerView accounts={[a]} picked={a} today="2026-12-15" marketOpen={false} onPick={() => undefined} />)
    expect(html).toContain('aria-label="Client account: CLIENT-04"')
    expect(html).not.toMatch(/<button[^>]*disabled=""/)
  })
})

describe('the Live switch (brief ALG-9 A1)', () => {
  it('says PAPER, dashed, while live trading is off, and LIVE in the live colour when on; pressed state and words for a screen reader', () => {
    const off = renderToStaticMarkup(<LiveSwitchButton on={false} onPress={() => undefined} />)
    expect(off).toContain('aria-pressed="false"')
    expect(off).toContain('aria-label="PAPER: Paper only: no order goes to the broker. Press to turn on live trading"')
    expect(off).toContain('border-dashed')
    const on = renderToStaticMarkup(<LiveSwitchButton on onPress={() => undefined} />)
    expect(on).toContain('aria-pressed="true"')
    expect(on).toContain('aria-label="LIVE: Live trading is on: runs you made Live send real orders to the broker. Press to turn it off"')
    expect(on).toContain('bg-info')
    expect(renderToStaticMarkup(<LiveSwitchButton on={false} disabled onPress={() => undefined} />)).toContain('disabled=""')
  })
})
