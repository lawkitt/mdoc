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
