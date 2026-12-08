# Known fuzz findings

Findings whose fix needs a later milestone (usually M1b's evaluator rewrite). Each one also
has a skip predicate in the harness that recognises its cause, so libFuzzer doesn't keep
rediscovering it; the owning milestone fixes the cause and removes the predicate and the row.
Everything else found by fuzzing is fixed in M1a.

| Finding | Cause | Input | Owner milestone | Why it needs that milestone | Skip predicate |
|---------|-------|-------|-----------------|-----------------------------|----------------|
