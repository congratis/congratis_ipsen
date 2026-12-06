-- Initial PostgreSQL schema for Congratis.
-- This migration is intentionally additive to the repository: the application
-- continues to use RethinkDB until the separately planned PG4 cutover.

CREATE TABLE campaigns (
    id TEXT PRIMARY KEY,
    name VARCHAR(100) NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    status TEXT NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'deleting')),
    phase TEXT NOT NULL DEFAULT 'writing'
        CHECK (phase IN ('writing', 'voting', 'presentation')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deletion_avatar_filenames TEXT[]
);

CREATE TABLE invitations (
    campaign_id TEXT NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    slot_number SMALLINT NOT NULL CHECK (slot_number BETWEEN 1 AND 35),
    token_hash TEXT NOT NULL
        CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    activated_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    deactivated_at TIMESTAMPTZ,
    CONSTRAINT invitations_revoked_before_activation_check
        CHECK (revoked_at IS NULL OR activated_at IS NULL),
    CONSTRAINT invitations_state_timestamps_check
        CHECK (
            (activated_at IS NULL OR activated_at >= created_at)
            AND (revoked_at IS NULL OR revoked_at >= created_at)
            AND (deactivated_at IS NULL OR deactivated_at >= created_at)
            AND (deactivated_at IS NULL OR activated_at IS NULL OR deactivated_at >= activated_at)
        ),
    PRIMARY KEY (campaign_id, slot_number),
    CONSTRAINT invitations_token_hash_unique UNIQUE (token_hash)
);

CREATE TABLE greetings (
    campaign_id TEXT NOT NULL,
    slot_number SMALLINT NOT NULL,
    surname TEXT NOT NULL
        CHECK (char_length(btrim(surname)) BETWEEN 1 AND 80),
    first_name TEXT NOT NULL
        CHECK (char_length(btrim(first_name)) BETWEEN 1 AND 80),
    message TEXT NOT NULL
        CHECK (char_length(btrim(message)) BETWEEN 1 AND 500),
    avatar_filename TEXT,
    submitted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (campaign_id, slot_number),
    CONSTRAINT greetings_invitation_fk
        FOREIGN KEY (campaign_id, slot_number)
        REFERENCES invitations (campaign_id, slot_number)
        ON DELETE CASCADE
);

CREATE TABLE auth_sessions (
    id TEXT PRIMARY KEY CHECK (id ~ '^[0-9a-f]{64}$'),
    role TEXT NOT NULL CHECK (role IN ('admin', 'participant')),
    admin_subject TEXT,
    campaign_id TEXT,
    participant_number SMALLINT,
    csrf_hash TEXT NOT NULL CHECK (csrf_hash ~ '^[0-9a-f]{64}$'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    CONSTRAINT auth_sessions_time_order_check
        CHECK (expires_at > created_at AND (revoked_at IS NULL OR revoked_at >= created_at)),
    CONSTRAINT auth_sessions_scope_check CHECK (
        (role = 'admin'
            AND admin_subject IS NOT NULL
            AND btrim(admin_subject) <> ''
            AND campaign_id IS NULL
            AND participant_number IS NULL)
        OR
        (role = 'participant'
            AND admin_subject IS NULL
            AND campaign_id IS NOT NULL
            AND participant_number IS NOT NULL
            AND participant_number BETWEEN 1 AND 35)
    ),
    CONSTRAINT auth_sessions_invitation_fk
        FOREIGN KEY (campaign_id, participant_number)
        REFERENCES invitations (campaign_id, slot_number)
        ON DELETE CASCADE
);

CREATE INDEX auth_sessions_active_expiry_idx
    ON auth_sessions (expires_at)
    WHERE revoked_at IS NULL;

-- Lets cleanup workers efficiently remove explicitly revoked sessions.
CREATE INDEX auth_sessions_revoked_idx
    ON auth_sessions (revoked_at)
    WHERE revoked_at IS NOT NULL;

-- PostgreSQL does not automatically index the referencing side of a foreign key.
-- This index keeps invitation/campaign cascades from scanning the full session table.
CREATE INDEX auth_sessions_campaign_participant_idx
    ON auth_sessions (campaign_id, participant_number);

CREATE TABLE greeting_likes (
    campaign_id TEXT NOT NULL,
    target_number SMALLINT NOT NULL,
    voter_number SMALLINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (campaign_id, target_number, voter_number),
    CONSTRAINT greeting_likes_not_self CHECK (target_number <> voter_number),
    CONSTRAINT greeting_likes_target_fk
        FOREIGN KEY (campaign_id, target_number)
        REFERENCES greetings (campaign_id, slot_number)
        ON DELETE CASCADE,
    CONSTRAINT greeting_likes_voter_fk
        FOREIGN KEY (campaign_id, voter_number)
        REFERENCES invitations (campaign_id, slot_number)
        ON DELETE CASCADE
);

CREATE INDEX greeting_likes_campaign_voter_idx
    ON greeting_likes (campaign_id, voter_number);

CREATE TABLE event_outbox (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    campaign_id TEXT REFERENCES campaigns(id) ON DELETE SET NULL,
    event_type TEXT NOT NULL CHECK (event_type <> ''),
    payload JSONB NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    dispatched_at TIMESTAMPTZ
);

CREATE INDEX event_outbox_pending_idx
    ON event_outbox (id)
    WHERE dispatched_at IS NULL;

-- Supports campaign deletion and its ON DELETE SET NULL on outbox rows.
CREATE INDEX event_outbox_campaign_idx
    ON event_outbox (campaign_id);
