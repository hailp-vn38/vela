-- Tables of the Job, plugin and Knowledge engines replaced by the orchestrator (ADR 0127).
-- Nothing reads or writes them. Children go before the tables they reference.
DROP TABLE job_step_knowledge;
DROP TABLE job_artifacts;
DROP TABLE job_agent_messages;
DROP TABLE job_agent_runs;
DROP TABLE job_agent_sessions;
DROP TABLE job_events;
DROP TABLE job_instruction_snapshots;
DROP TABLE job_plugin_config_pins;
DROP TABLE job_tts_provider_pins;
DROP TABLE job_asr_provider_pins;
DROP TABLE job_steps;
DROP TABLE plugin_config_versions;
DROP TABLE plugin_configs;
DROP TABLE plugin_installations;
DROP TABLE core_plugin_settings;
DROP TABLE knowledge_draft_resolutions;
DROP TABLE knowledge_proposals;
