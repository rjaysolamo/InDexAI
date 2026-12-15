# InDexAI Roadmap

**AI-assisted onchain security and multi-chain blockchain forensics.**

InDexAI is evolving from a blockchain lookup and indexing application into an evidence-driven investigation platform. Solana is the first-class chain for the next engineering phase, while the platform remains multi-chain. This roadmap describes intended work, not a claim that planned capabilities already exist.

## Product principles

- Solana-first, multi-chain.
- Evidence before inference: preserve source references, timestamps, network identity, finality/confirmation context, and provider provenance.
- Deterministic core: Rust owns chain parsing, normalization, indexing, validation, tracing, and deterministic detection.
- AI as an assistant: AI may summarize validated evidence; it must not invent facts or silently change evidence.
- Human control over consequential actions.
- Privacy-aware: never infer private or shielded data that a chain does not publicly expose.
- Honest coverage: disclose provider limits, incomplete history, missing data, and confidence.

## Current baseline

The repository contains a Rust/Axum backend, PostgreSQL integration, a Next.js/TypeScript frontend, Ethereum transaction and ERC-20 investigation features, and bounded public-data lookups for Solana, Sui, Aptos, Bitcoin, Zcash, and Monero.

Important gaps in the inspected baseline:

- Solana lookup is limited to finalized native SOL balance, up to 20 recent signatures, and parsed transaction lookup (version 0).
- Non-Ethereum adapters do not yet provide the Ethereum fund-flow graph or multi-hop tracing.
- Current wallet and fund tracing functions validate input but do not compute trace results.
- AI analysis, production threat detection, alerting, and a cross-chain evidence graph are planned, not implemented.

## Phases

### Phase 0 — Governance and engineering foundation
- [x] Define multi-chain product direction and roadmap.
- [x] Add repository-wide agent instructions.
- [x] Add contributor and conduct policies.
- [x] Add CI, release automation, dependency updates, and GitHub triage automation.
- [ ] Configure branch protection and required status checks in repository settings.
- [ ] Select deployment targets before adding deployment secrets or workflows.

### Phase 1 — Solana investigation foundation
- [ ] Define chain-neutral evidence, transaction, asset movement, account, and trace models.
- [ ] Add Solana address and transaction validation with explicit cluster identity.
- [ ] Decode native SOL and SPL Token / Token-2022 transfers.
- [ ] Handle versioned transactions, address lookup tables, inner instructions, fees, failed transactions, and missing metadata.
- [ ] Add bounded, cursor-aware history ingestion with provider rate-limit handling.
- [ ] Persist indexed observations and source provenance in PostgreSQL.
- [ ] Implement deterministic, bounded multi-hop tracing with cycle detection and resource limits.
- [ ] Add fixture tests for transfers, swaps, program interactions, failed transactions, and malformed provider responses.
- [ ] Expose coverage and completeness notices in API responses and UI.

**Exit criteria:** users can investigate a Solana address or signature, inspect normalized asset movements, and reproduce a bounded trace with source evidence and explicit coverage limitations.

### Phase 2 — Multi-chain normalization
- [ ] Define a stable chain adapter contract and chain-qualified identifiers.
- [ ] Bring Ethereum and EVM observations into the shared evidence model.
- [ ] Add Bitcoin UTXO-aware movement and trace semantics.
- [ ] Extend Sui and Aptos event/object/resource coverage.
- [ ] Preserve chain-specific semantics instead of flattening unlike models into false equivalence.
- [ ] Correlate cross-chain events only with explicit evidence such as bridge contracts or message identifiers.
- [ ] Add provider health, retries, backoff, pagination, and coverage reporting.

### Phase 3 — Threat intelligence and deterministic detection
- [ ] Build versioned, sourced address/entity labels with attribution and review history.
- [ ] Add explainable rules for suspicious transaction patterns.
- [ ] Add configurable risk indicators with evidence links and confidence rationale.
- [ ] Separate indicators, analyst judgments, and confirmed facts.
- [ ] Add false-positive feedback, regression fixtures, and alert subscriptions.

### Phase 4 — AI-assisted investigation
- [ ] Add an isolated Python analysis service when a concrete model workflow is defined.
- [ ] Pass normalized, provenance-bearing evidence to AI; do not give models unrestricted RPC or database authority.
- [ ] Validate structured model outputs at the Rust/API boundary.
- [ ] Attach evidence references to factual claims and label hypotheses and uncertainty.
- [ ] Defend against prompt injection in untrusted labels, metadata, and external content.
- [ ] Add evaluation datasets, quality gates, privacy controls, and cost limits.

### Phase 5 — Operations and production readiness
- [ ] Add durable indexing jobs, retries, idempotency, and replay.
- [ ] Add OpenTelemetry traces, metrics, structured logs, and dashboards.
- [ ] Add authentication, authorization, tenant isolation, and audit trails before multi-user deployment.
- [ ] Add retention, export, deletion, backup, and recovery policies.
- [ ] Add load, resilience, and security testing.
- [ ] Define deployment, migration, rollback, and incident-response procedures.
- [ ] Conduct an independent security review before making production security claims.

## Language and service boundaries

| Area | Technology | Responsibility |
| --- | --- | --- |
| Chain adapters, indexing, normalization, tracing, deterministic detection | Rust | Authoritative |
| HTTP API | Rust / Axum | Authoritative API boundary |
| Web dashboard | TypeScript / Next.js | Presentation and workflows |
| AI analysis service (future) | Python | Advisory only; no source-of-truth writes |
| Persistence | PostgreSQL | Durable observations, cases, evidence |
| Cache / job coordination (when justified) | Redis | Derived cache and transient coordination |
| Packaging | Docker | Reproducible service builds |
| Telemetry | OpenTelemetry | Observability |

Do not add a language, database, queue, or service until a roadmap requirement justifies its operational cost. Keep the application modular; split services only when isolation or scaling requires it.

## Definition of done

- Tests cover success, failure, malformed input, and provider edge cases.
- Formatting, linting, tests, and applicable security checks pass.
- API and UI disclose data coverage and provider limitations.
- No secrets, private keys, seed phrases, or credentials are committed.
- No unsupported attribution or unverified malicious-activity claims.
- Documentation and examples match shipped behavior.
- Changes are reviewed through a pull request; CI is green before merge.
