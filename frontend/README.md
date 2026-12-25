# InDexAI frontend

## Run locally

Requires Node.js 20.9+ and a recent stable Rust toolchain (edition 2024).

1. Start PostgreSQL and create the `indexai` database.
2. In `backend`, copy `.env.example` to `.env`, set `DATABASE_URL` and `RPC_URL`, and run `cargo run --locked`.
3. In `frontend`, run `npm ci`, copy `.env.example` to `.env.local`, and run `npm run dev -- --hostname 0.0.0.0`.
4. Open http://localhost:3000. The header reports API reachability; it does not certify the RPC provider or database health.

`API_URL` is the Rust API origin, defaulting to `http://127.0.0.1:8080`. Set it in the **Next.js server** environment in deployments. The older `NEXT_PUBLIC_API_URL` is still accepted as a fallback. Browser requests use `/api/backend/...` on the frontend origin; no browser CORS configuration or publicly exposed backend port is required. Restart Next.js after changing environment variables.

The backend requires PostgreSQL and a reachable RPC provider during startup. Its default public Ethereum RPC supports standard Ethereum methods. **Wallet activity requires an RPC URL supporting `alchemy_getAssetTransfers`**, such as an Ethereum Alchemy endpoint. Without that method, labels still load and activity shows an error. Never put an RPC API key in a `NEXT_PUBLIC_` variable.

## Connected capabilities

| Backend route | Frontend entry point |
| --- | --- |
| `/health` | Live API status in the header (checks every 30 seconds) |
| `/api/v1/addresses/{address}` | Address labels and provenance |
| `/api/v1/addresses/{address}/transactions` | Wallet activity and direction filters |
| `/api/v1/transactions/{hash}` | Transaction details and status |
| `/api/v1/transactions/{hash}/fund-flow` | Transaction fund-flow visualization |
| `/api/v1/transactions/{hash}/logs` | Decoded ERC-20 transfers with raw base-unit amounts |
| `/api/v1/indexer/erc20/{from}/{to}` | Indexer → Scan transfers (inclusive, at most 100 blocks) |
| `/api/v1/blocks/{number}` | Indexer → Validate block |
| `/api/v1/investigations/{target}` | Saved case evidence → Initialize trace |

The backend root `/` is an API identification string, not an investigation operation.

Block requests currently only validate a number. Investigation initialization calls the existing wallet/fund tracing functions, which do not yet produce trace results. These limitations are shown in the UI. Case notebooks, notes, and recent visits remain in browser storage: the backend does not provide case CRUD or persistence endpoints. No server persistence is implied by initializing a trace.

Provider failures return HTTP 502 with a safe error message; invalid scan ranges and zero block requests return HTTP 400. A missing transaction remains a successful lookup with `transaction: null`. Auxiliary failures do not hide successfully loaded transaction details or wallet labels. Requests have deadlines (5 seconds for health, 60 seconds for data; the browser proxy times out after 55 seconds). Reduce the scan range if token metadata lookups take too long.

## Checks

```bash
# frontend
npm run lint
npm run build

# backend
cargo fmt --check
cargo test --locked
```

## Solana, Bitcoin, Zcash and Monero

Open **Chains** to check each provider connection. Search now has a chain selector; for the new chains, explicitly choose **Address** or **Transaction**. Detail pages, recent activity and case evidence retain the chain and lookup type. Existing Ethereum bookmarks and browser notebooks remain compatible. Base58 identifiers retain their case.

Configure these variables in **backend/.env**, never in the browser:

| Chain | Variable / protocol | Default | Available lookup data |
| --- | --- | --- | --- |
| Solana | `SOLANA_RPC_URL` / JSON-RPC | `https://api.mainnet-beta.solana.com` | Finalized native SOL balance, 20 recent signatures, parsed transactions up to version 1 |
| Bitcoin | `BITCOIN_API_URL` / Esplora REST | `https://blockstream.info/api` | Confirmed balance, unconfirmed balance change, first page of address history, transaction inputs/outputs |
| Zcash | `ZCASH_RPC_URL` / zcashd-compatible JSON-RPC | **No default: configure a node** | Transparent/Sprout/Sapling/unified address validation and public transaction data |
| Monero | `MONERO_RPC_URL` / daemon HTTP RPC | `https://xmr-node.cakewallet.com:18081` | Public transaction metadata and daemon height; no public address balance/history |

Defaults use mainnet. The identifier checks accept mainnet formats, not testnet addresses. Keep overrides on the intended network; connection checks report provider reachability and latest position, not independent consensus verification. Public endpoints can rate-limit or prune history. An empty URL disables a connection. Endpoint URLs and credentials are not returned to the browser. Each upstream request has a 12-second deadline. Restart the Rust API after changing environment variables. An unavailable Ethereum RPC at startup no longer prevents the other configured chains from serving requests (PostgreSQL is still required).

For an authenticated Zcash node, also set `ZCASH_RPC_USER` and `ZCASH_RPC_PASSWORD`. Enable `txindex=1` and complete indexing to retrieve historical transactions. Unified addresses use `z_listunifiedreceivers`; transparent addresses use `validateaddress`; Sprout/Sapling use `z_validateaddress`. Only validation results are returned, not wallet ownership metadata from the node. No Zcash node or real credentials are bundled.

Bitcoin expects an **Esplora API**, not a Bitcoin Core RPC URL. Monero expects the daemon root URL (without `/json_rpc`); the application uses `/get_info` and `/get_transactions`, never wallet RPC.

