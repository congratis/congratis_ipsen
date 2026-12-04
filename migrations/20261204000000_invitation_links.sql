-- Permanent admin access to participant links.
-- token_epoch makes an invitation token derivable (HMAC of server secret, campaign,
-- slot and epoch) so only the hash is stored; reissue increments the epoch.
-- entry_count / last_entry_at back the admin "links" page.
ALTER TABLE invitations
    ADD COLUMN token_epoch INTEGER NOT NULL DEFAULT 0 CHECK (token_epoch >= 0),
    ADD COLUMN entry_count INTEGER NOT NULL DEFAULT 0 CHECK (entry_count >= 0),
    ADD COLUMN last_entry_at TIMESTAMPTZ;

UPDATE invitations
   SET entry_count = 1, last_entry_at = activated_at
 WHERE activated_at IS NOT NULL;

