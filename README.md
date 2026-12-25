# InDexAI

**InDexAI** is a blockchain investigation and indexing tool focused on helping investigators follow the movement of funds on-chain.

It is designed to go beyond a traditional blockchain explorer by organizing blockchain data around investigations, fund flows, wallet activity, token movements, and address intelligence.

> **Follow the money on-chain.**

## Table of Contents

* [About](#about)
* [What InDexAI Does](#what-indexai-does)
* [Current Capabilities](#current-capabilities)
* [Investigation Focus](#investigation-focus)
* [Supported Blockchain Data](#supported-blockchain-data)
* [Development Direction](#development-direction)
* [Engineering and Governance](#engineering-and-governance)
* [Project Status](#project-status)

## About

Blockchain explorers are useful for viewing individual transactions, but blockchain investigations often require connecting many pieces of information together.

InDexAI aims to make that process easier by turning raw blockchain activity into investigation-friendly data.

The goal is to help answer questions such as:

* Where did the funds come from?
* Where did the funds go?
* Which wallets interacted with each other?
* Which tokens moved?
* What contracts were involved?
* What happened before and after a transaction?
* Can a fund movement be followed across multiple transactions or chains?

## What InDexAI Does

InDexAI focuses on collecting and processing blockchain data that can be useful during an investigation.

The system is being developed around:

* Wallet investigation
* Transaction analysis
* Token transfer detection
* Fund-flow analysis
* Address identification
* Contract identification
* Blockchain indexing
* Cross-transaction tracing
* Cross-chain investigation
* Investigation reports

## Current Capabilities

Current development includes:

* Ethereum RPC integration
* PostgreSQL database connection
* Transaction lookup
* Transaction receipt lookup
* ERC-20 transfer indexing
* ERC-20 `Transfer` event decoding
* Dynamic ERC-20 token metadata lookup
* Solana SPL Token and Token-2022 instruction decoding with exact raw amounts
* Solana mint and decimal resolution from instruction and transaction token-balance evidence, with unresolved metadata disclosed
* Solana token transfer evidence includes the configured cluster instead of assuming mainnet-beta
* Solana transaction details classify account creation funding, token-account closure refunds when balance evidence is available, and transaction fees separately from ordinary transfers
* Solana coverage reports summarize persisted finalized observations and recorded metadata gaps while explicitly marking history as partial
* Solana address-history indexing now persists bounded finalized signature pages with an address-scoped resume cursor; indexed signatures are retrievable through the API, and indexing can be resumed one page at a time.
* Token symbol detection
* Token decimals detection
* Human-readable token amounts
* Fund-flow generation
* Fund-flow nodes and edges
* Basic address labeling
* Metadata caching during fund-flow processing
* REST API endpoints for blockchain investigation data

## Investigation Focus

InDexAI is being built with an investigator-first mindset.

The goal is not simply to display blockchain data, but to make relationships between blockchain events easier to understand.

A transaction should eventually become more than:

```text
Transaction Hash
Block
From
To
Value
```

It should help an investigator understand:

```text
Source
   ↓
Transaction
   ↓
Contract / Wallet
   ↓
Token Movement
   ↓
Destination
```

This approach is intended to make tracing suspicious or relevant fund movements easier to investigate and document.

## Supported Blockchain Data

Ethereum supports the original transaction, ERC-20 transfer and fund-flow investigation views. Additional public-data connections are available for **Solana, Bitcoin, Zcash and Monero** through the frontend chain selector and Chains page.

Coverage differs by chain. Solana and Bitcoin expose native balances and bounded activity. Zcash requires a configured node and provides address validation and public transaction records. Monero exposes public transaction metadata, not address balances or private transfer paths. Shielded/private data is not inferred or decrypted. Non-Ethereum connections do not yet include fund-flow graphs or multi-hop tracing.

See [frontend setup and chain configuration](frontend/README.md) and [backend environment examples](backend/.env.example).


### Solana address-history API

Index one bounded page for a validated Solana address (default 100 signatures, maximum 1,000):

```bash
curl -X POST http://localhost:8080/api/v1/chains/solana/addresses/<ADDRESS>/history/index \
  -H 'content-type: application/json' \
  -d '{"limit":100}'
```

Repeat the POST request to continue from the persisted cursor. The response includes the cluster, provider, page count, indexed-signature count, next cursor, and whether the provider history is exhausted. Fetch the locally indexed signatures with:

```bash
curl 'http://localhost:8080/api/v1/chains/solana/addresses/<ADDRESS>/history?limit=100'
```

This is explicit, request-driven ingestion: it does not yet run as a continuous background address indexer, decode every indexed signature into movement evidence, or prove complete historical coverage. Provider retention and rate limits still apply.

## Development Direction

The development direction is:

**Indexer → Explorer → Investigator → Multi-chain → Intelligence → AI**

The initial priority is reliable blockchain data.

AI-assisted investigation and automated explanations will come later, after the underlying blockchain data and tracing capabilities are reliable enough to support them.

## Engineering and Governance

The project roadmap, language boundaries, and phase exit criteria are documented in [ROADMAP.md](ROADMAP.md). Repository-wide engineering instructions are in [AGENTS.md](AGENTS.md). Contributors should read [CONTRIBUTING.md](CONTRIBUTING.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

GitHub Actions runs Rust and frontend quality checks, dependency security audits, and tag-based GitHub releases. Dependabot checks Rust, npm, and GitHub Actions dependencies. The triage bot labels new issues and pull requests and posts contribution guidance; it does not approve or merge changes.

## Project Status

InDexAI is currently under active development.

The project is focused on building the core indexing and investigation capabilities first before adding more advanced intelligence and AI features.

The current implementation is experimental and should not be considered a production-grade forensic platform yet.
