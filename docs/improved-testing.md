# Improved testing plan for fbhash

Review of the test suite as of 2026-12-03 (commit `b993a67`). Each item has a stable
ID, a priority and an effort estimate, so you can reorder, split or drop items as you
work through it. Tick the checkbox (and add a date) when an item is done, and set its
Status in the summary to Done.

## How to use this document

- **Priority**: `P1` = core correctness of the algorithm or trust in results (forensic
  tooling should earn its trust here). `P2` = meaningful coverage gaps, robustness or
  maintainability. `P3` = hygiene and nice-to-haves.
- **Effort**: `S` ≈ under an hour, `M` ≈ a few hours, `L` ≈ half a day or more.
- **Done when** states a verifiable acceptance criterion for each item.

## Baseline (2026-12-03)

| Area | State |
| --- | --- |
| Tests | 24 total: 17 unit (0.01 s) + 7 integration (0.41 s), all passing |
| Fixtures | 3 checked-in files in `testdata/` (zero-filled, `y\n` repeated, empty) |
| Property/fuzz tests | none |
| Doctests | none (also: no doc comments on public items, which CLAUDE.md requires) |
| Coverage tooling | none |
| CI | matrix of 3 OSes × 4 toolchains; `cargo fmt`, clippy, `cargo hack test`; clippy skipped on Windows; separate legacy `rust-clippy.yml` workflow |

What is *not* covered today: file sizes 1–8 bytes, non-ASCII bytes, realistic text
content, the empty-vector edge of `cosine_similarity`, parallel indexing with many
files, nested directories, missing/unreadable files, the CLI error paths, and the
stability of the on-disk formats across runs and toolchain versions.

## Summary

| ID | Item | Priority | Effort | Status |
| --- | --- | --- | --- | --- |
| T-01 | Remove litmus tests | P3 | S | Done |
| T-02 | Replace 506-token `serde_test` block with round-trip tests | P1 | S | Done |
| T-03 | `cosine_similarity` edge cases (includes a dead branch / suspected bug) | P1 | S | Done |
| T-04 | Chunker edge-case sizes and byte alphabet | P1 | S | Done |
| T-05 | Property-based test: rolling hash vs. naive recomputation | P1 | M | Done |
| T-06 | Pin numeric semantics with explicit unit tests (IDF `N`, equality bugs) | P1 | M | Done |
| T-07 | Self-contained fixtures (generate in tempdir, drop CWD-relative paths) | P2 | S | Done |
| T-08 | Split crate into lib + bin | P2 | M | Done |
| T-09 | Error paths: replace panicking `unwrap()`/`panic!` with proper errors | P1 | M | Done |
| T-10 | Behavioral test: near-duplicate detection on realistic text | P1 | M | Done |
| T-11 | Indexing many files, nested dirs, direct files, symlinks | P2 | M | Done |
| T-12 | Negative file access: unreadable file vs. unreadable directory | P2 | S | Done |
| T-13 | CLI error-path and argument tests | P2 | M | Done |
| T-14 | Re-indexing / overwrite and multiple path arguments | P2 | S | Done |
| T-15 | Make CLI assertions robust (no `Debug`-format string matching, de-dup Windows blocks) | P2 | S | Done |
| T-16 | `-n` edge values and default | P3 | S | Done |
| T-17 | Golden-file regression tests for state/database formats | P1 | M | Done |
| T-18 | Determinism test: index twice, compare outputs byte-for-byte | P1 | S | Done |
| T-19 | Cross-check digests against the Python reference implementation | P2 | M | Done |
| T-20 | Measure and report coverage (`cargo llvm-cov`) | P2 | S | Done |
| T-21 | Fuzz targets (chunker, state/database decoders) | P2 | M | Done |
| T-22 | Doc comments + at least one runnable doctest | P3 | M | Done |
| T-23 | Extract the clap command builder for testability | P3 | S | Done |
| T-24 | CI: clippy on Windows, merge redundant workflows, drop `cargo hack` | P3 | S | Done |
| T-25 | Replace unmaintained `bincode` (RUSTSEC-2025-0141) | P2 | M | Done |

