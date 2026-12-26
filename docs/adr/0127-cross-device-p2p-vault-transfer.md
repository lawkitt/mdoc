# Cross-device Vault transfer by sealed bundle

Status: Accepted, 2026-11-23; amended 2026-12-21 ([#1961](https://github.com/lawkitt/mdoc/issues/1961), [#1962](https://github.com/lawkitt/mdoc/issues/1962)) and 2026-12-24 ([#2170](https://github.com/lawkitt/mdoc/issues/2170)).

## Why

People scan on a phone and continue on a desktop; transfer is also the only way to a new phone. With no accounts, servers or sync, a transfer is explicit: a Document, a Project or everything.

The sender builds one bundle sealed under a one-time pairing key. Either device shows the key as a QR, since a desktop cannot scan a phone; between desktops it is pasted. The bundle travels over a direct local-network connection, or as a file the user moves. Sealing makes the carrier irrelevant; neither route adds a dependency or a third party.

Projects merge by the names' numbers, each device numbering in a block of its own ([ADR 0135](0135-a-place-keeps-its-words-and-a-number.md)). The bundle carries the records of sent copies too: replies are read with them. Each name, document and reply counts its changes per device, to tell one-sided edits from two-sided ([names.md](../specs/names.md)).

## Rejected

- **`iroh` now:** its public relays are for hobby use only; its default build publishes the endpoint id and uses private Apple APIs; it adds 5 MB, `tokio` and 85 crates.
- **Go `tailcat`:** a Go toolchain on four platforms.
- **Background sync:** accounts or daemons.

## Revisit when

Transfers across networks are worth running or paying for a relay: `iroh` without default features then carries the same bundle.
