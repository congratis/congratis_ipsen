-- Give each greeting a stable opaque public identifier. Participant slot numbers
-- remain internal and are never exposed by the voting projection.
ALTER TABLE greetings
    ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid();

CREATE UNIQUE INDEX greetings_public_id_unique ON greetings (id);
