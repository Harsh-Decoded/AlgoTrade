PLAIN http:// SERVER ADDRESSES: APPROVED PREVIEW
Version 1 | Approved 2026-12-17 by Smit (owner) | Task ALG-11 | Standard 17.0 | Decision 0040

FILE
2026-12-17_v1_preview.html: the clickable preview the owner approved on 2026-12-17 at 13:54 UTC
("Approve all (http first, then 9b)") with the brief
.agent/briefs/ALG-9b_ALG-11_LIVE_RECORDS_AND_HTTP_ADDRESSES.txt (rules H1 to H6, PICK 137), saved
unchanged as the full page; in the chat it was shown as a widget with its unused styles and icons
left out, and both render the same. Open it in a browser; fonts load from a public CDN and fall
back to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
Views: Market Data, Set up Market Data with http:// typed (the amber line in place of the help
text; the same form is in Change the Market Data keys); Market Data connected over http (the
Connection card's Server with the "Not encrypted" tag); Client accounts, Add a client account with
http:// typed (the amber line under Interactive API server; the same field is in Edit and Link
again); the accounts list (Server with the tag; the audit entry keeps the address as typed); the
Interactive API session (Server with the tag). Every other part of Market Data, Client accounts and
Interactive API stays as in their approved previews (docs/design/screens/market-data,
client-accounts, interactive-api, live-trading).
Sample: Thu 17 Dec 2026, a first set-up on a PC with a broker that gives http:// addresses for both
APIs (203.0.113.25 is an address kept for examples, RFC 5737) and a first client account,
CLIENT-01. All data in it is fake.

AS BUILT (2026-12-17, ALG-11)
The built screens follow the preview: the amber line (shield icon, "Not encrypted: ... Use
https:// if your broker offers it.") takes the place of the server field's help text whenever the
typed address starts with http://, in Set up Market Data and Change the Market Data keys, and in
Add, Edit and Link again of a client account (in Edit and Link again, where the field has no help
text, it shows under the field); a refusal of the field shows instead of it. The "Not encrypted"
tag (amber, shield icon, explained on hover) stands after the address on Market Data's Connection
card, in the Client accounts list and on Interactive API's Session card; an https:// address shows
no tag and looks as before. Code: ui/src/components/app/serverAddress.tsx. No other difference.
