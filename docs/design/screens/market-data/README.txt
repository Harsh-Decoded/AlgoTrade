MARKET DATA SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-14 by Smit (owner) | Task ALG-5 | Standard 17.0 | Decision 0027

FILES
2026-12-14_v1_preview.html: the clickable in-chat preview the owner approved, saved
unchanged inside a page wrapper that supplies the light-theme colours the chat gave it.
Open it in a browser. Fonts load from a public CDN and fall back to system fonts offline.
2026-12-15_v2_check-now_preview.html: the results of Check now (rule H3), a dialog the v1
preview did not show; approved by Smit on 2026-12-15 ("Approve as shown"). Same wrapper.
Throwaway mockup code: the app does not reuse either.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-5_MARKET_DATA_INSTRUMENTS_CALENDAR.txt with its three previews
and PICK 1-11, on 2026-12-14 at 18:43 UTC ("Approve all").
States shown: Connected, Not set up, Login refused, Reconnecting, No list by 09:15, Key used
elsewhere, Market closed, Disconnect; at 1366 x 768 and 1920 x 1080. All data in it is fake.

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 5b (2026-12-14) built what the connection and the daily list need: Set up Market Data,
the Connection, Stream and Today's instrument list cards, What happens next, the connection
log, the banners for Login refused, Reconnecting, Key used elsewhere and No list by 09:15, and
the Disconnect and Change keys dialogs. Compared at 1366 x 768 and 1920 x 1080 against the
pretend XTS (screenshots with the ALG-5b report): they match the preview.
Part 5c (2026-12-15) built the rest: Spot prices, Option prices in the 4% window (with the
market closed, stream down and no strike notes), the Stream card's price figures, the price
words in the Reconnecting and Key used elsewhere banners, Check now (the v2 dialog) and the
header's NIFTY 50 and SENSEX. Like the preview, stale prices, a slow PC clock and a market that
does not move show on the Data light, the cards and an alert, not as a banner. Compared at
1366 x 768 and 1920 x 1080 against the pretend XTS on a shifted clock (market open, stream down
and red, market closed, before the list, PC clock behind, Check now; screenshots with the
ALG-5c report): they match the preview. Added where the preview had no state: "No instrument
picked" with Open Instruments in the option window, and the tag "Outside the 4% window" for the
extra strikes shown with Show all.

VERSION 3: WHILE STRIKES ARE SUBSCRIBING (ALG-15)
Version 3 | Approved 2026-12-22 by Smit (owner) | Task ALG-15 | Standard 17.0 | Decision 0044

FILE
2026-12-22_v3_subscribing_preview.html: the clickable preview the owner approved on 2026-12-22 at
08:27 UTC ("Approve as shown"), item 6 of the brief .agent/briefs/ALG-15_MARKET_DATA_BROKER_LIMITS.txt
and its connection log lines, saved unchanged as the full page; in the chat it was shown as a widget
with its unused styles and icons left out, and both render the same. Open it in a browser; fonts load
from a public CDN and fall back to system fonts offline. Throwaway mockup code: the app does not reuse
it.

WHAT WAS APPROVED
Views: NIFTY subscribing (the option window says "NIFTY: strikes subscribing (1 of 2 requests sent)",
when the next request goes and why it waits, instead of "No instrument picked"; the Data light and
NIFTY's Waiting badge on Instruments say the same; the log says "182 subscriptions to send in 2
requests, 10 s apart"); Request refused (the server's words and when the request goes again, on the
card and in the log); Streaming (the card as in version 1); SENSEX picked too (a button for every
picked instrument, streaming or not); After a reconnect ("320 subscriptions to restore in 4 requests,
10 s apart"). The marks "new words" are for the preview only. Every other part of the screen stays as
in versions 1 and 2. Sample: Tue 22 Dec 2026, server https://xts.examplebroker.in. All data in it is
fake.

BUILT SCREEN COMPARED WITH THIS PREVIEW
2026-12-22: the five views were compared at 1366 x 768 and 1920 x 1080 in the built desktop app against
the pretend XTS, which keeps the limits of the owner's broker (the refusal and the lost stream were made
with a small proxy in front of it): they match the preview. Added where the preview had no state: a
picked instrument that is not ready for another reason says that reason in the option window ("NIFTY:
the price stream is not connected"); "The last request failed: ..." when no answer came instead of a
refusal; "0 of 1 request sent" for a single request. When the stream is lost while every strike streams,
the window stays with its last prices, as in version 1; half a window never shows.
