# InDexAI Engineering Guide

These instructions apply to the entire repository. Follow more specific guidance in nested `AGENTS.md` files when present, provided it does not weaken these requirements.

## Project direction

InDexAI is an evidence-driven, Solana-first, multi-chain blockchain investigation platform. Prefer accurate, reproducible blockchain data over speculative intelligence features.

## Before making changes

1. Read `README.md`, `ROADMAP.md`, `CONTRIBUTING.md`, and relevant package documentation when available.
2. Inspect the target module, its callers, existing tests, and related CI workflows.
3. Confirm whether the requested capability exists, is incomplete, or is only planned.
4. Search for existing implementations before adding new modules or dependencies.
5. Keep changes focused. Avoid unrelated refactors and speculative abstractions.

## Language and responsibility boundaries

- **Rust:** authoritative RPC handling, chain parsing, validation, normalization, indexing, deterministic tracing, and detection.
- **TypeScript:** Next.js frontend, presentation, and user workflows. Do not duplicate authoritative chain parsing in the browser.
- **Python:** reserved for isolated AI/model workflows with a concrete requirement. AI output is advisory and must be validated before use.
- **PostgreSQL:** durable application state and investigation evidence. Keep schema changes explicit and migration-backed.

Do not add another service, language, database, queue, or dependency without a concrete need and documented operational trade-off.

## Rust standards

- Use the pinned stable toolchain from `rust-toolchain.toml`.
- Prefer `Result<T>` and contextual `anyhow::Result` errors where appropriate.
- Avoid production `unwrap()`, `expect()`, panics, unchecked arithmetic, and silent fallback values.
- Validate external input and provider responses at trust boundaries.
- Preserve exact integer/string representations for token amounts; never use floating point for authoritative values.
- Prefer clear, small functions and existing project patterns.
- Do not introduce `unsafe` unless essential, documented, reviewed, and tested.
- Avoid unused code, dependencies, and broad refactors.

## Blockchain correctness and evidence

- Qualify identifiers by chain and network; an address string alone is not a globally unique identity.
- Preserve chain-specific semantics (for example, Solana instructions, EVM logs, Bitcoin UTXOs, and object/event-based chains).
- Record provider provenance, network, observation time, slot/block/checkpoint, and confirmation/finality context where available.
- Handle pagination, rate limits, pruned history, partial responses, and provider disagreement explicitly.
- Bound trace depth, fan-out, response size, and execution time; detect cycles.
- Never claim complete history when only a bounded sample was fetched.
- Never infer shielded/private transaction details or wallet ownership without evidence.

## Security and privacy

- Never commit credentials, API keys, private keys, seed phrases, or production investigation data.
- Treat RPC responses, token metadata, labels, user notes, and external content as untrusted input.
- Fail closed for authorization, validation, signature verification, and security-sensitive configuration.
- Do not label an address malicious based only on a heuristic score.
- AI must not modify source evidence, sign transactions, move funds, or autonomously perform consequential actions.

## Frontend standards

- Keep API calls typed and validate untrusted responses.
- Provide loading, empty, partial, unsupported, and error states.
- Display chain/network identity and data-coverage limitations.
- Keep privileged RPC credentials and secrets server-side; never expose them through `NEXT_PUBLIC_` variables.

## Testing and validation

Run the relevant checks for every change. Before proposing a merge, run all applicable repository checks:

Backend (from `backend/`):
```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```

Frontend (from `frontend/`):
```sh
npm ci
npm run lint
npm run test:chains
npm run build
```

Add focused tests for changed behavior, including malformed input and provider failure cases. Do not claim a command passed unless it was actually run. Do not bypass or weaken a failing CI check to obtain a green result.

## Pull request expectations

- Use a focused branch and a conventional commit message.
- Explain what changed and why, exact validation commands/results, chain/network coverage, security impact, and known limitations.
- Update documentation and coverage notices when behavior changes.
- Keep PRs reviewable and do not merge while required checks are failing.