Suggested first pass (quick, high value): T-01, T-02, T-03, T-04, T-18, T-07.

---

## 1. Quick wins

### T-01 · Remove litmus tests · P3 · S

- [x] 2026-12-03

**Why.** `test_litmus` and `test_litmus2` (`src/fbhash/chunker.rs:140-148`) assert
`1 == 1` and `2.0 - 1.0 ≈ 1.0`. They add no signal and teach new readers that the
suite is padded.

**Do.** Delete both tests (and the now-unused imports, e.g. `use std::io;` if it
becomes orphaned).

**Done when.** `cargo test` passes with the same real coverage, no litmus names in
`src/`.

### T-02 · Replace the 506-token `serde_test` block with round-trip tests · P1 · S

- [x] 2026-12-03

**Why.** `test_serialization_of_document`
(`src/fbhash/similarities.rs:458-1003`) hardcodes all 506 chunk tokens by hand. It is
unreadable, duplicates the fixture, and any fixture change means editing ~500 lines.
The *point* of the test (Document serializes/deserializes stably) is covered far more
cheaply by a round trip. Additionally, `test_serialization_document_set_state`
(`src/fbhash/similarities.rs:1012-1015`) contains a `println!` that dumps the whole
collection to the test output.

**Do.**
- Replace the token list with: serialize to a `serde_json` string, deserialize back,
  assert equality with the original, plus a few targeted checks (len 506, first/last
  chunk value, the two digest pairs).
- Keep a small `serde_test::assert_tokens` block for the *structure* (field names,
  nesting) with a short fixture (2–3 chunks), not the full 506.
- Remove the `println!`.

**Done when.** `cargo test` is green, `similarities.rs` shrank by ~500 lines, and a
mutation of `Document`'s field name still fails a test.

---

## 2. Algorithm correctness

### T-03 · `cosine_similarity` edge cases (suspected bug) · P1 · S

- [x] 2026-12-03

**Why.** `src/fbhash/similarities.rs:298-300`:

```rust
if vec1.is_empty() || vec2.is_empty() {
    return if vec1.len() == vec1.len() { 0. } else { 1. };
}
```

`vec1.len() == vec1.len()` is *always* true, so the `1.0` branch is dead code:
empty-vs-anything — including empty-vs-empty — always returns `0.0`. If the intent
was "two empty documents are identical → 1.0" (or vice versa), the code does not do
it. No test pins any of this down. Also untested: non-empty vectors whose norms are
zero (all weights `0.0`) produce `0.0 / 0.0 = NaN`, which would flow into
`ranked_search`'s `OrderedFloat` heap.

**Do.** Add unit tests for: empty-vs-empty, empty-vs-non-empty, identical non-empty,
disjoint keys, partially overlapping keys, and zero-weight vectors. Decide the
intended semantics of empty-vs-empty, fix the branch accordingly, and keep the test
as the guard.

**Done when.** All six cases are asserted with `approx_eq!`/`assert!(x.is_nan())`
as appropriate, and no dead branch remains in `cosine_similarity`.

### T-04 · Chunker edge-case sizes and byte alphabet · P1 · S

- [x] 2026-12-03

**Why.** Today the chunker is only exercised with 0, 512 (all-zero) and 512
(alternating `y\n`) byte files — all highly regular. Missing: files shorter than the
7-byte window, exactly-windowed files, and the full 256-byte alphabet (the current
fixtures never exercise bytes like `0x00` mid-file, high-bit bytes, or repeated
`0xFF`).

**Do.** In the chunker test module (ideally writing to `tempfile::NamedTempFile`, see
T-07):
- 0, 1, 2, 3, 4, 5, 6 bytes → 0 chunks each.
- 7 bytes → exactly 1 chunk, digest equals the direct `compute_digest` of those 7
  bytes.
- 8, 9, 10 bytes → 2, 3, 4 chunks.
- A 256-byte file containing every value `0x00..=0xFF` once → 250 chunks, no
  panics, and chunk `i` digest matches a naive recomputation (feeds into T-05).
- Two 8-byte files differing only in the last byte → different second-chunk digests
  (sensitivity check).

