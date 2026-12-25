CREATE TABLE IF NOT EXISTS solana_address_history_checkpoints (
    cluster TEXT NOT NULL CHECK (cluster IN ('mainnet-beta', 'devnet', 'testnet')),
    address TEXT NOT NULL,
    provider TEXT NOT NULL,
    next_before TEXT,
    pages_indexed BIGINT NOT NULL DEFAULT 0 CHECK (pages_indexed >= 0),
    signatures_indexed BIGINT NOT NULL DEFAULT 0 CHECK (signatures_indexed >= 0),
    exhausted BOOLEAN NOT NULL DEFAULT FALSE,
    last_indexed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, address)
);

CREATE TABLE IF NOT EXISTS solana_address_history_signatures (
    cluster TEXT NOT NULL,
    address TEXT NOT NULL,
    signature TEXT NOT NULL,
    slot BIGINT NOT NULL CHECK (slot >= 0),
    succeeded BOOLEAN NOT NULL,
    provider TEXT NOT NULL,
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, address, signature),
    FOREIGN KEY (cluster, address)
        REFERENCES solana_address_history_checkpoints (cluster, address)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS solana_address_history_signatures_slot
    ON solana_address_history_signatures (cluster, address, slot DESC);

CREATE INDEX IF NOT EXISTS solana_address_history_checkpoints_updated
    ON solana_address_history_checkpoints (cluster, updated_at DESC);
