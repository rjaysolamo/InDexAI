ALTER TABLE solana_metadata_gaps
    DROP CONSTRAINT IF EXISTS solana_metadata_gaps_status_check;

ALTER TABLE solana_metadata_gaps
    ADD CONSTRAINT solana_metadata_gaps_status_check
    CHECK (status IN ('missing', 'pruned', 'malformed', 'unsupported', 'provider_unavailable'));
