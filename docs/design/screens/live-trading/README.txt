LIVE TRADING SCREENS: APPROVED PREVIEWS
Approved 2026-12-17 by Smit (owner) | Task ALG-9, part 9a | Standard 17.0 | Decision 0037

FILES
2026-12-17_v2_switch_and_new_strategy_run_preview.html: previews 1 and 2. The header's Live switch
over the Dashboard (PAPER and LIVE, "Turn on live trading" with each client account's checks and the
LIVE box, "Turn off live trading" allowed and refused, the runs card with a LIVE run and today's P&L
on two lines); New strategy run with Mode Paper or Live (not offered while the switch is off), the
Live orders fields (Limit, and Market with what it leaves out), the panel's live lines, an account
missing its algo ID, the Start LIVE run confirmation, and Modify to Live.
2026-12-17_v2_running_strategies_preview.html: preview 3. Running strategies with a live run: Long
(LIVE badge, its live orders in the Signal card, broker order numbers in the event log, the Broker
match line, the "At the broker" column); entering with the PE sale still open; "Retried, then
market"; paused after a broker rejection; a difference with the broker and Check positions against
it; Stop & square off with LIVE.
2026-12-17_v1_accounts_and_interactive_api_preview.html: preview 4. Client accounts' algo ID column
and the Edit dialog's Live trading section; Interactive API's Position match card (matching and
differing) and the order book's and positions' rows naming the live run or "Not from AlgoTrade".
They are the clickable previews the owner approved (v2 for 1 to 3 after the Q-22 answer, v1 for 4),
saved unchanged. In the chat each was shown as a widget with the styles and icons it does not use
left out. Open them in a browser; chips switch the states. Fonts load from a public CDN and fall
back to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-9_LIVE_TRADING.txt (v3) with these four previews and PICK 93-117, on
2026-12-17 at 07:41 UTC ("Approve all (9a)"), with decisions 0037 and 0038. They belong to part 9a.
All data in them is fake: Thu 17 Dec 2026, client account CLIENT-04, run NIFTY ADC TF #2 live with 1
lot (NIFTY lot 65), made-up prices, order and trade numbers; no real client, account or algo ID.

AS BUILT (2026-12-17, part 9a)
The owner asked for no screenshots next to the previews (2026-12-16 08:04 UTC: "Not needed"); the
screen tests draw the previews' states from the same stories (HeaderLights, NewRunView,
RunningView, DashboardView, AccountsView, InteractiveView, liveWords, matchWords, runWords tests).
The built screens follow the previews, with these differences in words (K-53):
- A live order's line gives the limit and the best price without the room: "1 lot, limit 184.30
  (best ask 182.45)" (preview: "(best ask 182.45 plus 1%)"). The room is on the run's Live orders
  line.
- The Position match card names contracts as the rest of the app does: "NIFTY 22 Dec 24300 CE"
  (preview: "24300 CE 22 Dec").
- A live run's Broker match line says "checked every minute in market hours against CLIENT-04's
  positions" (preview: "next match at 10:00:00, the first with both legs"); the Position match
  card's Next gives the next minute.
- Positions, Orders, Trades and Trade history say "Paper runs only" while live trading is on or a
  run is live, with a link to Interactive API, until part 9b (brief G4, K-54; gone since 9b).

ALG-23, LIVE ORDERS WITHOUT MARKET ORDERS (approved 2026-12-28, 06:45 UTC; decision 0048)
2026-12-28_v1_live_orders_words_preview.html: the words that change, for a Limit and a Market run: the
form's hints under Order type and Retries at best price, the Orders line of "What this run will do",
the run's Live orders line, and three tries on the Orders screen. Approved with the brief
.agent/briefs/ALG-23_NO_MARKET_ORDERS_LIVE.txt. All data in it is fake. No layout changes. Built with
these words; the Start and Modify confirmations and Check positions say the same in their own short
forms (runFields.test.ts, runWords.test.ts). The "Retried, then market" state of the 2026-12-17 preview
is replaced by it.
