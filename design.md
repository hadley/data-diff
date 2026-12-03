---
title: data-diff
---

# Introduction

This document gives the design of a data-diff tool for tabular files. The first target is Parquet files. The motivating problem is that Positron cannot show a diff of two Parquet files. When an AI changes your data, you must see the changes to make sure that it did what you expected. The long-term goal is a rich, interactive comparison of any pair of datasets.

A few principles:

* `data-diff` is a visual tool for humans. Patches and machine-readable output are not goals of the final product. This gives us considerable freedom in the UI. For example, we can ask the user to resolve ambiguities and to choose the display they find most useful. An early JSON output was scaffolding while the human format was built, and it has since been removed.

* The most semantically meaningful diffs need row identifiers (keys). If the command line supplies no key, we guess one, and the user can override the guess interactively.

* We display schema differences first (for example, a column addition, a column removal, or a type change). Then we display reorderings, then value differences. This orients the user at a high level before they read the details.

* We accept optional hints to resolve ambiguity and circular problems, particularly when both rows and columns change. A user can supply hints interactively, and an LLM that reads the code beside the change can generate them.

* `data-diff` must be fast, even for large datasets. Computation must have a predictable bound. When an ambiguity costs unbounded time to resolve, we ask the user for help instead.

The rest of this document defines a small vocabulary for semantic changes to rows and columns. It then describes reconciliation: how we determine those changes from a pair of datasets. See [the implementation plan](plan.md) for the MVP sequence and notes on later work.

# Vocabulary

We begin with some vocabulary for the semantic changes we want to represent.

| Operation | Meaning |
|---|---|
| `col_add([new1, new2, ...])` | Column added |
| `col_drop([old1, old2, ...])` | Column removed |
| `col_edit([old1, old2, ...])` | Type, summarized values, or both changed, preserving identity |
| `col_rename([old1, old2], [new1, new2])` | Column renamed, preserving identity |
| `col_order()` | Minimum set of identified columns that must move to explain a change in relative order |
| `row_add(rows: n)` | Rows added |
| `row_drop(rows: n)` | Rows removed |
| `row_edit()` | Existing rows' (non-key) values changed |
| `row_fanout()` | One old row corresponds to multiple new rows with the same key |
| `row_order()` | Minimum set of one-to-one matched rows that must move to explain a change in relative order |
| `table_regenerate()` | The new file is not usefully described as an edit of the old. The row-level findings are withheld |
| `table_add(rows: n)` | The whole file is new. The headline of a one-sided diff |
| `table_drop(rows: n)` | The whole file is gone. The headline of a one-sided diff |

Rows and columns are not exactly symmetric. You can add, remove, and edit both rows and columns. But you cannot rename a row, and you cannot fan out a column.

The `old` and `new` subscripts above say which side an operation's arguments come from. They do not say which name is displayed. An operation about an identity is displayed under the column's new name, because the reader will find that name in the new data. An operation about an unmatched column uses the only name it has: `col_drop()` shows the old name, and `col_add()` shows the new one. `col_rename()` shows both as `old -> new`, which is the same arrow every other old-to-new pair in the output uses.

## Line grammar

Every line the human format writes obeys one grammar:

```
line      := kind "(" [ argument { ", " argument } ] ")"
argument  := value | field
field     := name ": " value
value     := quoted | number | word | pair | list | line
pair      := value " -> " value
list      := "[" [ value { ", " value } ] "]"
```

Two rules keep the grammar regular, and both are load-bearing rather than stylistic. First, every field carries a colon, so a keyword can never read as a bare value. Second, field names come from a fixed set — `basis`, `changes`, `columns`, `missing`, `overlap`, `rows`, `type` — and do not vary with what they describe. So the format writes `table_key(["id"], basis: guessed, overlap: 0.67)` rather than putting the basis in the name position.

A `pair` always reads old to new. Its sides can be names, positions, or one position and a list of positions. A `quoted` value is a JSON string, so any column name can be spelled exactly. That includes a name that holds a comma, a bracket, an arrow, or a newline. A `word` is an unquoted identifier. It is used for enumerated values, such as the `declared` in `basis: declared`, and for names that need nothing more.

In every line the format writes, every argument after the first is a field, with one exception: a `col_edit()` line may lead with several names, one claim attaching to each, because that is the shape a grouped column edit prints. A bare word in the claim position reads as a name: `col_edit(values)` is a column called `values`. A reader must not need the vocabulary to see that.

Both spellings are legal for a name, and the writer chooses by one rule. A name of ASCII letters, digits, and underscores that does not start with a digit is written as a `word`. Every other name is `quoted`. A leading digit is excluded because `value` also admits numbers, and a column called `2024` must not arrive looking like one. The rule is narrower than what a reader can safely accept unquoted, and that is deliberate. The rule must be one a reader can apply in their head. Then quotes say that a name has something in it worth noticing, rather than being punctuation to read past on every line. To quote a name that did not need it costs two characters. To leave a name bare that needed quotes costs a name the grammar cannot read back.

The grammar is written down because the format is not only an output. Hints let a user assert what reconciliation cannot work out, and hints use this same notation. A user who resolves an ambiguity reads the operation they want on their screen, and a generated hint has one grammar to target rather than two. Only a small subset is ever supplied: a kind applied to a name, or to a pair of names. But a format with one irregular verb gives every reader a permanent special case. That is why the two earlier exceptions were removed rather than documented.

A printed line must therefore read back as the hint it looks like. Printed lines carry more than a claim: the format writes both `col_rename(a -> b, basis: exact)` and `col_edit(price, changes: 3)`. So a hint's claim is its leading names — one for most kinds, several for a grouped `col_edit(a, b, ...)`, whose claim attaches to each name as if each had been written alone. Every argument after the claim is detail about the operation, not part of the assertion, and it is ignored. None of that detail is the user's to assert in any case. To supply a basis does not establish one — it makes the identity `hinted`. Ignored is not unchecked: every argument after the claim must be a field, so `col_rename(a -> b, c -> d)` is refused rather than read as its first half, and a name appearing once the detail has begun is refused with it. That check is one rule with no vocabulary in it, which is what every detail being a field buys. The round trip is therefore a property of every printed line whose operation is one of the four hint kinds. It is not a property of the whole format, and it is not meant to become one. `table_key()` and the row operations describe what the data is, not an identity a user can assert, and they are rejected as hints by kind.

This vocabulary lets one physical change be described by more than one possible semantic change. Here are a few examples of such ambiguities:

* `row_edit()` vs `col_edit()`: A rectangular edit can be represented either way. By default, we pick the most parsimonious description in the minimum-description-length sense: each candidate edit is priced by the bits needed to state it — naming the row or column, plus its changed columns or rows among the possibilities — and the cheapest covering set wins. A sparse systematic change stays a `col_edit()` even across thousands of rows; a dense rectangle flips to `row_edit()`s even when it spans several columns.
* `col_drop(a)` + `col_add(b)` vs `col_rename(a, b)`: If column `a` is dropped, column `b` is added, and their values are identical, we can assume that `a` was renamed to `b`.
* `col_drop(a)` + `col_add(b)` vs `col_rename(a, b)` + `col_edit(b)`: If an old/new column pair has no perfect match, the change can be a deletion plus a genuinely new column, or a rename followed by modification. The second is relatively rare, so we prefer the first unless fewer than 10% of the values differ.
* `col_edit([a, b])` vs `col_rename([a, b], [b, a])`: If both `a` and `b` are heavily edited, the true change can be a swap.
* `row_add()` vs `row_fanout()`: If a key that identifies one row in `old` identifies multiple rows in `new`, a fanout represents the change more usefully than a collection of additions does. A join gone wrong is a common cause.

We resolve these ambiguities during reconciliation, described next. Reconciliation accepts optional column hints (`col_add()`, `col_drop()`, `col_edit()`, or `col_rename()`) from the command line or the UI. Hints never manufacture a change. We ignore and report any hint whose target is missing, contradictory, or unchanged.

# Reconciliation

Reconciliation takes two datasets and produces a candidate set of semantic changes to display to the user. When only rows or only columns changed, this is reasonably straightforward. A stable set of columns lets us match rows, and a stable set of rows lets us match columns. When both changed, the two problems become interdependent. For example, suppose a key was renamed (first observed as `col_drop()` and `col_add()`) and the rows were reordered. We need the key to align the rows, but we need aligned rows to recognize the renamed key.

Smaller commits reduce this problem, but we cannot rely on best practices. We also do not try to untangle the diff with a sufficiently expensive algorithm. Instead, we ask the user to provide some hints. They work as follows:

* `col_rename()` is applied before we resolve keys, so we can match rows even if key column names have changed.
* `col_add()` and `col_drop()` remove columns from rename inference. This improves performance and prevents false matches.
* `col_edit()` stops us from reading the column as part of a swap, and it makes the display of value changes simpler. Any hinted identity has the same effect. Every other exclusion from swap inference concerns a default that reconciliation chose, and better evidence can override a default. A hint is an instruction, and inference does not overrule an instruction.

