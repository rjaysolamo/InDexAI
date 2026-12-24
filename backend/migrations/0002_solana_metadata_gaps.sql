CREATE TABLE IF NOT EXISTS solana_metadata_gaps (
    cluster TEXT NOT NULL CHECK (cluster IN ('mainnet-beta', 'devnet', 'testnet')),
    signature TEXT NOT NULL,
    provider TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN ('missing', 'pruned', 'unsupported', 'provider_unavailable')
    ),
    retryable BOOLEAN NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 1 CHECK (attempts > 0),
    first_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    next_retry_at TIMESTAMPTZ,
    resolved_at TIMESTAMPTZ,
    last_http_status SMALLINT NOT NULL,
    PRIMARY KEY (cluster, signature),
    CHECK ((resolved_at IS NOT NULL) = (next_retry_at IS NULL OR NOT retryable))
);

CREATE INDEX IF NOT EXISTS solana_metadata_gaps_due
    ON solana_metadata_gaps (next_retry_at)
    WHERE resolved_at IS NULL AND retryable;
