CREATE INDEX IF NOT EXISTS ethereum_block_transactions_from_lower_idx
    ON ethereum_block_transactions (lower(from_address), block_number DESC, transaction_index DESC);

CREATE INDEX IF NOT EXISTS ethereum_block_transactions_to_lower_idx
    ON ethereum_block_transactions (lower(to_address), block_number DESC, transaction_index DESC)
    WHERE to_address IS NOT NULL;