With those preliminaries in place, we can outline the full reconciliation process:

1. Normalize schemas.
2. Process initial hints.
3. Resolve row keys.
4. Match rows, including duplicate-key groups.
5. Create aligned datasets for comparison.
6. Infer column renames.
7. Infer column swaps.
8. Determine row and column reordering.
9. Determine value changes.
10. Reconsider the key once, when the evidence warrants, rerunning steps 4–9 over the replacement.

## Computation budgets

Four stages have a worst case that is not linear in the input. Key guessing searches column combinations, rename inference examines candidate pairs, swap inference measures crossings, and edit summarization runs a maximum flow. Each runs under a counted budget, so the whole pipeline is predictably bounded. Every budget is a count of deterministic work: pair examinations spent, rows examined, rows sampled, or changed cells admitted to the exact cover. A budget is never elapsed time, because elapsed time makes the output depend on the machine. The counts are consumed in a deterministic order. The set of examinations that fit under a budget is therefore a pure function of the input and options, and repeated runs of a given build stay the same whether the budgets bind or not.

An examination is charged what it actually reads: the matched rows for an exact verification or an informativeness measurement, or the sample for a sampled measurement. It is charged once. Every answer about a pair is memoized, so a repeated question costs nothing. Exhaustion is sticky: the first charge the remainder cannot fund kills the meter. The stranded candidates are therefore always one tail of the deterministic examination order, which is what the partial-result arguments below lean on. With variable charges, a large examination can fail while a later small one still fits, and that scatters the stranded set. A zero-cost charge always succeeds, so empty inputs can never exhaust anything.

The budgets live on `DiffOptions`, with benchmark-tuned defaults chosen so that ordinary inputs never bind them. The CLI does not expose them yet. That is a UI decision, and the queue defers it.

`agreement_rows` (4096) caps the matched rows that approximate rename and swap inference measure over. `rename_pairs` and `swap_pairs` bound the pair examinations each search can spend: one unit is one first-time value-level question about a candidate pair — a verification, an informativeness measurement, or a sampled agreement measurement — and a memoized answer charges nothing. They default to a fixed number of examinations per column of the wider side, because the candidate matrices these searches face grow with the schema rather than with the rows, and within each stage a question's row cost is flat — full matched rows for the exact stage's questions, the sample for every approximate or crossing one — so the examination count is the search's real degree of freedom. No examination reads more than the matched rows, so "each bounded stage does at most a constant multiple of the work of reading the table" still holds by construction, at every size and shape, on every machine. One meter spans the two searches, in pipeline order: rename inference draws on `rename_pairs`, and whatever it leaves unspent joins `swap_pairs`' allowance, so the two stages' total is bounded but shared, and the common table with nothing renamed hands its whole rename allowance to the swap enumeration. An earlier form (2026-08-06) denominated these two budgets in rows, charging each examination the rows it read; the 2026-08-11 review of that design (issue #31) found the row factor cancelled out of every full-row examination, leaving a per-column pair budget in disguise, and made completion depend on the table's height where the search's need does not — a fully swapped hundred-column table exhausted at 1,000 rows and completed at 100,000, because sampled examinations grew cheap against a purse that grew with the rows. The per-column form funds the same search depth at every height. An absolute `PairBudget::Pairs` form remains for tests and embedders.

`summary_cells` (10 000) stays an absolute count. It caps the changed cells the summary's exact minimum-weight cover is computed over. Its rationale is the reader's fading interest in cell-level minimality, which does not scale with the input.

Key guessing runs under three bounds of its own, described with the search in the guessed-key section: `key_width` (4) defines the space, and `key_rows` (2 per input cell, floored at 65 536) and `key_candidates` (4096) meter the work of covering it. The width is a definition rather than a budget, on `agreement_rows`' precedent — completing the lattice under the cap is a complete search of the promised space and reports nothing. The row budget resolves against the input's own cells, because guessing runs before any rows are matched, and it keeps a floor because the lattice's cost scales with column combinations where cells scale with rows: without one, a small wide table would be refused a search that costs almost nothing in absolute terms. The absolute `RowBudget::Rows` form has no floor, so tests can meter to the row.

The default multiples — 20 examinations per column for each stage — draw the funded search's scope deliberately (owner decision, 2026-08-11): roughly a twenty-column rename-and-modify matrix (a k-column matrix needs k² measurements against 20k funded), and through the shared meter roughly an eighty-column full exchange (about k²/2 crossings against an idle rename stage's 40k). The measured rule the grid confirms is that no non-adversarial scenario reports an incomplete stage at any point; the hundred-column adversaries, which the earlier budgets funded at some sizes, now exhaust into their conservative partial results everywhere, and the ten-column constant-column collision adversary does so past the sample size, its exact stage plus sampled re-measure needing about 30 per column. Those are accepted losses, recorded with the baseline in `benches/README.md`: a reader's interest in a hundred simultaneously rewritten columns fades before the quadratic search pays off, which is `summary_cells`' own argument.

`agreement_rows` has a heuristic floor as well as a cost ceiling, recorded here so it is not tuned away. Observed agreement is a proportion whose sampling error is at most $1/(2\sqrt{n})$: under 0.8% at 4096 rows against a 90% bar, where 1000 rows leave about 1.6%. The uncertainty of $\kappa$ depends on both estimated frequency distributions, and this bound covers it only indicatively. The bottom-$k$-by-hash selection stands in for a uniform random sample only insofar as the hash spreads canonical key bytes uniformly. Benchmarks can raise the sample for speed, but they must not push it much lower.

When the matched rows exceed `agreement_rows`, the sample is the matched pairs with the smallest xxh3 digests of their canonicalized key values. Ties break by position in the matching, which is old-row order. Hashing the key rather than the position keeps the selection a pure function of the input. It also means the same logical rows are sampled across reconsideration's two passes when the key survives. To complete inference over the sample is not budget exhaustion, and it reports nothing. Exact rename inference never samples. Its basis asserts agreement in every matched row, and a sampled "exact" claims what was not checked.

A budget changes when the answer arrives, not whether it is valid. Each stage exhausts into its own conservative partial result, described in its section below. The diff names the stages that were cut short in `Diff::incomplete`, in the fixed order key guess, renames, swaps, summary, which is the pipeline's own order. The human format writes one zero-argument line per entry in the problems block — `incomplete_key_guess()`, `incomplete_renames()`, `incomplete_swaps()`, `incomplete_summary()` — after the key problems and before the hint issues, which follows the block's story order. The lines take no arguments, on `table_regenerate()`'s precedent, and any measurement detail stays in the model. Like the table and key operations, they are not hint kinds and are rejected as hints by kind. Each pass of reconsideration runs under fresh counters, so a bounded first pass cannot starve the second. The diff reports the incompleteness of the pass it kept.

The work outside the budgets is deliberately unbudgeted. Its cost is linear or nearly so, and it is recorded here (2026-08-06):

* Input canonicalization, key validation, and row matching are linear passes over columns and rows. Each side's key tuples are held flat and sequence-hashed exactly once, at resolution. Index bucketing, row matching, and sample selection all read those stored digests rather than re-hash. Key guessing's preparation — one canonical projection, digest, and duplicate index per identified column per side — is the same kind of linear pass; the search above it is budgeted as described in the guessed-key section.
* Projection construction behind inference is lazy and per-piece. A sampled measurement takes the sampled rows out of the column and canonicalizes only those. A column's digest streams off the arrow array with no projection at all. The full projection and its frequency counts are each built when a full-row question first asks, at most once per column, inference comparing within one type and so admitting exactly one plan per column. Full projections therefore cost linear in cells, and sampled ones cost only the sample.
* The exact stage's digest join is one hash lookup per (drop, partner plan). Swap inference's rewritten filter asks one sampled question per eligible identity, and a narrow one — only whether the pair's own ends agree in fewer than half the sampled rows, which an admitted same-type pair answers natively off the arrow columns, with no projection and no frequency counts. Cross-type and opaque pairs fall back to the sampled projection, still without the counts. The narrowness is load-bearing (2026-08-12, issue #41): the full sampled measurement's per-column constant — a canonical projection plus two frequency maps, buying an expected-agreement count the filter never reads — dominated the whole pipeline at thousands of columns, where the filter performs one measurement per column.
* Cell comparison is linear in identities times matched rows. It is never sampled or bounded, because the complete cell-level diff is a retained invariant. For cleanly-arguable same-type pairs it compares natively, without materializing canonical values, as do the exact stage's verifications and full-row measurements.
* The ordering analysis is linearithmic.
* Value hashing streams its fixed byte encoding into the hasher without allocating per value. The internal hash maps on these paths use cheap deterministic hashers rather than std's SipHash. That is safe because every lookup confirms real equality, and no such map's iteration order reaches output.

Bounding key guessing was once deferred on the benchmark evidence of its single-column form. The compound search superseded that: a combination lattice has a worst case no linearity argument covers, so key guessing now runs under the counted bounds above.

