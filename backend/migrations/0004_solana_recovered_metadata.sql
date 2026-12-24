ALTER TABLE solana_metadata_gaps
    ADD COLUMN IF NOT EXISTS recovered_metadata JSONB;

