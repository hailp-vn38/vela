-- Remove the Muse vendor data. Only rows are deleted: the CHECK (vendor IN ... 'muse') stays, and
-- 0139/0140/0152 and the legacy data migration are left as they are.
--
-- Startup runs migrations with foreign_keys off, so ON DELETE CASCADE and SET NULL do not fire
-- here. Each dependent row is handled by hand, matching the action its foreign key declares.

-- Muse providers: an adapter 'muse' left over from 0139, or a gateway binding that names the pool
-- or one of the Muse accounts.
CREATE TEMP TABLE muse_provider_ids AS
SELECT id FROM providers
WHERE adapter = 'muse'
   OR trim(json_extract(config_json, '$.gateway_binding')) = 'pool:muse'
   OR trim(json_extract(config_json, '$.gateway_binding')) IN (
        SELECT 'account:' || account_key FROM llm_gateway_accounts WHERE vendor = 'muse'
   );

-- template_provider_bindings.provider_id is RESTRICT. A 'database' binding cannot hold a NULL
-- provider_id (0153), so the binding is deleted rather than cleared.
DELETE FROM template_provider_bindings WHERE provider_id IN (SELECT id FROM muse_provider_ids);
-- speaker_voiceprints.provider_id has no foreign key any more; delete any row that names a Muse
-- provider.
DELETE FROM speaker_voiceprints WHERE provider_id IN (SELECT id FROM muse_provider_ids);
-- speaker_enrollment_drafts.provider_id is SET NULL.
UPDATE speaker_enrollment_drafts SET provider_id = NULL
WHERE provider_id IN (SELECT id FROM muse_provider_ids);
-- inference_api_aliases.provider_id is CASCADE, but the retire rebuild drops that column, and SQL
-- cannot test for a column that may be absent. The aliases this delete leaves without a provider
-- are dropped by drop_orphaned_aliases (llm_gateway_migration/retire.rs) at startup.
DELETE FROM providers WHERE id IN (SELECT id FROM muse_provider_ids);

-- Bindings and aliases that point at a Muse model. Muse model refs start with 'mu/'.
DELETE FROM template_provider_bindings
WHERE provider_source = 'gateway' AND substr(config_provider_key, 1, 3) = 'mu/';
DELETE FROM inference_api_aliases WHERE substr(model_ref, 1, 3) = 'mu/';

DELETE FROM llm_gateway_models WHERE vendor = 'muse';
DELETE FROM llm_gateway_accounts WHERE vendor = 'muse';

DROP TABLE muse_provider_ids;