## Column identity model

Column identity is a partial bijection $I \subseteq C_{old} \times C_{new}$: each old column and each new column appears in at most one pair. Paired key components and accepted rename hints reserve identities first. Remaining same-named columns receive provisional identities. Exact or approximate rename inference then adds identities between unmatched columns.

Swap inference atomically replaces two provisional same-name identities. For example, `old.a` → `new.a` and `old.b` → `new.b` become `old.a` → `new.b` and `old.b` → `new.a`. Because identity is a bipartite coordinate map rather than a name-to-name graph, this is not considered a rename cycle. Any hint or inference that reuses an old or new endpoint is contradictory or ambiguous, and it cannot mutate the map.

An unmatched old column is a drop, and an unmatched new column is an addition. A rename is derived whenever the schema names at the ends of a final identity differ. Type changes, edits, cell coordinates, and column-order analysis attach to the final identity. The structured diff stores the complete final bijection in `columns.identities` using collapsed coordinates.

Each identity also records the basis on which it was established: `declared` for a component of the declared key, `hinted` for an accepted `col_rename()`, `name` where both files call the column the same thing, `exact` and `approximate` for the two inference stages, and `swapped` for an exchange. The basis is recorded rather than re-derived, and stages ask it rather than reconstruct it. A provisional same-name identity, which is what swap inference consumes, is exactly an identity whose basis is `name`. Where a stage claims an identity another stage already holds, the basis is the first claimer's. That ranks the sources by the order they claim in, rather than by a rule stated anywhere.

The human format shows the basis on every `col_rename()` line. Two of the ways of reaching an identity are certainties, the rest are judgements, and without the field the line reads the same either way. A `name` identity produces no line, because it is not a rename. Nothing else carries the field: the operations below a rename are about an identity the rename line has already accounted for. Agreement statistics are deliberately not reported. The thresholds put every accepted rename above nine in ten, so `approximate` already says what a number would. A guessed key's `overlap` is not a precedent for the other reading. It says how much of the data the key accounts for, which the basis does not imply.

Key membership is recorded separately, and it cannot be derived from the basis. A key column can be identified by a declared component, by a hint that renamed it, by its name where the key was guessed, or by an inferred identity where reconsideration's second guess built on what pass one learned.

## Schema normalization

### Schema comparison

Before schema normalization, we validate that each input has unique top-level column names. Name equality is exact and case-sensitive, with no Unicode normalization. If duplicates exist, we reject the comparison and report every duplicated name, its side (`old` or `new`), and its one-based column positions. This is a fatal input error rather than an unresolved reconciliation issue, because names are used by the CLI, hints, keys, schema matching, and result interpretation. Nested field names are outside this check because nested columns are not supported by the MVP.

We first compare the two schemas, recording column additions, removals, reorderings, and type changes. Schema additions and removals recorded at this stage are provisional. If later reconciliation establishes an identity between a removed and added column, the structured diff replaces those provisional operations with the semantic rename. It does not retain redundant drop/add operations. The original schemas remain available if a consumer needs to reconstruct the initial syntactic comparison.

We preserve source-type differences for display: normalization does not erase a type change merely because values remain equal. Type and value changes are determined independently. For example, a double-typed column of whole numbers converted to an integer column produces a type-only `col_edit()` when all normalized values compare equal. It does not produce changed cells.

### Normalized types

For value comparison, we normalize the source types to a smaller set of flexible types:

| Normalized type | Source types |
|---|---|
| `boolean` | Booleans |
| `int64` | Integers that fit in a signed 64-bit integer |
| `double` | Floating-point numbers and other real numbers that can be represented as doubles |
| `string` | Strings, factors, categoricals, dictionaries, and enums, using their logical values rather than their underlying codes |
| `timestamp` | Timestamps of every unit, *aware* (carrying a timezone) or *naive* (carrying none) |
| `date` | `Date32` and `Date64` calendar dates |
| `decimal` | `Decimal128` and `Decimal256` of every precision and scale, negative scale included |
| `opaque` | Everything else the canonical row encoding can represent, compared only against its identical source type |

The three promoted families compare semantically, by the matrix below. Their canonical forms are chosen so that no conversion can overflow, rather than so that overflow is checked. Every temporal value of every unit canonicalizes to nanoseconds held in an `i128`: an aware timestamp's UTC epoch offset, a naive one's wall-clock reading, or a date's midnight-based value. Every decimal and finite double canonicalizes to the exact rational m · 2ᵃ · 5ᵇ, with m coprime to 10 and held in an `i256`. The exponents are kept beside the mantissa rather than multiplied out. Equality of canonical values is value equality, exactly, and no comparison ever passes through a lossy representation.

Awareness divides the timestamp type. An aware timestamp names an instant. Arrow stores its value as a UTC epoch offset, and the timezone string is presentation metadata, which is what grounds cross-timezone comparison. A naive timestamp names a calendar reading. No rule relates the two without assuming the writer's timezone, so no rule does. If a future step wants that assumption, it must arrive as a declared hint, not a default.

Source types outside these categories are *opaque*. A type is admitted whenever the canonical row encoding can represent it — durations, times of day, intervals, binary, lists, structs, and more — and it normalizes to `opaque`. Admission is probed against the encoder rather than listed here, so the admitted set grows with the encoding. What the encoder refuses (unions and a few other exotics) remains a fatal `UnsupportedColumn`. An opaque column is comparable only against its *identical* source type, unit and parameters included. Its values canonicalize to their row-format bytes, and they are equal exactly when the values are. Nulls are taken out before encoding, so the null rules below stay uniform. The encoding hydrates dictionaries to their underlying values, so two files that intern the same values differently still compare equal. That property is load-bearing and pinned by a test.

Two of the opaque leavings are decisions rather than omissions, recorded here (2026-08-03) so neither is re-proposed as an oversight. First, local times, durations, and intervals keep identical-type-only comparison. Exact cross-unit rules exist for the first two, but no fixture demands them, and the owner judged the temporal issue closed without them. Second, a dictionary-wrapped promoted type (`Dictionary(_, Timestamp(...))` and kin) stays opaque. Hydration into its family's domain is mechanical, but it is better done on a demonstrated need.

Within the four normalized types, every pair is comparable. Outside them, incomparable pairs exist, and the line falls where the two kinds of claim divide. *Identity* does not require comparability. A same-named pair, an asserted rename, or a declared component whose types have no comparison plan is still one column, because identity is a claim about what the column is, not about what its values can be measured against. What incomparability removes is the value story. Such a pair's values are never compared: not claimed changed, and not claimed equal. Its report is a type-only `col_edit()`, and its cells appear nowhere — no `changes:` count, no changed-cell coordinates, no contribution to edit summarization or change mass. *Everything that needs values* does require a plan. An incomparable pair cannot be a key, cannot be guessed, and is never proposed by rename inference, which has no evidence to propose it on. (An earlier revision read an incomparable same-name pair as a drop and an addition. The owner reversed that: the same name is better evidence about identity than incomparability is against it, and drop-plus-add asserted two events where one column stood.)

An aware timestamp beside a naive one is now the canonical incomparable pair: one column whose type changed, values uncompared, never wrongly equal and never wrongly changed. A date beside an aware timestamp is refused the same way, because a date's midnight has no timezone to happen in. A date beside a *naive* timestamp compares by the midnight rule below.

### Comparison semantics

The comparison matrix is:

| Normalized type pair | Comparison |
|---|---|
| `boolean` ↔ `boolean` | Exact |
| `int64` ↔ `int64` | Exact |
| `double` ↔ `double` | Exact. All `NaN` values agree, and signed zeros agree |
| `string` ↔ `string` | Exact bytes |
| `int64` ↔ `double` | Equal only when the double represents the integer exactly |
| `boolean` ↔ `int64` | `true` is `1` and `false` is `0`, exactly |
| `boolean` ↔ `double` | `true` is `1` and `false` is `0`, exactly |
| `string` ↔ `boolean` | Parse with `bool::from_str`, then compare exactly |
| `string` ↔ `int64` | Parse with the exact integral parser, then compare exactly |
| `string` ↔ `double` | Parse with `f64::from_str`, then compare exactly |
| `timestamp` ↔ `timestamp` | Equal instants (aware) or equal wall-clock readings (naive), exactly, across units and timezone strings. Awareness is never crossed |
| `date` ↔ `date` | Equal values across `Date32` and `Date64`. A non-midnight `Date64` equals no `Date32` |
| `date` ↔ naive `timestamp` | Equal when the timestamp is exactly the midnight beginning the date's day |
| `decimal` ↔ `decimal` | Equal values, exactly, across precision, scale, and 128/256 width |
| `decimal` ↔ `int64` | Equal when the decimal is exactly that integer |
| `decimal` ↔ `double` | Equal when the two exact values coincide, never through floating point |
| `string` ↔ `date` | Parse the ISO 8601 calendar date, then compare exactly |
| `string` ↔ naive `timestamp` | Parse the ISO 8601 unzoned date-time, then compare exactly |
| `string` ↔ aware `timestamp` | Parse the ISO 8601 instant, offset required, normalized to UTC |
| `string` ↔ `decimal` | Parse the exact numeric grammar to a rational, then compare exactly |

