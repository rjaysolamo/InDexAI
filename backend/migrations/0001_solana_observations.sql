CREATE TABLE IF NOT EXISTS solana_observations (
    cluster TEXT NOT NULL CHECK (cluster IN ('mainnet-beta', 'devnet', 'testnet')),
    signature TEXT NOT NULL,
    slot BIGINT NOT NULL CHECK (slot >= 0),
    blockhash TEXT NOT NULL,
    provider TEXT NOT NULL,
    commitment TEXT NOT NULL CHECK (commitment IN ('processed', 'confirmed', 'finalized')),
    status TEXT NOT NULL CHECK (status IN ('canonical', 'orphaned')),
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    finalized_at TIMESTAMPTZ,
    orphaned_at TIMESTAMPTZ,
    revision BIGINT NOT NULL DEFAULT 1 CHECK (revision > 0),
    PRIMARY KEY (cluster, signature, blockhash),
    CHECK ((status = 'orphaned') = (orphaned_at IS NOT NULL))
);

CREATE UNIQUE INDEX IF NOT EXISTS solana_one_canonical_observation
    ON solana_observations (cluster, signature)
    WHERE status = 'canonical';

CREATE INDEX IF NOT EXISTS solana_observations_slot
    ON solana_observations (cluster, slot);

CREATE TABLE IF NOT EXISTS solana_observation_events (
    id BIGSERIAL PRIMARY KEY,
    cluster TEXT NOT NULL,
    signature TEXT NOT NULL,
    blockhash TEXT NOT NULL,
    event_type TEXT NOT NULL CHECK (
        event_type IN ('observed', 'commitment_advanced', 'orphaned', 'recanonicalized')
    ),
    commitment TEXT NOT NULL CHECK (commitment IN ('processed', 'confirmed', 'finalized')),
    provider TEXT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (cluster, signature, blockhash)
        REFERENCES solana_observations (cluster, signature, blockhash)
);

CREATE INDEX IF NOT EXISTS solana_observation_events_lookup
    ON solana_observation_events (cluster, signature, id);