### Privacy and coverage

Monero does not publish address balances or address transaction histories. Address searches display that limitation without sending the address to a daemon; only the identifier format is checked, not its checksum. Transaction lookups show publicly available metadata. RingCT zero placeholders are not interpreted as zero transferred value. Zcash shielded sender/recipient/amount information cannot be recovered from public commitments or ciphertext. The application does not request, import or store view keys, spending keys or seed phrases.

These connections provide public lookups. Ethereum ERC-20 scanning, label resolution, fund-flow graphs and trace initialization remain Ethereum-specific. Other chains do not gain those features simply by being connected. Native balances exclude other tokens, and activity is bounded by each provider's first page rather than claimed as complete. Missing activity or balance requests produce coverage notices. Case notebooks still use browser storage and are not synced to a server.

### New API routes

- `GET /api/v1/chains` — configured connections and coverage (no URLs/secrets).
- `GET /api/v1/chains/{chain}/status` — live provider connection and latest position.
- `GET /api/v1/chains/solana/coverage` — persisted finalized/canonical/orphaned transaction observations and metadata-gap counts for the configured cluster. The report is always marked partial and does not claim complete history.
- `GET /api/v1/chains/solana/addresses/{address}/history` — locally indexed signature history and its resume checkpoint.
- `POST /api/v1/chains/solana/addresses/{address}/history/index` — index the next bounded finalized signature page.
- `GET /api/v1/chains/solana/addresses/{address}/movements` — read persisted native SOL and SPL / Token-2022 movements.
- `POST /api/v1/chains/solana/addresses/{address}/movements/decode` — decode a bounded batch of signatures already indexed for the address.
- `POST /api/v1/chains/solana/addresses/{address}/trace` — trace bounded outgoing movement evidence across already-indexed wallet histories.
- `GET /api/v1/chains/{chain}/{address|transaction}/{identifier}` — normalized public details and bounded activity.

Solana transaction lookups also return a `solana_observation` object when the finalized blockhash has been reconciled and its observation can be read from PostgreSQL. It includes the cluster, signature, slot, blockhash, provider, commitment, canonical/orphaned status, and revision. This is provider-backed persisted context; it is not an independent consensus verification. If reconciliation or persistence is unavailable, the response includes a coverage notice instead. Transaction lookups declare support through transaction version 1 and retry temporary provider failures or null results up to three times with bounded backoff. A transaction absent from the provider returns 404; pruned or unavailable history returns 410; an unsupported transaction version returns 501. These statuses describe provider availability, not proof that a signature never existed. Failed Solana transaction lookups are persisted as metadata gaps with provider, classification (missing, pruned, malformed, unsupported, or provider unavailable), attempt count, and a bounded next-retry time for recoverable failures. Malformed payloads are recorded as non-retryable because repeating the same invalid response does not recover missing evidence. A successful later lookup resolves the gap. Query `GET /api/v1/chains/solana/metadata-gaps/{signature}` to inspect its status and coverage warning. The backend automatically checks due recoverable gaps every 30 seconds in batches of up to 10, using a ten-minute claim lease so multiple instances do not process the same row concurrently. Retry attempts are capped at eight per gap with bounded exponential backoff. A successful retry stores the recovered provider transaction JSON in `recovered_metadata` and marks the gap resolved; the gap endpoint includes that evidence. The worker runs only when a Solana provider is configured. This remains provider-backed recovery, not a guarantee of complete historical coverage.

The frontend proxies only the listed read operations and the three bounded Solana indexing/decode/trace POST operations. It does not expose a general RPC gateway. Unknown chains/absent data return 404, invalid identifiers return 400, unconfigured providers return 503, and upstream failures return 502. For Zcash, a transaction unavailable from the node's index returns 404 with an indexing hint.

Additional checks (Node 24+ for the native TypeScript test runner):

```bash
npm run test:chains
```

The frontend and Rust tests share `data/chain-targets.json`. Backend tests cover each provider protocol, exact native-unit conversion, missing data, sanitization, private-chain limits, Zcash unified validation and Basic authentication using synthetic fixtures.


### Solana wallet activity workflow

Open a Solana address page to see **Solana wallet activity**. The page reads the persisted address-history checkpoint and movement rows from PostgreSQL. Use **Index next 100 signatures** to ingest another finalized provider page, then **Decode next 4 signatures** repeatedly while indexed signatures remain undecoded. The panel displays native SOL and SPL / Token-2022 transfer evidence with raw-amount formatting, counterparty, slot, provider cluster, and a transaction link.

This workflow is request-driven, not a continuous indexer. It decodes only signatures already persisted for that address and the configured cluster. The **Outgoing wallet trace** panel runs the bounded persisted-evidence trace for the loaded wallet and shows each hop, transaction reference, and per-address indexing coverage. A destination with no stored decoded history remains a partial endpoint; the trace does not automatically index destination wallets. The panel remains available if the separate live address lookup fails, because persisted history and movement endpoints are independent of that lookup. Movement decoding isolates transaction-level failures: unavailable or malformed signatures are recorded as metadata gaps and deferred so they do not block later signatures in the same wallet history. Retryable gaps are handled by the metadata recovery worker; successfully recovered signatures become eligible for a later decode batch. Provider retention, rate limits, and transaction availability constrain coverage; no complete-history claim is made.