The pairs the matrix does not name have no plan: aware ↔ naive and date ↔ aware `timestamp` for the reasons above, `boolean` against every promoted type, and `int64` and `double` against every temporal type. The midnight rule is the one promoted pair where "the same value" needed a convention. Midnight was chosen over refusal because a date column retyped to a timestamp lands at exact midnight in every common writer, so the rule recovers the retype the way the 0/1 rule recovers boolean ones. The rule is strict — one nanosecond past midnight is unequal. And it pairs with the *naive* timestamp only, where midnight is a calendar fact rather than a timezone assumption.

The boolean rows are encoding equality, not truthiness. `2` and `-1` equal neither boolean, which mirrors the int64 ↔ double rule, and the 0/1 encoding is the one real writers emit when a boolean column is retyped. The matrix has no incompatible row — every pair of normalized types compares. That is why a retyped boolean column is an ordinary `col_edit()` rather than a failure, and why two such columns whose contents were exchanged are an ordinary swap.

Comparison is defined per column pair, and the pairwise definitions do not compose into one equality. `"true"` equals `true`, and `true` equals `1`, but `"true"` does not equal `1`, because the string ↔ int64 parser reads digits. `"1"` equals `1`, and `1` equals `true`, but `"1"` does not equal `true`, because `bool::from_str` reads words. No stage ever chains comparisons across pairs, so the triangles are harmless. They are also deliberate: each string domain parses by its partner column's spelling rules, and that is the whole of the definition. Broadening boolean string parsing to accept `"1"`/`"0"` was considered as a patch and rejected (2026-08-03). It closes one triangle while the other has no coherent fix at all, and it reads genuine digit strings as booleans in columns where `"1"` means one. Do not re-propose it.

Null/null agrees across every pair of normalized types, while null/present disagrees. All `NaN` values agree with one another but are distinct from null. Positive and negative zero agree. Both null and `NaN` invalidate keys. Elsewhere they take part in hashing, agreement, and frequency calculations as distinct categories.

An `opaque` column pairs with its identical source type and nothing else. The pair compares exactly, by canonical bytes.

The promoted comparisons introduce new equality triangles. A date equals its midnight naive timestamp and equals its ISO string, while the string does not equal the timestamp — each pair compares under its own domain. The non-composition reasoning above covers them: no stage chains comparisons across pairs, so the triangles are deliberate and pinned rather than surprising.

### String parsing

String parsing is locale-independent, case-sensitive except where Rust specifies otherwise, and does not trim whitespace. Boolean strings use `bool::from_str`. Floating-point strings use `f64::from_str`, including its `NaN` and infinity spellings.

Strings parse against the temporal types under one explicitly selected ISO 8601 profile per partner category, following the rule that each string domain parses by its partner column's spelling. Against a date: the extended calendar date `YYYY-MM-DD`. Against a naive timestamp: the unzoned date-time `YYYY-MM-DDTHH:MM:SS`, with an optional fraction of one to nine digits. Against an aware timestamp: the same date-time with a *required* `Z` or `±HH:MM` offset, normalized to UTC. Selection by partner keeps the awareness line honest in string form: an offset is required exactly where the column names instants, and refused exactly where it does not. A date-only string beside a timestamp column is a mismatch rather than an implicit midnight, because the midnight rule is about typed dates, not a reading of absent text. Parsing is strict in the manner of the numeric parsers: extended format only, uppercase `T` and `Z`, four-digit years, real calendar dates with leap years honored, seconds `00`–`59`, and offsets within ±14:00 with the minutes zero at that boundary. There are no lowercase designators, and no `-00:00`, which ISO 8601 does not define and RFC 3339 defines as precisely not an instant.

Decimal strings parse under the exact numeric grammar the integer and double domains already use: sign, digits, optional single fraction, optional exponent. The string is read into an exact rational rather than through an `i64` or a float, so `"1.50"` equals the decimal 1.5 and `"1e2"` equals 100. A decimal has no `NaN` or infinity, so those spellings do not parse. Trailing zeros strip before accumulation, so every value a decimal column can hold is reachable. A string with more significant digits than any decimal holds is a mismatch.

Integer strings normally use `i64::from_str`. We also accept `[+-]?[0-9]+(\.[0-9]*)?([eE][+-]?[0-9]+)?` when the exact value is integral and fits in `int64`. Thus `"1"`, `"1.0"`, and `"1e0"` equal integer `1`, while `"1.5"` and out-of-range values fail. This parser uses checked integer arithmetic and never converts through floating point.

Thousands separators, underscores, currency symbols, locale-specific forms, and surrounding whitespace are invalid. A parse failure is a mismatch, not an error. Parsed values are cached, which keeps the work linear per string column. A successful string-to-typed comparison preserves column identity while the source-type change remains visible.

## Empty inputs

Row emptiness and schema emptiness are independent. We always compare schemas normally, regardless of row count. A column is added or dropped only when it is absent from the corresponding schema.

If `old` has zero rows, every new row is a `row_add()`. If `new` has zero rows, every old row is a `row_drop()`. If both have zero rows, there are no row events or cell changes. Key uniqueness on an empty side is vacuously true, although declared key columns must still exist. No key can be guessed when either side is empty, because there are no shared values.

With no matched rows, value-based rename and swap inference are skipped as described below. Column order can still be determined from resolved schema identities. The cell diff and row/column edit summary are empty.

## One-sided diffs

A dataset's history contains additions and deletions of whole files, and those have no other side to compare against. Absence is spelled, not synthesized. The reserved path `:missing` names the absent side in its ordinary argument position: `data-diff :missing new.parquet` for an added file, and `data-diff old.parquet :missing` for a removed one. This follows `:row`'s precedent for names the tool reserves rather than looks up. The token is recognized only as the exact bare argument, so a real file named `:missing` is still reachable as `./:missing`; on Windows, which forbids `:` in file names, the collision cannot arise at all. An empty table is deliberately not a spelling of absence. It is a file that exists with nothing in it, and the empty-inputs section above gives it real semantics that absence must not share. The null device is not accepted either. An alias from `/dev/null` to `:missing` eases use as a git difftool, and it can be added when that integration is pursued.

In the library, the two situations are two entry points, `diff_added` and `diff_removed`, rather than an optional pair of tables, which makes comparing nothing to nothing representable. Both return a `OneSidedDiff` that holds the side that exists, the schema as input validation describes it, and the row count. The schema gets the same validation either side of a two-sided comparison gets. Nothing else is held, because nothing else is known. No reconciliation ran, so to hold a key, an identity map, or a cell set is to claim one did. The count is a count rather than positions, because the positions of a wholly one-sided file are `1..=n` by construction.

The rendering is a table-level headline, `table_add(rows: 3)` or `table_drop(rows: 3)`, followed by one `col_add()` or `col_drop()` line per column, in file order. The headline plays the role the key line plays in a two-sided diff: context that orients everything under it. Everything further is withheld as enumeration without information, because every row of a one-sided file is added or dropped by the file being one-sided. `rows` is its own field rather than a reuse of `changes`, whose meaning is a cell count everywhere it appears. It is omitted at zero, which follows the rule that every count the format writes is positive. The column lines carry no types, because their two-sided counterparts carry none, and one vocabulary line must not have two shapes. The types stay in the model's schema for a consumer that wants them. Like `table_key()` and the row operations, the table operations are not hint kinds and are rejected as hints by kind.

At the command line, two combinations are refused as faults in the instruction, fatal before anything is read. Both sides `:missing` asks no answerable question. A `--key` or hint beside a missing side instructs a reconciliation that cannot run.

## Initial hint processing

We parse and normalize all column hints before we apply them. Identical duplicate hints collapse to one. We reject hints whose referenced old or new columns do not exist. The remaining hints make claims against the identity bijection:

* `col_rename(old, new)` claims both endpoints as one identity.
* `col_drop(old)` reserves the old endpoint as unmatched.
* `col_add(new)` reserves the new endpoint as unmatched.
* `col_edit(identity)` attaches to an identity established by other hints or reconciliation rather than reserving a new endpoint.

We detect conflicts across the complete hint set before we mutate the identity map. Conflicts include one old column renamed to multiple new columns, multiple old columns renamed to one new column, an old endpoint both renamed and dropped, a new endpoint both renamed and added, and an edit that refers to an identity contradicted by add/drop claims. For each connected group of conflicting hints, we reject every hint in the group rather than let input order determine a winner. Independent valid hints still apply.

