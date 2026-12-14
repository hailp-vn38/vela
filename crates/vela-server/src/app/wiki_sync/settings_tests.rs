use super::*;

fn input(enabled: bool, remote_url: &str) -> WebSyncSettings {
    WebSyncSettings {
        enabled,
        remote_url: remote_url.into(),
        branch: "main".into(),
        interval_min: 5,
    }
}

#[test]
fn only_github_ssh_remotes_are_accepted() {
    assert_eq!(
        github_repo("git@github.com:owner/repo.git"),
        Some(("owner", "repo"))
    );
    assert_eq!(
        github_repo("ssh://git@github.com/owner/my.repo"),
        Some(("owner", "my.repo"))
    );
    for url in [
        "https://github.com/owner/repo.git",
        "git@gitlab.com:owner/repo.git",
        "git@github.com:owner",
        "git@github.com:owner/repo/extra",
        "git@github.com:-owner/repo",
        "git@github.com:owner/re po",
        "",
    ] {
        assert_eq!(github_repo(url), None, "{url}");
    }
}

#[test]
fn web_settings_need_a_deploy_key_and_persist_across_restarts() {
    let temp = tempfile::tempdir().unwrap();
    let toml = WikiSyncConfig::default();
    let control = WikiSyncControl::new(&toml, temp.path());
    assert!(!control.managed_by_config());
    assert!(!control.effective().enabled);

    assert_eq!(
        control
            .validate(&input(true, "https://github.com/o/r.git"))
            .err(),
        Some(SettingsError::UnsupportedRemote)
    );
    assert_eq!(
        control
            .validate(&input(true, "git@github.com:o/r.git"))
            .err(),
        Some(SettingsError::DeployKeyMissing)
    );
    let mut bad_interval = input(false, "git@github.com:o/r.git");
    bad_interval.interval_min = 0;
    assert_eq!(
        control.validate(&bad_interval).err(),
        Some(SettingsError::Invalid)
    );

    let disabled = input(false, "git@github.com:o/r.git");
    control.validate(&disabled).unwrap();
    control.save(disabled.clone()).unwrap();

    let reopened = WikiSyncControl::new(&toml, temp.path());
    assert_eq!(reopened.saved(), Some(disabled));
    let effective = reopened.effective();
    assert_eq!(effective.remote_url, "git@github.com:o/r.git");
    assert!(effective.ssh_key_path.starts_with(temp.path()));
}

#[test]
fn enabled_toml_manages_sync_and_ignores_saved_web_settings() {
    let temp = tempfile::tempdir().unwrap();
    WikiSyncControl::new(&WikiSyncConfig::default(), temp.path())
        .save(input(false, "git@github.com:o/web.git"))
        .unwrap();
    let toml = WikiSyncConfig {
        enabled: true,
        remote_url: "git@github.com:o/toml.git".into(),
        ..WikiSyncConfig::default()
    };
    let control = WikiSyncControl::new(&toml, temp.path());
    assert!(control.managed_by_config());
    assert_eq!(control.saved(), None);
    assert_eq!(control.effective().remote_url, "git@github.com:o/toml.git");
}
