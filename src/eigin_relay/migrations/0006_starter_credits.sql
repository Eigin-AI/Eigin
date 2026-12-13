ALTER TABLE wallets ADD COLUMN expires_at TIMESTAMPTZ;

-- Lifetime issuance is independent of spending, expiry and deployment.
CREATE TABLE starter_issuance (
    origin TEXT NOT NULL,
    bundle_id TEXT NOT NULL,
    issued_millicredits BIGINT NOT NULL DEFAULT 0 CHECK (issued_millicredits >= 0),
    PRIMARY KEY (origin, bundle_id)
);
