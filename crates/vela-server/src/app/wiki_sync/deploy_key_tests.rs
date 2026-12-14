use super::*;

#[test]
fn generates_once_shows_only_the_public_key_and_rotates_on_request() {
    let temp = tempfile::tempdir().unwrap();
    let key = DeployKey::new(temp.path().join("wiki-sync"));
    assert!(!key.exists());
    assert!(key.public().is_none());

    let first = match key.generate(false) {
        Ok(first) => first,
        Err(DeployKeyError::KeygenMissing) => {
            eprintln!("skipping: ssh-keygen is not installed");
            return;
        }
        Err(error) => panic!("{error:?}"),
    };
    assert!(key.exists());
    assert!(first.public_key.starts_with("ssh-ed25519 "));
    assert!(!first.public_key.contains("PRIVATE"));
    assert!(first.fingerprint.starts_with("SHA256:"));
    assert_eq!(key.public().as_ref(), Some(&first));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(key.key_path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }

    assert_eq!(key.generate(false), Err(DeployKeyError::Exists));
    let rotated = key.generate(true).unwrap();
    assert_ne!(rotated.public_key, first.public_key);
}

#[test]
fn fingerprint_matches_ssh_keygen_format() {
    // GitHub publishes this fingerprint for the host key below.
    assert_eq!(
        fingerprint(GITHUB_KNOWN_HOSTS.trim_start_matches("github.com ")).as_deref(),
        Some("SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU")
    );
}

#[test]
fn a_failed_step_names_the_step_and_path() {
    let temp = tempfile::tempdir().unwrap();
    let blocker = temp.path().join("not-a-dir");
    fs::write(&blocker, "").unwrap();
    let key = DeployKey::new(blocker.join("wiki-sync"));

    let Err(DeployKeyError::Io(message)) = key.generate(false) else {
        panic!("expected an io error");
    };
    assert!(message.starts_with("create key folder "), "{message}");
    assert!(message.contains("not-a-dir"), "{message}");
}