Valid rename identities are applied before key resolution. Valid add/drop reservations later remove their endpoints from rename-inference candidates. A `col_add(new.b)` plus `col_drop(old.a)` is not contradictory: together they explicitly choose replacement rather than rename. Edit hints are validated after schema and cell changes are known, and they can coexist with renames. If an edited identity has neither a type nor a value change, we ignore the hint.

Hint problems use stable issue kinds: `hint_missing_target`, `contradictory_hints`, `hint_no_change`, and `hint_unresolved_identity`. There is no incompatible-types kind. A rename hint asserts identity, and identity does not require comparability. An asserted pair without a comparison plan reports its type change and nothing else, exactly as a same-named pair does. A valid rename hint establishes identity, but it does not assert that the column's type or values are unchanged.

## Key resolution

We resolve a stable row identifier from a declared key, a guessed key, or finally row position.

### Key comparison

Key columns do not need identical source or normalized types, but every old/new key-column pair must have a comparison plan — which an opaque column has only against its identical type. For a compound key, reconciliation constructs one plan per corresponding column pair and hashes the tuple of canonicalized components. An incomparable pair invalidates a declared key with reason `incompatible_types`: a key matches rows by value, and there are no comparable values to match by. The identity the component asserted survives the rejection like any other, with a type change for its whole story.

Missing values and `NaN` invalidate the key. Uniqueness is checked independently on each side, after these cross-side comparison plans canonicalize the values. This makes sure that values such as string `"1.0"` and integer `1` do not create ambiguous row identities.

A string that cannot be parsed under its comparison plan remains a distinct, tagged string value. It cannot match a typed value on the other side, but it does not by itself invalidate the key. It can therefore produce a dropped or added row. If multiple unparseable strings are byte-for-byte identical, they still violate uniqueness normally.

### Declared key

If the user supplies a key set, each component identifies an old/new column pair. A component with one name refers to that name on both sides. A component with two names can identify differently named key columns. The paired form establishes column identity before key validation, like a rename hint. Every referenced column must exist exactly once on its respective side, and no old or new column can occur in more than one component. We validate uniqueness in both `old` and `new` before we trust the key:

| Unique in `old` | Unique in `new` | Resolution |
|---|---|---|
| yes | yes | use the key as declared |
| yes | no | `new` has fanned out relative to `old` |
| no | --- | key is unreliable |

For the fanout case, let $K_o$ and $K_n$ be the sets of distinct key values in `old` and `new`, and define the affected-key rate as

$$
f = \frac{\left|\{k \in K_o \cap K_n : count_{new}(k) > 1\}\right|}
         {|K_o \cap K_n|}.
$$

We define $f = 0$ when there are no shared key values. We retain the declared key when $f \le 0.10$, and we treat the affected values as isolated `row_fanout()` groups. Otherwise, we treat the key as broken and continue to key guessing. Each affected key counts once, regardless of how many new rows it produces. New-only duplicated keys do not contribute, because they are additions rather than fanouts.

A `--key` string that cannot be read at all — an empty component, more than two names in one component, or a column claimed twice — is a fault in the instruction rather than in the data, and it remains fatal. Everything below that is a well-formed key that this pair of files cannot support: a component absent on one side, an incomparable type pair, two components that resolve onto one column, a null or `NaN`, duplication in `old`, or fanout above the limit. Each of these is recorded as a `key_invalid` rejection. Reconciliation then continues to key guessing and, if necessary, to row position. The fallback basis is recorded as `guessed` or `fallback`, and the rejection remains visible. A replacement key reruns validation and all downstream stages.

The rejection carries the one reason that stopped validation, not every reason that can apply. The reasons are not independent. The fanout rate is only defined once `old` is known unique, so a rate computed over a non-unique old side is a number that means nothing. The rejection's subject follows its reason. A component that fails to resolve fails on its own account, and the rejection names that component as the user spelled it. Uniqueness and fanout are properties of the whole tuple, so those rejections name the declared key entire.

A rejection is not an `Issue`. Every issue names the hints it concerns, and a rejected key concerns none, so it is recorded on the key itself.

Fanout is intentionally one-directional. A unique old row can be compared unambiguously with multiple new rows. But multiple old rows that map to one new row can represent aggregation, deduplication, or arbitrary pairing. We do not define reverse fanout. Duplication in `old` invalidates the key with reason `non_unique_old`, and reconciliation falls back.

### Guessed key

If no declared key survives, we guess with a bounded unique-column-combination search in the HyUCC family.

The pool is the identified, comparable column pairs whose values contain no null or `NaN` anywhere on either side. A key may not contain a missing value, so a column with one can take part in no candidate of any width and leaves before the search begins. A single-column candidate keeps the rules it has always had: unique in `old`, sharing at least one value, duplicated in `new` only under the same affected-key rate that admits a declared key. A wider candidate must be unique in **both** sides and share at least one tuple. The asymmetry is deliberate. For one column, bounded fanout is tolerated because a true key duplicated by a join is still the best evidence available; a combination has an alternative the single column lacks — one more component — so it is refused the allowance, and a guessed compound key is therefore incapable of fanout by construction rather than by a downstream check.

Candidates rank by evidence, then parsimony: most shared key tuples, then fewer columns, then freedom from fanout, then old-side column order. The fanout tie-break can only ever separate single columns, wider candidates being fanout-free by eligibility, so the single-column ranking is exactly what it was before combinations existed.

The search walks the column-combination lattice breadth-first, in deterministic order: widths ascending, combinations lexicographic by old-side column position. Uniqueness is validated on position lists — the row clusters still duplicated on a tuple — refined one column at a time, so a validation re-examines only the rows still duplicated, and the cost concentrates exactly where duplication does. Two prunes bound the space beyond the budgets. First, minimality: no superset of an eligible candidate is ever generated, because every shared wider tuple projects to a shared narrower one — a superset shares at most as many tuples and loses the fewer-columns tie-break, so it can never win. A unique-both-sides candidate sharing nothing is equally terminal, since its supersets can share nothing either. Second, agree sets, the search's row-based evidence in HyUCC's manner: a failed uniqueness validation records every pool column its first duplicate pair agrees on, and any later candidate inside that set is known non-unique on that side without reading a row. Only combinations that failed uniqueness on at least one side are extended, because one more column is exactly what can cure them.

The search runs under the three bounds recorded in the computation-budgets section. On row or candidate exhaustion, the best candidate already examined wins — the exhausted candidates are one deterministic tail of the enumeration, so the partial result is a pure function of the input — and the diff reports `incomplete_key_guess()`. The exhaustion travels with the key that resolution ends on, fallback included: a search cut short that found nothing still leaves a fallback whose story includes the candidates that went unexamined.

For each eligible candidate, let $m$ be the number of shared key tuples and report normalized overlap as

$$
r = \frac{m}{\min(n_o, n_n)},
$$

where $n_o$ and $n_n$ are the numbers of distinct key tuples on each side. Because `old` is unique, $n_o$ is its row count; for a compound candidate $n_n$ is the new row count too, and for a single column it is smaller exactly when `new` duplicates a value. The denominator does not depend on the candidate's shared count, so $r$ summarizes but does not affect selection. If either table is empty, $r$ is `null` and no guessed key is eligible.

### Row-position fallback

If no candidate key exists, we match by row position. Positional matching cannot distinguish a `row_edit()` from `row_drop()` + `row_add()`, and it represents reordering as many edits. But it provides an initial display. Guessed and fallback bases are visible and overrideable in the UI. An override reruns all downstream stages.

The key is synthesized rather than special-cased. Row positions are distinct, present, and comparable across sides, so they satisfy everything row matching assumes of a key. Positional matching is therefore the ordinary algorithm over those values, unique in `old` and incapable of fanout by construction. No stage below key resolution branches on the basis.

The same key can be asked for. `--key :row` declares it and records `declared` rather than `fallback`. That is the whole of the difference between the two: one was chosen, and the other was arrived at. The name is reserved rather than looked up. A bare name never begins with `:`. It is a whole key or none of one, so it cannot be compounded with a column. The key line names `:row` in its component list rather than showing an empty list, so `basis` keeps the meaning it has for every other key.

No stage is disabled under this basis, including rename and swap inference. Two files compared without a key are usually two versions of one file whose rows are in the same order. On that reading, positional matching is the right key rather than a degraded one. Where the rows are not in the same order, every stage that reads a matched row inherits the error: cells report widespread edits, and inference can identify two columns on coincidental agreement. The first error is loud and the second is quiet. The safeguards are the basis on the first line and, past a limit, the diff itself. A fallback diff that accounts more of the files as changed than unchanged is reported as a `table_regenerate()` rather than as edits, as described under key reconsideration.

One reading is built into that measure. Until the matched prefix says otherwise, a longer new file under the fallback is read as rows appended at the end. Appending preserves the position of every pre-existing row, so it is exactly the operation positional matching is right about, and the tail additions count for nothing against plausibility. The assumption is deliberately not symmetric. A shorter new file earns no truncation reading, because rows are usually deleted by filtering, from anywhere. The position shift that filtering causes is precisely the misreading the measure exists to catch.