**Done when.** All size and alphabet cases are asserted; the test names state the
size contract.

### T-05 · Property-based test: rolling hash vs. naive recomputation · P1 · M

- [x] 2026-12-04

**Outcome.** Two 256-case property tests in `chunker.rs` check the chunk stream and
each rolling update against a from-scratch digest. Mutating the power of `A` or the
incoming byte in `rehash_digest` fails them. Mutating the modulus does not, and cannot:
the largest window digest (255 in every byte, about 7.0e16) is below `MODULUS`
(about 8.0e17), so `% MODULUS` never changes a value.

**Why.** The core of the algorithm is the Rabin-Karp rolling update
(`rehash_digest`, `src/fbhash/chunker.rs:62-67`). Today it is only cross-validated on
the two degenerate fixtures, where one wrong exponent would still look plausible. A
property test against an independent naive implementation is the single highest-value
test to add.

**Do.** Add `proptest` to `[dev-dependencies]` and, for random `Vec<u8>` of length
`0..=200`:
- Compute every window digest with a naive loop
  (`h = Σ byte_j * A^(k-1-j) mod n`) and assert the `ChunkIterator` stream matches it
  exactly.
- Also verify the rolling identity directly: after processing prefix `p`,
  `update(digest(p), b)` equals the naive digest of the new 7-byte window.

**Done when.** `cargo test` runs the proptest for ≥256 random cases with no failures;
a deliberate mutation of `rehash_digest` (e.g. wrong modulus use) fails it.

### T-06 · Pin numeric semantics with explicit unit tests (and two equality bugs) · P1 · M

- [x] 2026-12-03

