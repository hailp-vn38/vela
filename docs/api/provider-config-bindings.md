# Providers, Template bindings and server defaults

Providers live only in the database ([ADR 0183](../adr/0183-provider-adapters-models-and-benchmark.md)). The server config file declares none: a `[providers]` or `[provider_defaults]` section stops the server at startup.

`GET /api/admin/providers` lists database Providers together with enabled Gateway Models. Every item has `source: "database" | "gateway"`. Gateway items are keyed `gateway:<model>`, use `id=0`, and are read-only here; they are edited on the LLM Gateway pages. Filtering (`q`, `type`, `enabled`), sorting (`key`, `-key`, `name`, `-name`), counts and pagination operate on that union. Facets honor search/enabled filters and ignore the selected type. `speaker` is also a supported filter and Template slot. The maximum page size is 200.

`PUT /templates/{template_key}/providers/{kind}` takes `{ "provider_key": "..." }` and the required quoted `If-Match: "<revision>"`. It accepts a database key of the matching kind, or `gateway:<model>` for `llm`. Missing, malformed or mismatched references return `invalid_provider` without advancing the revision. Bind and unlink keep revision CAS and audit atomicity.

Template relationship reads return the bound keys; a binding to a disabled Provider returns `enabled=false`. New admissions fail closed for a binding that no longer resolves. An unbound core slot (`vad`, `asr`, `llm`, `tts`) uses the server default of that type; an unbound Speaker slot stays absent.

## Server default providers

`GET /provider-defaults` lists one item per type (`vad`, `asr`, `llm`, `tts`) with the stored `provider_key`, or `null` when none is stored. `PUT /provider-defaults/{type}` with `{ "provider_key": "..." }` stores a default, checked like a Template binding. `DELETE /provider-defaults/{type}` removes it. Admission reads the defaults in the same transaction as the Device graph, so a change applies to new sessions only. A Provider that is a default cannot be disabled (409 `provider_is_default`) or deleted.

Vision has no default of its own: it uses the first loaded LLM runtime, by key, that carries the `vision` tag.

The schema has no `config` source: a binding or a default names a database provider (`provider_id`) or a Gateway Model (`gateway_model_ref`). A database from before ADR 0183 is not migrated; start from a new one.

A Gateway Model that is the `llm` default cannot be deleted (409 `provider_is_default`). A backup import clears a default that it leaves pointing at a disabled provider or a missing Gateway Model.

## Provider Health and LLM Usage

`GET /providers` items include `health` (an entry or `null`); `?health=up,degraded` filters the catalog and recomputes `total`. `GET /providers/health` returns the current process-local snapshot. `POST /providers/{key}/health/check` performs a manual probe; missing providers return 404 and disabled providers return 409.

`GET /providers/{key}/usage?range=24h|7d|30d&bucket=hour|day` returns provider totals, a time series, and model/source breakdowns for LLM providers. Other provider kinds return 400. `GET /llm-usage?range=24h|7d|30d` returns per-provider totals. Usage responses include unflushed in-memory counters; they contain metadata only and no prompts, output, or credentials. System Live keeps `v: 1` and adds `provider_health` to each `snapshot` event.