### Key reconsideration

A key the tool chose — guessed or fallen back to — is a judgement, and the diff it produces is evidence about that judgement. After the first complete pass, the key is reconsidered **once**. There are two triggers, and either is sufficient:

* **A better key exists.** The guess reruns with the pass's final identity map, and it can find a winner that was invisible to the first resolution, because an inferred identity is now a candidate. This is how a renamed key column, invisible to guessing by name, is recovered. To evaluate the trigger *is* to run the second guess — except when the run is provably redundant. A guess is a pure function of the tables, the identities the map can show it, and the exclusions, and same-named pairs are visible to guessing with or without a map; so when pass one inferred no cross-name identity and retracted nothing, the second guess must return the first answer, and the trigger is evaluated for free. A candidate changes nothing when it does not qualify as a key on its own values, or when it does not outrank the incumbent under the ordinary shared-count ranking.
* **The diff is implausible.** A guessed key whose diff accounts more of the two files as changed than unchanged is retracted. It is recorded as a `key_retracted()` problem with reason `excessive_change` and excluded, and the guess reruns without it, landing on the next candidate or the fallback. Exclusion removes the exact column-set that was tried: a retracted compound's individual columns stay available to other combinations. Supersets of the retracted set stay ungenerated regardless, by the search's minimality pruning — fittingly, since a superset's matching is a subset of the condemned one and can only read as more of a rewrite. An implausible fallback has nothing below it to retract to, so it goes directly to regeneration reporting.

Implausibility is measured in cell mass, symmetric across sides. A dropped or added row contributes its whole width once. A changed matched cell exists in both files and contributes two. Fanout groups leave both counts: their own limit caps affected keys rather than rows, so to count their rows in the total, while nothing of them can appear in the changed mass, lets a large fanout dilute the ratio. The diff is implausible when the changed mass exceeds half of the total, in exact integer arithmetic, strict at the limit. The 50% threshold is a tunable implementation parameter, like the fanout limit. Under the fallback, added rows contribute nothing to the changed mass, per the appended-tail reading above, and dropped rows always count. Under a guessed key both count, because an addition there is a claim the key vouches for.

The second pass starts from the hint map plus exactly the identities the adopted key rests on, claimed with the basis pass one established for them. When that basis is `swapped`, the exchange's companion identity comes too, because swapped identities exist only in pairs. Everything else pass one inferred was derived from a matching that has just been set aside. It is re-derived over the new matching, or not at all. The adopted pair itself is re-validated by key resolution on its own values — presence, uniqueness, fanout — which is evidence independent of any matching.

Whatever the second pass produces is final, unconditionally. It was computed with strictly more information, and a ranking of the two passes needs a quality metric of its own. Its diff never triggers anything further. That is the once-only rule, held structurally as two straight-line passes rather than by a counter. Its backstop is regeneration reporting, not a third pass. A declared key is never reconsidered at all, `--key :row` included. It is the user's assertion, not the tool's to withdraw. For the same reason, a declared key's diff is never reported as a regeneration, however large.

A retraction is a problem, and it renders in the problems block, after any `key_invalid()` and before the hint issues. A run can therefore show the whole chain: a rejected declaration, a retracted guess, and the key that remains. A supersession — the first trigger replacing a guess or a fallback with a better-informed winner — renders nothing. Nothing went wrong, and the final key line with the rename beside it tells the story. The retraction's measurement stays in the model, as a rejection's detail does.

When the *final* diff is implausible and its basis is `guessed` or `fallback`, the structured diff records the mass, and the human format writes `table_regenerate()` in place of the row story. The row story is the row events, the value-only column edits, and the value counts of type-changed ones. All of those are conditional on a matching the tool has just declared untrustworthy. Everything derived from schemas and identities stays: the key line, renames with their bases, column adds, drops and order, and type-only edits. The line takes no arguments, and the measurement is in the model. Underneath, the complete cell-level diff, the summary, and every row event are still computed and retained. That keeps the result model's invariant that the evidence stays accessible.

## Row matching

### Classifying key groups

With a key in hand, we hash each row's key value on both sides. For a retained key, which is unique in `old`, we classify each key group in this order:

| Present in `old` | Number of rows in `new` | Result |
|---|---:|---|
| yes | 0 | one `row_drop()` |
| no | 1 or more | all corresponding rows are `row_add()` |
| yes | 1 | one-to-one matched row |
| yes | 2 or more | one `row_fanout()` group |

Side presence is checked before new-side multiplicity. A duplicated key can only be fanout when an old row exists to fan out from. Otherwise every new row in the group is an addition.

Added and dropped rows are atomic row events. Their cells are not emitted as changed cells, and they do not take part in row/column edit summarization. Likewise, added and dropped columns remain schema events, and they do not generate a changed cell for every matched row. The cell-level diff contains only comparisons between identified columns in matched or fanout-related rows.

### Fanout events

For a shared key duplicated in `new`, all new rows form one fanout group. Once column identities are resolved, we compare every identified non-key column between the old row and each new row.

A fanout event contains the old row coordinate, all new row coordinates, and its changed cell pairs. These cells remain inside the event, and they are excluded from the top-level cell set, edit summarization, and rename inference. Added and dropped columns remain schema operations. The fanout remains an event even when all comparable values are unchanged.

## Aligned matched rows

We create `old_matching` and `new_matching` from the one-to-one common rows. Matched pairs are ordered by their original position in `old`: `old_matching` contains each old row in that order, and `new_matching` contains its corresponding new row in the same position. The two tables are therefore aligned for column hashing and cell comparison, with no need for a total ordering over key values. Each entry retains both rows' original positions for output coordinates. Added, dropped, and fanout rows remain outside these tables.

## Rename inference

Next we resolve column identity by reading addition/removal or edit pairs as renames. Rename inference uses only the aligned, one-to-one matched rows. Fanout groups are excluded. A candidate pair must share one type: inference compares values in their own representation, and a pair whose types differ is never a candidate, however well a conversion would make them agree. Cross-type comparison is reserved for column edits — identities already established by a shared name, an asserted rename, or a declared key component — where the agreement it measures describes a column rather than inventing one. The restriction is also the cheap one: inference faces the whole candidate matrix, every drop against every added column, and a cross-type plan canonicalizes and parses where a same-type plan streams off the arrow array, so admitting cross-type candidates would price the search at its most expensive comparison. A dropped string column holding "10" against an added integer column holding 10 stays a drop and an addition. The user who finds that reading wrong has the inexpensive correction: assert `col_rename()` and the identity is established without any search, whereupon the pair compares cross-type as a column edit and the differences show. If there are no matched rows, we cannot infer renames from values. We then skip this step and leave the columns as additions and removals.

We first generate candidate lists of adds, drops, and edits. We exclude the endpoints reserved by valid add/drop hints and the identities protected by valid edit hints. Rename identities from initial hint processing have already been applied before key matching.

### Exact renames

A renamed column often keeps its position among its peers, so a positional pre-pass runs first. The drops are ranked by old position and the adds by new position, and only the same-rank pair is examined. A pair that agrees exactly and is informative is claimed on the spot, and both endpoints leave every later candidate structure. A table where every column was renamed in place — the commonest bulk rename — therefore resolves in one examination per column. The pre-pass also refines the tie-break: an informative exact tie prefers the positionally corresponding candidate before it falls back to column order.

The general pass finds its candidates by a digest join rather than a pairwise scan. Each remaining column is hashed over the matched rows, under the one plan it can take part in — its own type's identity plan — streamed straight off the arrow array with no canonical values materialized. Those digests are bit-identical by construction, because one encoding serves both producers. The verifications and informativeness measurements behind acceptance run natively the same way: they compare and count raw values whose equality classes provably match the canonical ones. After a column has answered two full-row questions, it materializes once, and every later pair reuses the projection. The choice is deterministic, and both paths provably give one answer. The added columns' digests are grouped into a map per plan, and each dropped column looks its own digest up. Discovery therefore costs one lookup per (drop, partner plan) instead of one comparison per pair.

Only genuinely digest-equal pairs are verified at value level, so a collision cannot invent a rename. Those verifications, together with the informativeness measurements behind acceptance, are what the `rename_pairs` budget pays for, one examination each. On exhaustion, pairs already claimed stay claimed, and every endpoint not yet resolved stays a drop or an addition. The uninformative-pair acceptance below is never made, because its whole-matrix evidence no longer exists. A mutually unique exact pair becomes a `col_rename()`. Ambiguous exact pairs are matched positionally and then in column order, and they remain overrideable. There is no minimum row-count requirement.

There is no information-content requirement either. Two columns that hold one repeated value — two all-null columns are the case worth naming — agree without that agreement narrowing anything down, and it is tempting to reject them for it. We do not. To report them as a drop and an addition asserts two changes where one accounts for the evidence, and we prefer the more parsimonious reading wherever both fit. Chance correction belongs to imperfect matches, which need some way to tell how much of their agreement was luck. Complete agreement does not.

