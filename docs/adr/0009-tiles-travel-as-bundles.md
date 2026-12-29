# ADR 0009: tiles travel as bundles and keep their lineage

**Status:** accepted

## Context

The theory's I2I protocol has agents passing knowledge to one another. A
tile that moves between stores needs its job, its room, its content, and its
record, and the store that receives it must not have to trust any of it.

## Decision

`Store::export` produces a `TileBundle`: job, room as a path of names,
payload, the agent and `node_id` of the store that found it, its record,
and its `Lineage`. `Store::import` resolves the room, registering the
foreign agent as `"<origin>@<node>"`, and offers the bundle to the ordinary
gate. A bundle that is adopted carries its record. Every tile has a
`Lineage` derived at admission from the store's `node_id` and the tile's
content, and copies keep it.

## Consequences

- An imported tile names the agent that found it, through any number of
  relays: a store that re-exports a tile reports the finder's home, which
  the store records as `Home`.
- `Convergence` works across a fleet: a thousand copies of one tile are one
  lineage.
- Every store in a fleet needs a distinct `node_id`; the documentation says
  so wherever exchange is described.
