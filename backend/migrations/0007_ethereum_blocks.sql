CREATE TABLE IF NOT EXISTS ethereum_blocks (
    block_number BIGINT PRIMARY KEY CHECK (block_number >= 0),
    block_hash TEXT NOT NULL UNIQUE,
    parent_hash TEXT NOT NULL,
    timestamp BIGINT NOT NULL CHECK (timestamp >= 0),
    miner TEXT NOT NULL,
    gas_limit BIGINT NOT NULL CHECK (gas_limit >= 0),
    gas_used BIGINT NOT NULL CHECK (gas_used >= 0),
    transaction_count INTEGER NOT NULL CHECK (transaction_count >= 0),
    indexed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS ethereum_block_transactions (
    transaction_hash TEXT NOT NULL,
    block_number BIGINT NOT NULL REFERENCES ethereum_blocks(block_number) ON DELETE CASCADE,
    transaction_index INTEGER NOT NULL CHECK (transaction_index >= 0),
    from_address TEXT NOT NULL,
    to_address TEXT,
    value TEXT NOT NULL,
    gas TEXT NOT NULL,
    gas_price TEXT,
    max_fee_per_gas TEXT,
    max_priority_fee_per_gas TEXT,
    input TEXT,
    transaction_type TEXT,
    nonce BIGINT NOT NULL CHECK (nonce >= 0),
    PRIMARY KEY (block_number, transaction_hash),
    UNIQUE (block_number, transaction_index)
);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_hash_idx
    ON ethereum_block_transactions (transaction_hash);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_from_idx
    ON ethereum_block_transactions (from_address, block_number DESC);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_to_idx
    ON ethereum_block_transactions (to_address, block_number DESC)
    WHERE to_address IS NOT NULL;
