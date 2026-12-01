-- An app's picture, uploaded by its maker in Settings → Developer: shown on the consent page,
-- in Connected apps and on the app's own row. PNG, JPEG or WebP, 256 KB at most (oauth.rs
-- checks the bytes, not the name). Served at /oauth/apps/{client_id}/logo, which logo_url then
-- points at with a version, so a new picture is never stuck behind an old cached one.
ALTER TABLE oauth_apps
    ADD COLUMN logo bytea CHECK (logo IS NULL OR length(logo) <= 262144),
    ADD COLUMN logo_type text CHECK (logo_type IN ('image/png', 'image/jpeg', 'image/webp')),
    ADD CONSTRAINT oauth_apps_logo_whole CHECK ((logo IS NULL) = (logo_type IS NULL));

-- logo_url is now either a link the app gave when it was made, or the address above.
ALTER TABLE oauth_apps DROP CONSTRAINT oauth_apps_logo_url_check;
ALTER TABLE oauth_apps ADD CONSTRAINT oauth_apps_logo_url_check
    CHECK (logo_url LIKE 'https://%' OR logo_url LIKE '/oauth/apps/%/logo?v=%');
