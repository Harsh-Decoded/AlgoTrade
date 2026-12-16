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
