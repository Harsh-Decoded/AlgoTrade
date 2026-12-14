This project's agent instructions and memory live in .agent/. Before any work, read in this order:
@.agent/instructions/01_ENGINEERING_STANDARD_FOR_AI_AGENTS.txt
@.agent/instructions/02_PROJECT_ADDENDUM_ALGO_TRADING_APP.txt
@.agent/memory/PROJECT_CONTEXT.txt
then the latest entries of .agent/memory/PROGRESS_LOG.txt, and the open items in
.agent/memory/TASK_TRACKER.txt and .agent/memory/OPEN_QUESTIONS.txt.
Keep .agent/memory/ updated while working.

Owner command "sync memory": when the owner says this (or "update docs and memories"),
stop and bring every record up to date before anything else: .agent/memory/ (PROJECT_CONTEXT,
TASK_TRACKER, PROGRESS_LOG entry, OPEN_QUESTIONS, KNOWN_ISSUES, DECISIONS_INDEX), any new or
changed decision record in docs/decisions/, README, CHANGELOG and docs touched by the work,
then report what was updated and what was already current. Commit only on the owner's word.
