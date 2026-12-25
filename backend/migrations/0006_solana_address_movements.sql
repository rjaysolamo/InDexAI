CREATE TABLE IF NOT EXISTS solana_address_movement_decodes (
    cluster TEXT NOT NULL,
    address TEXT NOT NULL,
    signature TEXT NOT NULL,
    provider TEXT NOT NULL,
    movement_count INTEGER NOT NULL DEFAULT 0 CHECK (movement_count >= 0),
    decoded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, address, signature),
    FOREIGN KEY (cluster, address, signature)
        REFERENCES solana_address_history_signatures (cluster, address, signature)
        ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS solana_address_movements (
    cluster TEXT NOT NULL,
    address TEXT NOT NULL,
    signature TEXT NOT NULL,
    movement_index INTEGER NOT NULL CHECK (movement_index >= 0),
    slot BIGINT NOT NULL CHECK (slot >= 0),
    kind TEXT NOT NULL CHECK (kind IN ('native_transfer', 'token_transfer')),
    program TEXT NOT NULL,
    source TEXT NOT NULL,
    destination TEXT NOT NULL,
    mint TEXT,
    raw_amount TEXT NOT NULL CHECK (raw_amount ~ '^[0-9]+$'),
    decimals SMALLINT CHECK (decimals BETWEEN 0 AND 255),
    instruction_index INTEGER NOT NULL CHECK (instruction_index >= 0),
    inner_instruction_index INTEGER CHECK (inner_instruction_index >= 0),
    provider TEXT NOT NULL,
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, address, signature, movement_index),
    FOREIGN KEY (cluster, address, signature)
        REFERENCES solana_address_movement_decodes (cluster, address, signature)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS solana_address_movements_activity
    ON solana_address_movements (cluster, address, slot DESC, signature, movement_index);