Ambiguity is the exception, and it is the real content of the concern. When values cannot distinguish candidates, every constant column matches every other. To pair them in column order is then not a tie-break between indistinguishable answers — it chooses one relationship out of many equally good ones. We therefore accept an uninformative exact pair only when it is the only exact match available to both of its ends. Competing ones stay as additions and removals.

### Approximate renames

Among remaining pairs, approximate rename-and-modify inference measures over the deterministic key-hash sample described under computation budgets. It spends the same `rename_pairs` budget the exact stage draws on — the budget is a fact about rename inference, not about either half of it — and each first-time measurement is one examination. Candidate pairs are processed in deterministic endpoint groups, drop by drop in column order. First comes the drop's full row of candidates. Then, where exactly one qualifies, comes the qualifying add's full column, for the mutual-uniqueness check. We accept a rename only after we examine every candidate incident to both endpoints. If the budget is exhausted, completed groups remain accepted, and incomplete endpoints remain unresolved. To complete inference over the sample is not budget exhaustion.

All aligned pairs count, including null/null agreements and null/present disagreements. There is no minimum row count. A minimum of 20 aligned pairs was specified and then rejected, which is recorded here so that it is not reintroduced as an oversight. What a minimum buys is control over the variance of $\kappa$, which is a point estimate and knows nothing about sample size. Two unrelated boolean columns that agree in ten of eleven rows do clear these thresholds, and two fair coins do that about six times in a thousand. But to reach that in practice needs low-cardinality columns, a table of barely more than ten rows, and a candidate list long enough for a rare event to surface, and those seldom coincide. A minimum, meanwhile, withholds a correct rename from every small table.

Renames retain an implicit floor regardless, because $p_o > 0.9$ is strict. Below eleven aligned rows, an imperfect pair cannot exceed nine in ten at all, so approximate inference can only re-derive what exact inference has already settled.

For each compatible pair in the sample, let $p_o$ be the observed proportion of equal values. Raw agreement is less informative for low-cardinality columns, where unrelated columns can often agree by chance, so we also calculate the expected agreement from the two columns' value frequencies:

$$
p_e = \sum_v p_{old}(v) p_{new}(v)
$$

Both frequency distributions are calculated over the same deterministic sample used for $p_o$, using the candidate pair's comparison plan and the missing-value rules above.

We then calculate chance-corrected agreement:

$$
\kappa = \frac{p_o - p_e}{1 - p_e}
$$

A pair is a candidate if $p_o > 0.9$ and $\kappa > 0.8$. If $p_e = 1$, $\kappa$ is undefined and the pair is rejected. These thresholds are deliberately conservative and tunable.

We accept only mutually unique candidates. Overlapping candidates remain for the user. We do not invoke a complex assignment algorithm.

## Swap inference

We test whether two heavily edited same-name columns were swapped. Columns `a` and `b` form a candidate when both same-name pairs have $p_o < 0.5$, both cross-pairs have identical source types, and each cross-pair has $p_o > 0.9$ and $\kappa > 0.8$. A same-name pair with no comparison plan counts as rewritten vacuously, because columns of incomparable types certainly do not hold each other's values under their own names. That is how an exchange that also traded two columns' types is recovered: the same-name pairs cannot be measured, but the crossings are identical-typed and can be.

The type requirement is rename inference's own, and the reasons are the same two: neither stage infers an identity from cross-type agreement, which is evidence read through a conversion and is reserved for column edits, where a name, a hint, or the key has already established what the column is; and both stages face a candidate matrix, where the cross-type comparison is the expensive one. An exchange evidenced by values compared in their own representation is the cleaner claim, and a swap therefore never carries a type change. Columns that were both exchanged and retyped remain two `col_edit()` events, which describes them truthfully if less specifically. As with renames, the user who knows the exchange happened can assert it with two `col_rename()` hints and get the cross-type comparison as column edits.

Rename inference consumes unmatched columns and produces identities. A swap consumes two identities and exchanges their ends. The two therefore cannot interact. An added column and a dropped column never share a name, because schema normalization matches equal names first. An identity established by rename inference is therefore never a same-name identity, and it can never be a swap candidate. That both stages express their result as a `col_rename()` is a fact about the vocabulary, not about what they consume.

Agreement, missing values, parsing, deterministic sampling, and expected agreement use the same rules as approximate rename inference, including the absence of a row minimum. Unlike renames, swaps have no implicit floor either. A cross-pair can agree perfectly, and a perfect crossing clears $p_o > 0.9$ at any number of rows. This is the standard exact rename inference has always been held to, and for the same reason: an exact crossing is not a coincidence a threshold needs to guard against.

The rewritten filter — one narrow sampled question per eligible identity, answered natively where the pair admits it, as recorded in the computation-budgets section — is the stage's unbudgeted linear pass. Only rewritten identities enter the crossing enumeration. The enumeration proceeds in deterministic pair order under the shared meter — `swap_pairs`' own allowance plus whatever rename inference left unspent — and each first-time measurement costs one examination. If the enumeration exhausts, the stage accepts nothing at all and reports itself incomplete. Cancellation is a judgement over the whole candidate set, so a survivor whose canceling competitor was never examined is an inference without its evidence. The same-name identities then stand untouched, exactly as when no swap is found, and that is the valid conservative result.

We accept a swap only when each involved column belongs to exactly one candidate. Competing swaps remain unresolved for the user. An accepted swap atomically updates the identity bijection as described above. It replaces the two `col_edit()` interpretations with two `col_rename()` operations, and each records `swapped` as its basis. The exchange also moves each column's new position, so an accepted swap can produce a `col_order()` entry as well. That entry follows from the bijection rather than being asserted separately. The 50%, 90%, and 80% thresholds are tunable implementation parameters.

The output is two lines rather than the vocabulary's combined `col_rename([a, b], [b, a])`, which this section specified before the basis existed. The combined form was reconsidered and rejected for two reasons. First, being a cycle is a property of the bijection rather than of a source. Two rename hints, `col_rename(a -> b)` and `col_rename(b -> a)`, contest no endpoint and are exactly as much of an exchange. To group only swaps makes the shape of the output depend on which stage produced the permutation, and to group both means detecting cycles in the renderer. Second, no other line the renderer writes uses a list form: `col_drop()` and `col_add()` are listed with lists in the vocabulary above but written one line per column. What the two lines needed was not to be merged. They needed to stop reading as two independent renames, and `basis: swapped` on each of them does that. If the format ever adopts list forms, it must adopt them for all of these at once.

## Ordering changes

Rows and columns use the same ordering algorithm. We compare their resolved identity sequences after excluding additions and drops. Fanout rows are also excluded, because they have no single new position. Renames retain identity, so they do not count as moves.

We find a longest common subsequence (LCS). Identities in the LCS retained relative order. Identities outside it are the minimum set that must move. Because identities are unique, this is a linearithmic longest-increasing-subsequence problem. When multiple LCSs exist, we retain the one whose old-position sequence is lexicographically earliest. Moved identities use collapsed old/new coordinates. An empty list means no reordering.

For rows, `[a, b, c]` → `[x, c, a, b]` treats `x` as an addition, retains `[a, b]`, and reports `c` as moved. Fanout ordering stays inside the fanout event.

For columns, `[a, b]` → `[x, a, b]` is only an addition. `[a, b, c]` → `[c, a, b]` reports only `c` as moved. For `[a, b, c]` → `[c, a]`, drop `b`, compare `[a, c]` with `[c, a]`, retain `a` by the tie-break, and report `c`.

### The Procrustes alignment

`Diff::aligned()` lays both files out in the old file's order, so that each cell's two values sit at its original coordinates and only value differences remain. It is a rendering, not a stage: it infers nothing, and every placement follows from a pairing the diff already holds. The row and column sequences are built from the complete bijections — `rows.matched` and `columns.identities` — rather than from the moved sets, because a moved set is one minimum explanation chosen by a tie-break, and a layout built from it would inherit that arbitrariness. The moved sets only mark which members the diff reports as moved.

Every old position takes its own slot in old order: a matched row or identified column, a drop, or a fanout's old row with its new rows. A new position with no old counterpart has no slot to take, so it is anchored: it goes immediately before the slot of the nearest following new position that does belong to an old slot, and an addition that no such position follows goes last. Additions sharing an anchor keep their new order. Anchoring forward rather than backward keeps appended rows at the end, appending being far commoner than prepending. For rows, `[a, b, c, d]` → `[c, a, b, x]` aligns as `a, b, c, d, x`, with `c` marked as moved, `d` dropped, and `x` added. Fanout members are never marked as moved, because fanout ordering stays inside the fanout event.

Under positional matching the row alignment is the identity, since position is what matched the rows. Under a regenerated diff the alignment is still computed, like every other piece of evidence, but the UI withholds its rows and shows only the column alignment.

## Value changes

### Cell comparison