**Outcome.** `DocumentCollection` now derives `PartialEq`/`Eq`, which replaces the
`zip`-based impl described below. The weighting and `Document`'s file-only equality are
pinned by tests as they are; whether to make the weighting match the paper is
deferred to T-19. (T-19 then switched the weighting to the paper's definition.)

**Why.**
1. `compute_chunk_weight` (`src/fbhash/similarities.rs:170-191`) uses
   `N = collection_digests.len()` — the number of *distinct chunk hashes* — while the
   README/paper define `N` as the number of *documents*. A numeric unit test with
   hand-computed expected values documents which interpretation is in force and gives
   a concrete baseline if it is ever changed to match the paper (T-19).
2. `DocumentCollection::eq` (formerly a hand-written impl in
   `src/fbhash/similarities.rs`) `zip`ped two collections without checking lengths,
   so collections with *different* file sets or different digest-map sizes could
   compare equal. `Document::eq` compares only the
   `file` name (`src/fbhash/similarities.rs:60-64`), which is surprising for a type
   that also carries `chunks` and `digest`.

**Do.**
- One unit test that builds a small two-file collection, computes each expected
  weight by hand from the formulas, and asserts the digest values (with
  `approx_eq!`, `ulps`-based).
- Equality tests: `DocumentCollection::new() != collection_with_one_file`;
  two collections differing only by one extra file must not be `==`; document
  (test-pinned) the `Document` file-only equality.

**Done when.** The tests pass against the *current* behavior, and the equality
asymmetry either has a passing "these are not equal" test or the `eq` impls are fixed
to compare lengths.

---

## 3. Making the code testable

### T-07 · Self-contained fixtures · P2 · S

- [x] 2026-12-03

**Why.** Every unit test opens `testdata/...` with a CWD-relative path
(`chunker.rs:152,162,174,184,194`, `similarities.rs:362,374,404,421,459,1007`,
`index.rs:230`). They break if the test is ever run from another directory, and the
fixtures are trivially generatable, so the checked-in binaries are just bit-rot risk.
Also, `index::tests::test_get_files_from_path` asserts `testdata/` contains *exactly*
3 files — it will break the moment anyone adds a fixture.

**Do.**
- Add a small test helper that writes the needed files into a
  `tempfile::tempdir()` (512 zero bytes; `b"y\n".repeat(256)`; empty) and point the
  unit tests at it. Keep the checked-in `testdata/` for the CLI integration tests, or
  generate those too.
- Rewrite `test_get_files_from_path` against a tempdir with controlled contents.

**Done when.** No unit test references `testdata/` directly; deleting `testdata/`
temporarily would only affect the integration tests.

### T-08 · Split the crate into lib + bin · P2 · M

- [x] 2026-12-03

**Why.** The crate is binary-only (`src/main.rs` declares `mod fbhash`). Consequences
for testing: integration tests must spawn the process and parse stdout (slow,
brittle); the algorithm modules can only be tested from inside `main`'s crate; the
library cannot be used by other tools or tested as a dependency.

**Do.** Create `src/lib.rs` with `pub mod fbhash;`, move `mod fbhash;` out of
`main.rs` (keep `use fbhash::...`), and rework `tests/integration.rs` to test
`index_paths` / `query_for_results` / `open_state_and_database` directly where
possible, keeping a few true end-to-end CLI tests. This also unlocks doctests (T-22)
and makes the crate usable as a library dependency.

**Done when.** `cargo test` runs, integration tests call the lib API without spawning
the binary (except the retained end-to-end cases), and `fbhash` is importable as a
dependency.

### T-09 · Error paths: stop panicking in library code · P1 · M

- [x] 2026-12-03

**Why.** Several paths turn "bad input" into process panics, which is bad for a
forensic tool and currently *untestable* as behavior:
- `read_database_in_json` (`src/fbhash/query.rs:31`): malformed JSON line →
  `unwrap()` panic.
- `read_database_binary` (`src/fbhash/query.rs:51`): corrupted binary → `unwrap()`
  panic.
- `query_for_results` (`src/fbhash/query.rs:138-139`): querying a file that does not
  exist on disk → `compute_digest(...).ok().unwrap()` panics.
- `get_files_from_dir` (`src/fbhash/index.rs:33`): `WalkDir` error (e.g. unreadable
  subdirectory) → `e.ok().unwrap()` panics the whole index.
- `index_directory` (`src/fbhash/index.rs:96`): `s.send(...).unwrap()` panics if the
  receiver half is dropped.

**Do.** Propagate `io::Error` (or a proper `thiserror` type) instead, with context
naming the offending file; keep the `Error: ...` CLI output stable so existing
integration tests (T-15) keep working. Add a test per path above asserting the error
is returned/printed, not a panic.

**Done when.** `query` on a nonexistent file exits non-zero with a clean message;
`index` over a directory containing an unreadable subdirectory does not panic;
no `.unwrap()`/`panic!` left in `src/fbhash/` outside `#[cfg(test)]`.

---

## 4. Behavioral and integration coverage

### T-10 · Behavioral test: near-duplicate detection on realistic text · P1 · M

- [x] 2026-12-03

**Why.** Every fixture today is pathological (zeros, `y\n` repetition, empty). No test
ever verifies the *actual product claim*: that a document with a few edited bytes
ranks #1 against its original, while an unrelated document ranks far below it. This
is the test that would catch a regression in chunking, weighting or ranking even if
every unit test stays green.

**Do.** In a tempdir:
- `orig.txt`: a few KB of realistic text (e.g. a paragraph of the README).
- `edited.txt`: `orig.txt` with ~5% of bytes changed (a few words).
- `other.txt`: unrelated text of similar size.
Index all three, query with `edited.txt`, assert `edited`→`orig` similarity > 0.9 and
`orig` ranks first, `other` ranks last (or below a low threshold). Re-query with
`orig.txt` and expect `edited.txt` on top.

**Done when.** The test passes in both JSON and binary formats and fails if you
deliberately break the ranking order.

### T-11 · Indexing many files, nested dirs, direct files, symlinks · P2 · M

- [x] 2026-12-04

**Why.** The parallel path (`rayon` + `mpsc` channel in
`index_directory`, `src/fbhash/index.rs:78-131`) is only exercised with 3 flat files.
A race in the channel merge or the `update_collection` fold would not be caught by
that. Also untested: nested subdirectories, indexing a *file* directly (the README
advertises "directories and/or files"), and symlinks (`follow_links(false)` is the
declared policy).

**Do.**
- Generate ~100 distinct files (e.g. seeded random bytes) in a tempdir tree with two
  levels of nesting; index; assert the database has exactly 100 documents and the
  state has 100 files, each file queryable back to itself with similarity ≈ 1.0.
  Run under `--release` or with repeated iterations to shake out races.
- One test indexing a single file path directly.
- One test with a symlinked file (expected: indexed, since it resolves to a file) and
  a symlinked directory (expected: not followed).

**Done when.** All four scenarios pass on every CI OS.

### T-12 · Negative file access · P2 · S

- [x] 2026-12-04

**Why.** Unreadable files are *silently skipped* during indexing
(`compute_document` `Err` → `None`, `src/fbhash/index.rs:93-100`) — no warning is
printed. Unreadable *subdirectories* currently panic (see T-09). Both behaviors are
unpinned.

**Do.** Unix-only tests (`#[cfg(unix)]`, skip on Windows/CI-less-privilege where
appropriate):
- chmod `0o000` a file in the tree → index succeeds, that file is absent from the
  database, others are present.
- chmod `0o000` a subdirectory → assert the *decided* behavior (error, with a clear
  message, once T-09 lands — not a panic).

**Done when.** Behavior is asserted and the silent-skip case prints a warning
(recommend adding one) or the test documents the silence deliberately.

### T-13 · CLI error-path and argument tests · P2 · M

- [x] 2026-12-03

**Why.** The integration suite covers happy paths and two corrupt-format cases, but
nothing about: missing state file, missing database file, nonexistent index paths,
`--json --binary` together (clap conflict), no subcommand (required), unknown
subcommand, and `--help`/`--version`. Note also `main.rs:37` hardcodes version
`0.1.0` while `Cargo.toml` says `0.1.6` — a `--version` test would have caught that
drift.

**Do.** Add one test per case asserting the exit status is non-zero and stderr
contains a stable substring (see T-15 for the assertion style); add a `--version`
test that matches the `Cargo.toml` version (and fix the hardcode).

**Done when.** Each listed CLI failure mode has a passing test.

### T-14 · Re-indexing / overwrite and multiple path arguments · P2 · S

- [x] 2026-12-04

**Why.** `index_paths` always builds a fresh `DocumentCollection` and overwrites the
state/database files. That "re-index replaces everything" semantics is unpinned, as
is indexing with multiple `INPUT` arguments (the clap arg is `num_args(1..)` +
`Append`, and the README shows multiple paths).

**Do.**
- Index dir A (2 files), then index dir B (1 different file) into the *same*
  state/database files → assert the database now contains exactly B's file.
- Index two separate paths in one invocation → all files present.

**Done when.** Both behaviors are asserted.

### T-15 · Robust CLI assertions · P2 · S

- [x] 2026-12-03

**Why.** `tests/integration.rs` matches stderr against exact `Debug` renderings such
as `"Error: Custom { kind: InvalidData, error: Error(\"expected value\", line: 1,
column: 1) }\n"` — that string is produced by `std`/`serde_json` internals and will
break on toolchain or dependency bumps for reasons unrelated to fbhash. The
non-Windows/Windows `#[cfg]` duplication also repeats the whole assertion body six
times.

**Do.**
- Switch stderr checks to `predicates::str::contains` / `regex` on stable parts
  (e.g. `are not consistent`, `Failed to read state file`).
- Factor the expected-output builder into one helper that takes a path-separator
  parameter (or joins with the platform's separator), removing the cfg duplication.
- Keep exact stdout matching where the format is an intentional, documented output.

**Done when.** No test string contains `Custom { kind:`; the cfg duplication is gone.

### T-16 · `-n` edge values and default · P3 · S

- [x] 2026-12-03

**Why.** `-n` is declared `ArgAction::Append` but read with `get_one::<usize>`
(`src/main.rs:69-71,118-120`), so `fbhash query -n 2 -n 3` silently uses `2`. Also
untested: omitting `-n` (default 5 via `unwrap_or`), `-n 0`, and `-n` larger than the
database size.

**Do.** Decide the intended semantics for repeated `-n` (clap will reject
`Append`+`get_one` drift once tested — likely switch to a single `value_parser`
arg), then add tests: default produces up to 5 rows, `-n 0` produces 0, `-n 100`
against a 3-file index produces 3.

**Done when.** The repeated-flag behavior is either clap-rejected or documented, and
the three value tests pass.

---

## 5. Format stability (matters for a forensic tool)

### T-17 · Golden-file regression tests for state/database formats · P1 · M

- [x] 2026-12-03

**Why.** The state and database files are the tool's persistent artifact; a silent
format change (new serde field, bincode config drift, dependency bump) would break
compatibility with previously generated files and users have no way to notice.
Nothing today pins the byte-level or field-level format.

**Do.**
- Generate `testdata/golden/state.json`, `testdata/golden/database.json`,
  `state.bin`, `database.bin` from a small fixed corpus (the existing 3 fixtures).
- Test: index the corpus into a tempdir and assert the state file is
  byte-identical (JSON is already deterministic via `BTreeSet`/`BTreeMap`) and the
  database file is *semantically* identical (parse both, compare document sets) or
  byte-identical once T-18's ordering is fixed.
- Add a README/CHANGELOG note that format changes require a new golden directory.

**Done when.** A rename of a `Document` field fails the golden test.

### T-18 · Determinism test: index twice, compare outputs · P1 · S

- [x] 2026-12-03

**Why.** Forensic workflows depend on reproducibility: the same input corpus must
yield the same state and database files. The state file should already be
deterministic (ordered containers), but the *database file's row order* follows
`WalkDir` order, which the OS does not guarantee to be stable across runs,
filesystems or platforms. No test checks any of this.

**Do.**
- Index the same corpus twice into two tempdirs; assert the state files are
  byte-equal and the database files are byte-equal (JSONL row order included).
- If the database comparison fails (likely on some platforms), fix
  `get_files_from_dir` (`src/fbhash/index.rs:29-36`) to sort the collected paths
  before processing, and keep the test as the guard.

**Done when.** Two consecutive indexes produce byte-identical outputs on all three
CI OSes.

### T-19 · Cross-check digests against the reference implementation · P2 · M

- [x] 2026-12-04

**Outcome.** The Python reference is not a usable oracle for whole files: it only runs
a demo on random strings, its `rollHash` never resets its accumulator (so only the
first window's digest is right), its idf is `log10((N/df)^2)` with `df` = total
occurrences, and its similarity compares vectors by position. Its first-window
digests match ours exactly; three of them are pinned in `chunker.rs`
(`test_window_digests_match_the_python_reference`). The reference has no licence, so
only its outputs are recorded, not its code. The weighting now follows the paper:
`(1 + log10 f) * log10(N / df)` with `N` = indexed documents and `df` = documents
containing the chunk, so weights are never negative. Every score changed; the goldens
and tests were updated, and `tests/near_duplicate.rs` adds 20 filler documents because
idf is meaningless in a 3-document index. Found on the way: PR 33 made state and
database writes unbuffered (indexing 23 files took 5.4 s); they are buffered again
(0.5 s).

**Why.** The rolling hash, chunk weights and IDF values are only validated against
themselves. One shared constant mistake (base `A`, modulus, `log10` vs `ln`, the `N`
definition in T-06) would ship unnoticed. The paper's worked values and Nino Stephen's
Python implementation (`ninostephen/fbhash`, referenced in the README) are available
oracles.

**Do.**
- Pin at least one hand-computed golden chunk digest from the paper's example.
- Add a `#[cfg(test)]` cross-check (a `test`-only script or CI step) that runs the
  Python reference on the 3 fixtures and compares chunk digests and final scores
  within a tolerance. If the Python implementation is unavailable in CI, at minimum
  record its outputs as a golden file in `testdata/`.

**Done when.** Rust digests match the reference for all three fixtures (or the
divergence is documented and accepted in the golden file).

**Deferred from T-06.** Decide here whether the chunk weighting should follow the
paper. Today it uses N = number of distinct chunk values (paper: number of
documents), the chunk's total occurrences in all files (paper: number of documents
containing it), and `log10(1 + f)` (paper: `1 + log10(f)`). The first two cause the
negative weights in the database. Changing any of them changes every score, so the
T-06 weight tests and `tests/golden/` must be updated with it.

---

## 6. Tooling and CI

### T-20 · Measure and report coverage · P2 · S

- [x] 2026-12-04

**Outcome.** The `coverage` job in `build.yml` runs `cargo llvm-cov --all-features
--summary-only` and writes the per-file table to the run's summary page. Locally:
`cargo install cargo-llvm-cov`, `rustup component add llvm-tools-preview`, then the
same command. The CLI tests count, because cargo-llvm-cov also instruments the binary
they run. No threshold yet. Baseline on 2026-12-04 (line coverage):

| File | Lines | Missed | Cover |
|------|------:|-------:|------:|
| `chunker.rs` | 176 | 4 | 97.7% |
| `index.rs` | 177 | 19 | 89.3% |
| `query.rs` | 179 | 2 | 98.9% |
| `similarities.rs` | 498 | 33 | 93.4% |
| `utils.rs` | 14 | 4 | 71.4% |
| `main.rs` | 94 | 1 | 98.9% |
| **Total** (incl. test fixtures) | 1151 | 63 | 94.5% |

**Why.** Without numbers, "is this area tested?" stays a vibe. The project already
runs a full test matrix in CI; `cargo-llvm-cov` slots in cheaply.

**Do.** Add a coverage job to `.github/workflows/build.yml` (e.g. `cargo llvm-cov --
  --workspace` with a summary upload) or at least a documented local command; report
  per-module (chunker, similarities, index, query, utils) in the PR summary. Consider
  a minimum-coverage threshold once a baseline is visible.

**Done when.** A PR shows per-module coverage numbers and the baseline is recorded in
this file.

### T-21 · Fuzz targets · P2 · M

- [x] 2026-12-04

**Outcome.** `fuzz/` has two targets, described in the README's Fuzzing section:
`chunk_stream` (count invariant) and `decode_index`, which runs arbitrary bytes as a
state or database file, JSON or bincode, through `open_state_and_database`.
`ChunkIterator` now takes any `Read` (default `File`), so the chunker is fuzzed in
memory. One finding, fixed: a 12-byte binary state file made bincode allocate 4.2 GB,
because it allocates whatever a length prefix claims. Binary reads now set bincode's
limit to cover 16 times the file size (above 64 MiB there is still no limit, until
T-25), pinned by a unit test in `query.rs`. Afterwards, 1.7 million `decode_index` runs
and 1.5 million `chunk_stream` runs found nothing.

**Why.** The tool reads untrusted bytes (arbitrary files, and corrupt/partial state
and database files). `cargo-fuzz` targets catch the panics that T-09 fixes and the
decoders' corruption handling that no unit test can reasonably enumerate.

**Do.** Add `cargo-fuzz` with two targets:
- `chunk_stream`: feed random `Vec<u8>` through `ChunkIterator`/`file_to_chunks`
  (assert no panic, count invariant `len - 6` for `len >= 7`).
- `decode_state` / `decode_database`: feed random bytes to the JSON and bincode
  decoders; assert clean `Err`, never a panic.

**Done when.** Targets run locally and are linked from a short "fuzzing" note in the
README; known findings are fixed in code.

### T-22 · Doc comments + at least one runnable doctest · P3 · M

- [x] 2026-12-04

**Outcome.** Every public item has a doc comment, and `lib.rs` sets
`#![warn(missing_docs)]`, which CI's `--deny warnings` turns into an error. The
crate-level example indexes a temporary directory and queries it as a doctest.

**Why.** No public item has a doc comment (CLAUDE.md requires it), so there are no
doctests either. With the lib split (T-08) doctests become the cheapest way to test
and document the public API at once.

**Do.** Add doc comments to the public items in `chunker.rs`, `similarities.rs`,
`index.rs`, `query.rs`, `utils.rs`; include at least one runnable example (index a
tempdir, query it) as a doctest.

**Done when.** `cargo doc` warns about nothing, and `cargo test --doc` runs ≥1 test.

### T-23 · Extract the clap command builder · P3 · S

- [x] 2026-12-04

**Outcome.** `fbhash::cli::build_cli()` builds the command; `main()` only dispatches.
Unit tests in `src/cli.rs` cover the format conflict, the missing and unknown
subcommand, the repeated `-n`, a missing index path, the defaults and clap's own
`debug_assert`. The CLI tests in `tests/integration.rs` stay as end-to-end checks.

**Why.** The entire `Command` tree is built inline in `main()`
(`src/main.rs:36-83`), so argument validation (conflicts, required args, the `-n`
quirk from T-16) can only be tested by spawning the binary.

**Do.** Move the builder into `pub fn build_cli() -> clap::Command` (lib side, after
T-08) and add unit tests that feed it argument vectors via
`try_get_matches_from` and assert success/failure per case. Keep `main()` a thin
dispatcher.

**Done when.** At least the conflict, no-subcommand, and repeated-`-n` cases are
unit-tested without spawning a process.

### T-24 · CI tidy-up · P3 · S

- [x] 2026-12-04

**Outcome.** No reason for the Windows clippy skip was recorded (it came in with
`923560b`), and clippy is clean for `x86_64-pc-windows-msvc`, so the skip is gone.
`rust-clippy.yml` is deleted, which also ends its SARIF upload to code scanning. Tests
run with `cargo test`, without installing `cargo-hack`. Found on the way: the matrix
installed its toolchain but never selected it, so every leg ran on the runner's
default stable. It now runs `rustup default` with clippy and rustfmt installed; the
MSRV (1.85) passes clippy and the tests locally.

**Why.**
- Clippy is skipped on `windows-latest` (`.github/workflows/build.yml:45-47`) — the
  matrix claims Windows but lints never run there.
- `rust-clippy.yml` is a legacy weekly workflow on deprecated actions
  (`actions/checkout@v3`, `actions-rs/toolchain@v1`, `clippy-sarif`) that duplicates
  what `build.yml` already does on every push.
- `cargo hack test` (`build.yml:49`) enumerates feature combinations, but the crate
  has no features, so it is just `cargo test` with a heavy install.

**Do.** Find out why Windows clippy was skipped and fix it (likely a path/line-ending
issue in one test); delete `rust-clippy.yml` or repurpose it for the SARIF upload
only; replace `cargo install cargo-hack` + `cargo hack test` with `cargo test`
(or keep `cargo-hack` via an action that installs it without `cargo install`).

**Done when.** Clippy runs on all three OSes, one clippy workflow remains, and the
test step does not require `cargo install`.

### T-25 · Replace unmaintained `bincode` · P2 · M

- [x] 2026-12-04

**Outcome.** Replaced by `postcard`: it has a stable, specified wire format and decodes
from a slice, so a length prefix is checked against the bytes that are really there.
That removes T-21's size-based bincode limits, including their gap above 64 MiB.
postcard 1.2 needs Rust 1.88, so `Cargo.toml` pins `~1.1.3`, which writes the same
format. The binary reader now loads the whole file before decoding. The binary goldens
are regenerated, the `deny.toml` ignore is gone and cargo-deny passes, and 1.5 million
`decode_index` fuzz runs found nothing.

**Why.** `bincode` 2.0.1, used for the `--binary` state and database files
(`src/fbhash/index.rs`, `src/fbhash/query.rs`), is flagged unmaintained
(RUSTSEC-2025-0141). cargo-deny fails on it, so the advisory is ignored in `deny.toml`
for now; that ignore hides any later advisory against the same ID.

**Do.** Pick a maintained replacement (the advisory suggests `postcard`, `bitcode`,
`rkyv` or `wincode`) and switch both the writer and reader. This changes the binary
format: regenerate `tests/golden/*.bin` (see `tests/golden/README.md`), note in
`CHANGELOG.md` that older binary files no longer load, and remove the ignore from
`deny.toml`.

**Done when.** `bincode` is gone from `Cargo.lock`, cargo-deny passes without the
ignore, and the binary golden tests pass on the new files.
