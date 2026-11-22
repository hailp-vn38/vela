use super::parse_args;

#[test]
fn output_requires_a_path() {
    let error = parse_args(["config.toml", "kind", "key", "--output"].map(str::to_owned))
        .unwrap_err()
        .to_string();

    assert_eq!(error, "--output requires a path");
}

#[test]
fn overwrite_without_output_is_accepted() {
    let args =
        parse_args(["config.toml", "kind", "key", "--overwrite"].map(str::to_owned)).unwrap();

    assert_eq!(args.output, None);
    assert!(args.overwrite);
}

#[test]
fn output_rejects_a_following_flag_as_path() {
    let error =
        parse_args(["config.toml", "kind", "key", "--output", "--overwrite"].map(str::to_owned))
            .unwrap_err()
            .to_string();

    assert_eq!(error, "--output requires a path");
}
