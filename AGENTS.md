# AGENTS.md — InDexAI Engineering Instructions

These instructions apply repository-wide. Nested AGENTS.md files may add scoped guidance but must not weaken security requirements.

## Mission

Build InDexAI as a Solana-first, multi-chain blockchain investigation and security platform. Keep the product evidence-driven, modular, and honest about coverage.

## Before changing code

1. Read README.md, this file, CONTRIBUTING.md, CODE_OF_CONDUCT.md, and relevant package documentation.
2. Inspect the existing module, tests, callers, and CI before editing.
3. Confirm whether a capability is implemented or only planned.
4. Prefer focused changes. Do not introduce services, dependencies, abstractions, or languages without a concrete requirement.

## Language boundaries

- Rust: authoritative chain adapters, RPC handling, parsing, normalization, indexing, deterministic tracing, validation, and detection.
- TypeScript: Next.js UI and presentation. Do not duplicate authoritative chain parsing in the frontend.
- Python: reserved for isolated AI/model workflows. Python output is advisory and must be schema-validated.
- PostgreSQL: durable evidence and application state. Keep migrations explicit and reviewable.

## Rust standards

- Follow the pinned toolchain and package configuration.
- Use Result<T> and anyhow::Result where appropriate; keep errors contextual and actionable.
- Avoid production unwrap(), expect(), panics, unchecked arithmetic, and silent fallback values.
- Validate external input and provider responses at boundaries.
- Prefer enums and typed identifiers over loosely matched strings.
- Keep functions small; avoid unused code and speculative abstractions.
- Do not add unsafe unless essential, documented, reviewed, and tested.
- Run cargo fmt, cargo clippy with warnings denied, and cargo test.

## Multi-chain correctness

- Qualify identifiers by chain and network; address format alone does not identify a chain.
- Preserve native semantics: Solana account/instruction semantics, EVM logs, Bitcoin UTXOs, and object/event-based chains are not interchangeable.
- Preserve raw units as integers or strings. Never use floating point for authoritative token amounts.
- Record provider, network/cluster, observation time, slot/block/checkpoint, finality/confirmation status, and source identifiers where available.
- Handle pagination, rate limits, pruned history, partial responses, and provider disagreement explicitly.
- Bound recursion, trace depth, fan-out, response size, and execution time. Detect cycles.
- Never claim complete history when only a bounded sample was fetched.
- Do not infer shielded/private transaction details or wallet ownership without evidence.

## Security and AI

- Never commit secrets, RPC credentials, private keys, seed phrases, or production data.
- Treat RPC responses, token metadata, labels, user notes, and external content as untrusted input.
- AI may summarize and hypothesize; it must not create facts, alter evidence, sign transactions, move funds, or trigger consequential actions autonomously.
- Attach evidence references to factual AI claims and clearly label uncertainty.
- Do not describe an address as malicious solely from a heuristic score.
- Fail closed on authorization, signature verification, schema validation, and security-sensitive configuration.

## Frontend standards

- Keep API calls typed and validate untrusted responses.
- Handle loading, empty, partial, and error states.
- Display chain/network identity and coverage limitations.
- Never expose backend secrets or privileged RPC credentials to browser bundles.

## Pull request workflow

- Use a focused branch and conventional commit messages.
- Update tests and documentation with behavior changes.
- Explain what changed, why, validation performed, and known limitations.
- Do not claim checks passed unless actually run.
- Never bypass failing CI or weaken security checks to get a green build.

## Required local checks

Backend:
    cd backend
    cargo fmt --all -- --check
    cargo clippy --locked --all-targets --all-features -- -D warnings
    cargo test --locked

Frontend:
    cd frontend
    npm ci
    npm run lint
    npm run test:chains
    npm run build
