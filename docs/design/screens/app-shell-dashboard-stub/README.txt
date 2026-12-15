APP SHELL AND DASHBOARD STUB: APPROVED PREVIEWS
Version 1 | Approved 2026-12-14 by Smit (owner) | Task ALG-3 | Standard 17.0
Version 2 | Approved 2026-12-14 by Smit (owner) | Task ALG-5 | Decision 0027 (see the end)

FILE
2026-12-14_v1_preview.html: the clickable in-chat preview the owner approved, saved
unchanged inside a page wrapper that supplies the light-theme colours the chat gave it.
Open it in a browser. Fonts load from a public CDN and
fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-3_WALKING_SKELETON.txt, this preview and the 8 build picks
(decision 0023), on 2026-12-14 at 13:11 UTC ("Approve all" and "All Approved").
States shown: Alerts arriving, First start, Loading, Database lost, Startup failed,
Page list, Page group, Search, App menu, Appearance, About this copy; at 1366 x 768 and
1920 x 1080, with "Try" buttons for the next candle's alert, the same alert again and a
wrong secret code. All data in it is fake.

BUILT SCREEN COMPARED WITH THIS PREVIEW (2026-12-14)
Matches the preview, except small differences tracked as K-9 in
.agent/memory/KNOWN_ISSUES.txt: rail 82 px wide and taller sidebar rows (PrimeRMS ui-new
sizes), darker dialog dim (stock component), Status bar tick on the right, and neutral
file names (settings.toml, app.<IST date>.log) where the preview shows product-named ones.

VERSION 2 (ALG-5)
2026-12-14_v2_preview.html: version 1 with the ALG-5 changes only: the header tickers
(NIFTY 50, SENSEX), the Data light and the Dashboard's "Market Data" signal, each in four
states (Connected, Reconnecting, No list by 09:15, Not set up). Approved with the brief
.agent/briefs/ALG-5_MARKET_DATA_INSTRUMENTS_CALENDAR.txt on 2026-12-14 at 18:43 UTC
("Approve all"). Part 5b (2026-12-14) built the Data light and the Dashboard's "Market Data"
signal from the connection, today's list and the picks; the header tickers show "No feed"
until part 5c brings live prices.
