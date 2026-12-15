YEARLY HOLIDAY FILES (brief ALG-5, rules C1-C6; decision 0027)

One file per year, named <year>.toml, built into the app (crates/engine/src/instruments/
calendar.rs lists them). Each names the circulars its holidays come from and the decision
that records the owner's approval. Weekends are closed anyway and are not listed; expiry
dates never come from here, only from the day's instrument list.

Adding next year's file (NSE usually publishes its list in mid-December):
  1. Write <year>.toml from NSE's F&O circular and BSE's notice for equity derivatives, in the
     same shape as 2026.toml. If the two lists differ, stop and ask the owner (rule C2).
  2. Get the owner's approval of the dates, record it in a decision, and add the file to
     YEAR_FILES in crates/engine/src/instruments/calendar.rs.
  3. Run the tests (cargo test -p engine --lib instruments); add a test for the new year like
     c3_the_2026_file_holds_the_16_weekday_holidays_of_the_circulars.
A closure announced later in the year (an election holiday, for example) is added to its
year's file the same way, approved first (rule C6).
