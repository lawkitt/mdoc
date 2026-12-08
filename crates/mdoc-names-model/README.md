# mdoc-names-model

A reference model of a Project's names (#1593): one table of names per
Project, documents holding references, merge links, forgotten stubs, and
every name action and move, written from the Decisions of #1527 and
aligned with the approved spec (`docs/specs/names*.md`).

- `NamesCore`: the stand-in trait for the core. The model implements it;
  the Vault's table and move function implement it in their own tests.
- `generate`: random action sequences from a seed (SplitMix64).
- `check`: the rules after every step, `run_against` to compare a core with
  the model, and shrinking to the shortest failing sequence.

Where the Decisions leave a choice open, the model marks it "Gap n", the
question's number on #1589. The crate has no dependencies.

Not modelled yet: the generated alias limit (`MAX_ALIAS_NUMBER`, `NoAlias`;
Decision 95, #1627). The model's numbering has no ceiling.

## Random runs

- **On a pull request** the same seeds run each time, sized to fit the
  job: the model's `SEEDS`, its fault probes' `FLAW_SEEDS` and the
  reachability check in `tests/random_sequences.rs`; the Vault core's
  first sequences, `SEEDS` to a test, in `crates/mdoc-vault/tests/names_model.rs`.
- **The long runs** are ignored tests, for a set time from a seed:
  - `just names-model`, the model alone (release):
    `MDOC_NAMES_MODEL_SECONDS` from `MDOC_NAMES_MODEL_SEED`;
  - `just names-core`, the Vault core against the model:
    `MDOC_NAMES_CORE_SECONDS` from `MDOC_NAMES_CORE_SEED`.

  Each prints how many sequences passed. The defaults are in the tests.
- **The nightly** (`.github/workflows/nightly.yml`, job `names-model`) runs
  both, on new seeds each night. With `MDOC_NAMES_MODEL_FOUND` or
  `MDOC_NAMES_CORE_FOUND` set, a failure goes into that file, not a panic:
  the night stays green, and `scripts/ci/found-issue.sh names-model` opens
  or comments on one issue with the seed, the rule and the shortest
  sequence.
- **A found sequence** is pinned: the model's in `FOUND` of
  `tests/random_sequences.rs` with its fix; the core's in `open::OPEN`
  of the Vault's test until fixed, then `open::FOUND`.
