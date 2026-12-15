# Contributing to InDexAI

Thank you for helping improve InDexAI. Contributions should make blockchain investigations more accurate, reproducible, secure, and understandable.

## Before opening an issue

- Search existing issues and pull requests.
- Include the affected chain and network (mainnet, testnet, devnet, etc.).
- Provide a minimal reproduction, sanitized logs, and expected versus actual behavior.
- Never include API keys, RPC credentials, private keys, seed phrases, personal data, or non-public investigation data.

## Development setup

Requirements:
- Stable Rust toolchain with rustfmt and clippy.
- Node.js 22 and npm for the frontend.
- PostgreSQL for backend integration and local application runs.
- Docker is recommended for reproducible local dependencies.

Backend:

    cd backend
    cp .env.example .env
    # Set local DATABASE_URL and RPC_URL in .env.
    cargo check --locked
    cargo test --locked

Frontend:

    cd frontend
    npm ci
    cp .env.example .env.local
    npm run lint
    npm run test:chains
    npm run build

Do not commit local environment files.

## Contribution workflow

1. Open or select an issue describing the problem or feature.
2. Create a focused branch, e.g. feat/solana-token-transfers or fix/provider-timeout.
3. Keep changes small and avoid unrelated refactoring.
4. Add or update tests for behavior changes and edge cases.
5. Update documentation and coverage notices when behavior changes.
6. Run applicable checks below.
7. Open a pull request using the repository template and link the related issue.

## Required checks

Rust backend:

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

Run all relevant checks when a change crosses service boundaries.

## Engineering expectations

- Prefer typed, validated data models and explicit errors.
- Preserve integer precision for onchain amounts.
- Include chain and network identity in identifiers and evidence.
- Treat provider data and external metadata as untrusted.
- Make pagination and incomplete history visible.
- Add fixture-based tests for provider responses and malformed data.
- Do not introduce unsupported claims about wallet ownership, malicious intent, or private transactions.
- AI-generated analysis must cite evidence and remain advisory.
- Do not add dependencies without explaining why they are needed.

## Pull request requirements

A pull request should include:
- What changed and why.
- Important implementation details.
- Exact validation commands and results.
- Limitations, provider coverage, and migrations.
- Security impact, including data exposure, permissions, and secrets.

Keep PRs reviewable. Do not mark checks as passing unless they ran successfully. Do not merge while required checks are failing.

## Reporting vulnerabilities

Do not publish exploitable vulnerability details in a public issue. Use GitHub private vulnerability reporting if enabled. If unavailable, contact maintainers privately through a verified channel. Do not include secrets or live victim data.
