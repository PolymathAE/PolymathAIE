# ADR 0002 — Document the existing wire contract

**Status:** accepted

## Context
The Rust port previously duplicated query, document and ranking types. The public interface now has a single owner.

## Decision
Keep the existing ae-types string identifiers, URL strings and snake_case status values. Check serialization at the boundary and document construction through executable examples. Adapters validate URLs before network access.

## Consequences
Consumers can use the same status values in HTTP, CLI and tool responses. No field or trait changes are needed.
