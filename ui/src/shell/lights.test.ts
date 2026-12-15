import { describe, expect, it } from 'vitest'
import { addressStatus, databaseLost, healthy } from '@/test/rows'
import { hostPort } from '@/lib/engine/words'
import { headerLights } from './lights'
import { retryInSecs } from './Overlays'

describe('headerLights (decision 0023, pick 7)', () => {
  it('keeps Data and Broker off until Market Data and a client account exist', () => {
    const [data, broker] = headerLights(healthy, null)
    expect(data).toEqual({ tone: 'off', label: 'Data', detail: 'Market Data: not set up' })
    expect(broker).toEqual({ tone: 'off', label: 'Broker', detail: 'Broker: no client account yet' })
  })
  it('d1 shows the Broker light the client accounts give: amber before today’s login, red with the market open', () => {
    const broker = (level: 'ok' | 'warn' | 'error', text: string) => headerLights(healthy, null, null, { level, text, code: 'x' })[1]!
    expect(broker('ok', 'Broker: CLIENT-04 logged in today at 08:52:14 IST')).toEqual({ tone: 'ok', label: 'Broker', detail: 'Broker: CLIENT-04 logged in today at 08:52:14 IST' })
    expect(broker('warn', 'Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST').tone).toBe('warn')
    expect(broker('error', 'Broker: CLIENT-04 is not logged in and the market is open').tone).toBe('bad')
  })
  it('h1 shows TradingView grey "this PC only" while no alert address is saved, red while alerts are refused', () => {
    expect(headerLights(null, null)[2]).toMatchObject({ tone: 'off', detail: 'TradingView: starting' })
    expect(headerLights(healthy, null)[2]).toMatchObject({ tone: 'off', detail: 'TradingView: listening on this PC only (127.0.0.1:8442); last alert none' })
    expect(headerLights(healthy, '2026-12-14T05:54:05.112Z')[2]!.detail).toBe('TradingView: listening on this PC only (127.0.0.1:8442); last alert 11:24:05 IST')
    expect(headerLights(databaseLost, null)[2]).toMatchObject({ tone: 'bad', detail: 'TradingView: refusing alerts, the database is not reachable' })
  })
  it('h1 shows the alert address’s own light once one is saved (part 7b)', () => {
    expect(headerLights(healthy, null, null, null, addressStatus())[2]).toEqual({ tone: 'ok', label: 'TradingView', detail: 'TradingView: alerts arrive at alerts.yourdomain.example; last message 11:24:01 IST' })
    const getting = addressStatus({ state: { state: 'getting' }, light: { level: 'warn', code: 'getting', text: 'TradingView: getting the certificate for alerts.yourdomain.example' } })
    expect(headerLights(healthy, null, null, null, getting)[2]!.tone).toBe('warn')
  })
  it('shows the receiver as host and port', () => {
    expect(hostPort('127.0.0.1:8442/hooks/tradingview')).toBe('127.0.0.1:8442')
  })
})

describe('retryInSecs (the lost-database banner)', () => {
  const lost = Date.UTC(2026, 11, 14, 5, 54, 40)
  it('counts down to the engine’s next check, every recheck interval after the last one', () => {
    expect(retryInSecs(lost, lost, 5)).toBe(5)
    expect(retryInSecs(lost + 3_200, lost, 5)).toBe(2)
    expect(retryInSecs(lost + 5_000, lost, 5)).toBe(5)
    expect(retryInSecs(lost + 11_000, lost, 5)).toBe(4)
  })
  it('never counts past the interval when the clocks disagree', () => {
    expect(retryInSecs(lost - 2_000, lost, 5)).toBe(5)
  })
})
