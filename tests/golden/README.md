# Golden files

These files pin the on-disk formats of `fbhash index` for the corpus in `testdata/`.
`tests/golden.rs` fails when the output no longer matches them byte for byte.

They live here, not in `testdata/`, because `testdata/` is itself the indexed corpus.

A failing golden test means the state or database format changed. If the change is
deliberate, note it in `CHANGELOG.md` (files written by older versions may no longer
load) and regenerate the files from the repository root:

```bash
cargo run -q -- --quiet index --state tests/golden/state.json --database tests/golden/database.json testdata
```

```bash
cargo run -q -- --binary --quiet index --state tests/golden/state.bin --database tests/golden/database.bin testdata
```
