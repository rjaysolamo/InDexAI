CREATE TABLE IF NOT EXISTS ethereum_blocks (
    block_number BIGINT PRIMARY KEY CHECK (block_number >= 0),
    block_hash TEXT NOT NULL UNIQUE,
    parent_hash TEXT NOT NULL,
    timestamp BIGINT NOT NULL CHECK (timestamp >= 0),
    miner TEXT NOT NULL,
    gas_limit NUMERIC(78, 0) NOT NULL CHECK (gas_limit >= 0),
    gas_used NUMERIC(78, 0) NOT NULL CHECK (gas_used >= 0),
    transaction_count INTEGER NOT NULL CHECK (transaction_count >= 0),
    indexed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS ethereum_block_transactions (
    transaction_hash TEXT PRIMARY KEY,
    block_number BIGINT NOT NULL REFERENCES ethereum_blocks(block_number) ON DELETE CASCADE,
    transaction_index INTEGER NOT NULL CHECK (transaction_index >= 0),
    from_address TEXT NOT NULL,
    to_address TEXT,
    value NUMERIC(78, 0) NOT NULL CHECK (value >= 0),
    gas NUMERIC(78, 0) NOT NULL CHECK (gas >= 0),
    gas_price NUMERIC(78, 0) CHECK (gas_price >= 0),
    max_fee_per_gas NUMERIC(78, 0) CHECK (max_fee_per_gas >= 0),
    max_priority_fee_per_gas NUMERIC(78, 0) CHECK (max_priority_fee_per_gas >= 0),
    input TEXT,
    transaction_type TEXT,
    nonce BIGINT NOT NULL CHECK (nonce >= 0),
    UNIQUE (block_number, transaction_index)
);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_from_idx
    ON ethereum_block_transactions (from_address, block_number DESC);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_to_idx
    ON ethereum_block_transactions (to_address, block_number DESC)
    WHERE to_address IS NOT NULL;
