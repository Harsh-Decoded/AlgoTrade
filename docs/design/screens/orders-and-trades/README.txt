ORDERS AND TRADES SCREENS: APPROVED PREVIEW
Version 1 | Approved 2026-12-16 by Smit (owner) | Task ALG-8 part 8b | Standard 17.0 | Decision 0032

FILE
2026-12-16_v1_preview.html: the clickable preview the owner approved, the Orders and the Trades
screens drawn together, saved unchanged inside a page wrapper that supplies the light-theme
colours the chat gave it (only its title and the wrapper comment differ from the copy attached in
the chat). In the chat it was shown as a widget: the same page with the styles, icons and helpers
it does not use left out and its comment lines dropped; both render the same. Open it in a
browser. Fonts load from a public CDN and fall back to system fonts offline. Throwaway mockup
code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8b_RECORDS.txt with its three previews (this one, Positions in
docs/design/screens/positions, Trade history in docs/design/screens/trade-history) and PICK 41-59,
on 2026-12-16 at 02:53 UTC ("Approve all (8b)"). It belongs to part 8b.
States shown, Orders: Today (one row per child order, the openings that sent no order above them,
status chips, the summary line with the 500 ms target and the slowest order with why); An order
open (waiting for a bid, its fill check due); Not filled and sent again (Mon 14 Dec 2026, BANKNIFTY
in orders of 30 + 20 lots); One decision picked; No orders yet (Wed 16 Dec 09:05); Loading;
Database down. Trades: Today's fills (each with its order and the quote it used); Settlements at
expiry. At 1366 x 768 and 1920 x 1080, dated Tue 15 Dec 2026, client account CLIENT-04 on paper.
All data in it is fake (the runs and story of the approved 8a previews; made-up prices, times and
decision numbers).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8b (2026-12-16) built every state of this preview.
Compared at 1366 x 768 and 1920 x 1080 with a debug build of the app on a throwaway database,
the in-memory key store and the pretend XTS, the app's clock moved to Tue 15 Dec 2026 from 11:05
IST (an expiry day), client account CLIENT-04 on paper, the strategies' messages sent to the
app's own receiver (screenshots and preview-above-built pairs with the ALG-8b report). The
figures, times and decision numbers are the pretend XTS's and the screenshot run's; the runs
started that morning, so their legs are on 22 Dec (on an expiry day new trades take the next
expiry).
States reached the real way: No orders yet (before any run traded); Today (three runs' entries,
child orders of 27, 27 and 23 lots and 20, 20 and 10); an order Open (the pretend XTS sent no
ask, so a buy waited); Not filled at its 10 s check and its second try filled after waiting for
an ask, the next child orders saying they were sent once the order before them had filled; One
decision picked (a Flat message's square-off); Trades: today's fills; Database down. Not shot,
and checked by tests instead: an opening that sent no order (OrdersView.test.tsx "an opening
that sent no order ..."), a settlement at expiry (TradesView.test.tsx "a contract settled at
expiry ..."), Loading. They match the preview, with these differences (K-41):
- Text a little larger than the preview's 13 px, so rows are a little taller (as K-31).
- The day and run pickers are the design system's select, grey-filled (preview: outlined).
- One decision's summary line names the run, what it did and when; the strike and margin facts
  show for a decision that opened legs (a square-off has none).
- The pretend XTS's quotes carry whole seconds, so "Quote used" times end in .000.

VERSION 2: LIVE ROWS | Approved 2026-12-17 by Smit (owner) | Task ALG-9 part 9b | Decision 0039
FILE
2026-12-17_v2_live-rows_preview.html: the clickable preview the owner approved on 2026-12-17 at
13:54 UTC ("Approve all (http first, then 9b)") with the brief
.agent/briefs/ALG-9b_ALG-11_LIVE_RECORDS_AND_HTTP_ADDRESSES.txt (rules A to E, PICK 118 to 136),
saved unchanged as the full page; in the chat it was shown as a widget with its unused styles and
icons left out, and both render the same. Open it in a browser; fonts load from a public CDN and
fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.
WHAT WAS APPROVED
Views: Orders today with all modes (each try of a live order its own row, the order sent, the
broker's order number under the status, the broker's answer time under the latency); retried,
then market; rejected by the broker (and the lone leg squared off); part-filled. Trades: today's
trades (one row per execution with the broker's trade number and the order it filled, how long
after sending); a part-filled order's trades.
Sample: Thu 17 Dec 2026, client account CLIENT-04, the stories of the 8b and 9a previews: NIFTY ADC
TF #1 and NIFTY EMA Band #1 on paper, NIFTY ADC TF #2 live with 1 lot from 09:58 (NIFTY lot 65,
tick 0.05). All data in it is fake, and every figure is checked by a script with the previews'
sources in the owner's project files (design/ALG-9b/src/story9b.py). The loading, empty and
database-down states stay as in version 1.
AS BUILT (2026-12-17, ALG-9 part 9b)
Part 9b built every view of this preview: Orders with all modes and the Mode filter (each try of a
live order its own row with the order sent, the broker's order number under the status and the
broker's answer time under the latency), retried then market, rejected by the broker with the lone
leg squared off, part-filled; Trades with the broker's executions (trade number, the order filled,
how long after sending) and a part-filled order's trades. Checked by tests (OrdersView.test.tsx,
TradesView.test.tsx, recordWords.test.ts, crates/engine/tests/live_records.rs); no screenshots (the
owner's word of 2026-12-16). Differences:
- A live order's time is the app's clock when it was written, just before sending (before 9b it
  was the database's clock), so a day's orders, fills and states keep one clock.
- The limit's room ("best ask 182.45 + 1%") is worked out from the prices kept with the order.
- Times of a second or more show to the hundredth, rounded half up ("1.29 s"; preview "1.289 s").
- "For" keeps 8b's words ("Enter Long"; preview "Enter Long: buy the call"); the leg is in the
  Contract and Side columns.
- The slowest order is named as in 8b, with the why under its latency: "(D-6120's put: after the
  call filled)" (preview "buy leg first"), "(D-xxxx's put: try 3, after its check)" (preview
  "(try 3, the market order)").
- The summary lines are counts of each status, the same words in every view (preview: "2 not
  filled at their check, each sent again as the next try" in the retried view).
- Trades: a part-filled order's lots so far are on each of its execution rows ("2 of 5 lots",
  then "3 of 5 lots now"); the summary line does not repeat them (preview: "broker order
  2190812574 filled 3 of 5 lots in two executions; the rest went as try 2").
