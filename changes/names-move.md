- **A moved document's names can follow it.** The Vault admits a
  document's names into the table it moves to, under the Vault lock, by
  the rules of [names-moves](docs/specs/names-moves.md): only the names
  and wordings the document uses come, a name the destination already
  holds keeps its link there, and an Undo of the move gives the source
  back its table (part of #1595).
