-- Providers live only in the database (ADR 0171): the config file no longer declares instances,
-- so references to them are removed. A Template slot left empty uses the server default.
DELETE FROM template_provider_bindings WHERE provider_source = 'config';
DELETE FROM server_provider_defaults WHERE provider_source = 'config';