Now that we have row keys and consistent column identities, we compare non-key cell values over the one-to-one matched rows. This produces a top-level set of changed cells, `[(row1, col1), (row2, col2), ...]`, scattered across rows and columns. We retain the complete one-to-one cell-level change set for display and later summarization. Changed cells from one-to-many comparisons remain nested inside their fanout events, as described above. Same-type pairs whose canonical equality verdict is a pure function of the raw values compare straight off the arrow arrays, without materializing canonical values. Each eligible type's equivalence argument lives at the dispatch. Any type without a clean argument, dictionaries and opaque columns included, retains the canonicalizing path. This is an optimization with identical output, never a mode.

To retain that set is a constraint on the result model, not on any current output. The only output is the compact human format, which deliberately summarizes. It reports the minimum set of row and column edits, and it never enumerates the cells beneath them. The complete change set stays in the library `Diff` value, where reconciliation and summarization consume it and where tests observe it directly. To give users access to that evidence again — most likely through library-level access to `Diff`, and eventually through the interactive UI — is future work. Until then, no rendering of it exists.

Key columns are excluded from the top-level changed-cell set, because unequal key values identify different rows rather than an edited cell. However, an identified key column still produces a `col_edit()` event when its source type changes, or when its representation is otherwise transformed while canonical key values remain equal. For example, a key that changes from string `"001"` to integer `1` is a column edit, even though those values match for row identity. Key-column edits derive directly from schema or representation differences, and they do not take part in the row/column minimum-cover graph. A key column can also be renamed. Rename and edit are independent semantic facts. The initial implementation only needs to detect key-column edits from source-type changes.

### Column edit events

`col_edit()` records independent type and value aspects for an identified column, and because they are independent they print as independent lines: a type line `col_edit(a, type: old -> new)` and a value line `col_edit(a, changes: n)`, so a column with both aspects appears on each. Schemas and cells remain the underlying evidence. A type-only change has no changed cells and appears only in the schema display. Source-type changes never manufacture cells. Rename and edit are independent facts. A type-only edit means one of two things, and the line's own types say which. Between comparable types, the values all compared equal after normalization. Between incomparable types, the values were never compared at all, because that pair has no value story to tell.

Every edit event says how much changed. A `col_edit()` value line counts the matched rows in which its column differs. `row_edit()` counts the rows in its group and the changed cells across them, and — when the list is short — names the group's shared columns: `row_edit(rows: 2, changes: 4, columns: [a, b])`, the columns displayed under their new names like every other operation about an identity. Past a small threshold the line keeps the counts alone. `row_fanout()` counts the differing comparisons inside the event: one old row against each of its new rows. A type-only edit carries no count, because it has no changed cells to count. Every count the format writes is therefore positive.

A `row_edit()` carries no row positions at all. Reordering is already reported by `row_order()`, and the positions are in the model and the UI for anyone inspecting; what the summary line adds is the shape of the change. Rows whose changed-column sets are identical collapse into one line that counts the rows and the cells and states the shared columns once, `row_edit(rows: 3, changes: 6, columns: [r1, r2])`. A group is rows with identical column sets, full stop, wherever those rows sit. Groups are ordered by where their first row occurs. The rectangle is then stated as a rectangle.

Column edits group the same way, transposed. Value lines whose changed-row sets are identical collapse into one line that names every column and states the shared shape once: `col_edit(a, b, rows: 3, changes: 6)` — the rows counted rather than positioned, exactly as a row edit's are. A group is columns with identical row sets, full stop, ordered by where their first column occurs, and a column whose row set is shared with no other keeps the one-column shape. The type lines group on their own key: columns retyped the same way share one `col_edit(a, b, type: old -> new)` line. The split is what makes both groupings clean — a value line never states a type, so membership in its group can depend on the row set alone.

A count is every changed cell incident to its own event. So the counts of a row edit and a column edit that cross both include the cell they share. **The counts therefore do not sum to the number of changed cells, and they are not meant to.** The alternative — to count only the cells nothing else covers — is rejected on two grounds. It makes the number depend on which of the tied minimum-weight covers was chosen, and we deliberately leave that choice free below. And it makes the number false about its own subject. `row_edit(rows: 1, changes: 4, ...)` must mean that the row has four changed cells, which a reader can check against the data. It must not mean "four cells not otherwise accounted for", which is a statement about the summary. The events themselves already overlap — a rectangular change is described by its rows or by its columns — and the counts inherit that overlap rather than introduce it.

Cells in a column held out of the optimization still count, both toward that column's own edit and toward any row edit they fall in. A `col_edit()` hint moves which events are reported, not what is true of a row.

A count is exact and carries no denominator. We do not report proportions of an edit. A proportion invites comparison against a threshold, and the thresholds here decide identity rather than describe edits. The one proportion the format writes is a guessed key's `overlap`, where how much of the data the key accounts for is the whole point.

Before summarization, we force columns with type changes or valid `col_edit()` hints into the edit set, and we coalesce duplicates by identity. A hint is ignored and reported if its column is absent, or if it has neither type nor value changes. Incident cells set `values_changed: true` and leave the graph, while they remain available in the complete cell set.

### Minimum-weight vertex cover

For the remaining cells, we choose the cheapest additional set of `row_edit()` and `col_edit()` events. The final summary is therefore minimum-weight subject to forced column events, not necessarily a global minimum of the original graph.

We model this as a bipartite graph: one vertex per affected row, one vertex per affected column, and an edge for every changed cell. We must choose rows to mark `row_edit()` and columns to mark `col_edit()` so that at least one marked row or column covers every changed cell. That is a **vertex-cover problem on a bipartite graph**, and the weighted bipartite case is solved exactly as a minimum s–t cut: source-to-row edges carry the row weights, column-to-sink edges carry the column weights, and cell edges carry infinite capacity, so a finite cut picks exactly a cover and the minimum cut picks the lightest one. The cover is recovered from the reachable set after the final breadth-first search — selected rows are the unreachable left vertices, selected columns the reachable right ones. That set is the inclusion-minimal source side of a minimum cut, which is unique, so the cover does not depend on which maximum flow the solver found.

Each vertex is weighted by the bits needed to state its edit, in the minimum-description-length spirit. A row edit names its row among the $R$ matched rows and its $c$ changed columns among the $C$ identified ones: $\log_2 R + \log_2 \binom{C}{c}$. A column edit symmetrically costs $\log_2 C + \log_2 \binom{R}{k}$ for $k$ changed rows. The counts $R$ and $C$ are the whole comparison's, not the connected component's, so the same edit costs the same however the other changes happened to cluster. The weights are irrational almost everywhere, so they are computed in floating point and rounded to two decimal places: the solver compares and accumulates them, and exact integer arithmetic keeps that correct by construction where floating-point residuals would need epsilon tolerances. The rounding is far finer than any realistic gap between two covers, and it happens to absorb the last-ulp differences in `log2` across libm implementations — but cross-platform byte-identity is a side effect, not a contract. Determinism is promised for a given build; a near-tied cover may legitimately differ across platforms. Ties after rounding break by the solver's deterministic traversal order.

The summed weight is a deliberate per-event upper bound on description length rather than an exact bit count: a cell covered by both its row and its column is specified twice, and a block of rows sharing one column set is charged the column list per row even though the output states it once per block. The claim is therefore a minimum-weight cover under these weights, which is what `optimal` reports — not a minimum description length. The per-row binomial term is still what makes the printed `columns:` list affordable, which is why the two reinforce each other without being the same count.

More than one minimum-weight cover can exist. Any is acceptable. The implementation must use stable traversal and iteration order, so that repeated runs on the same input produce the same cover, but no particular minimum-weight cover is preferred over another. Tests must generally assert minimum weight and complete edge coverage rather than a particular tied cover, except when they test the chosen implementation's determinism.

### Bounded optimization

The minimum cut is superlinear in the worst case. The implementation is Dinic's algorithm, which runs in $O(E V^2)$ over $E$ edges and $V$ vertices — and typically far faster on these near-unit networks. There is one edge per residual changed cell, after held-out columns leave the graph, and one vertex per affected row and affected column, with $V \le 2E$ because every vertex touches an edge. The exact solve is therefore attempted only when $E$ is at most `summary_cells`, which pins its worst case with $E$ bounded by the cap. At or below the cap, the solve runs with no internal metering — the cap itself is the bound.

Above the cap, the solver is skipped entirely. Each connected component of the graph contributes its lighter affected side by summed weight, columns when the tie is even. That is a valid cover found in one linear pass, and it keeps the column-flavored description where either description fits. `optimal` is `false` exactly when the cap was exceeded, and the diff reports `incomplete_summary()`. Every changed cell remains covered either way, and the per-event `changes` counts are untouched, because they are facts about rows and columns rather than about which cover was chosen. The cap is the right bound because the reader's interest fades before the solver's cost does. A vertex cover never exceeds the number of changed columns, because to select every changed column covers every cell. The output was therefore always column-bounded. Past a few thousand changed cells, per-column counts tell the story better than an optimal mix a reader never checks.
