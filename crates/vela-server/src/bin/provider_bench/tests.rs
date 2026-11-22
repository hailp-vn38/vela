use super::parse_args_from;
use vela_server::benchmark::{AsrFeedMode, RunPolicy, Target};

fn parse(args: &[&str]) -> Result<super::Args, ()> {
    parse_args_from(args.iter().copied().map(str::to_owned))
}

#[test]
fn parses_each_target_with_shared_options() {
    for (args, expected) in [
        (&["tts", "provider"][..], Target::TtsProvider),
        (&["tts", "delivery"][..], Target::TtsDelivery),
        (
            &["asr", "--workload", "asr.json"][..],
            Target::Asr {
                feed: AsrFeedMode::Burst,
            },
        ),
        (&["vad", "--workload", "vad.json"][..], Target::Vad),
        (&["llm", "--workload", "llm.json"][..], Target::Llm),
    ] {
        assert_eq!(parse(args).unwrap().target, expected);
    }
    let args = parse(&[
        "asr",
        "--workload",
        "asr.json",
        "--feed",
        "realtime",
        "--warmup-runs",
        "0",
        "--runs",
        "7",
        "--config",
        "bench.toml",
        "--output",
        "out.json",
        "--overwrite",
    ])
    .unwrap();
    assert_eq!(args.policy, RunPolicy::new(0, 7).unwrap());
    assert_eq!(
        args.config.as_deref(),
        Some(std::path::Path::new("bench.toml"))
    );
    assert_eq!(
        args.output.as_deref(),
        Some(std::path::Path::new("out.json"))
    );
    assert!(args.overwrite);
    assert_eq!(
        args.target,
        Target::Asr {
            feed: AsrFeedMode::Realtime
        }
    );
    assert_eq!(
        parse(&["tts", "provider"]).unwrap().policy,
        RunPolicy::default()
    );
}

#[test]
fn rejects_invalid_target_options_and_zero_runs() {
    for args in [
        &["tts", "provider", "--workload", "tts.json"][..],
        &["asr"][..],
        &["vad", "--workload", "vad.json", "--feed", "burst"][..],
        &["llm", "--workload", "llm.json", "--unknown"][..],
        &["tts", "delivery", "--runs", "0"][..],
        &["asr", "--workload", "asr.json", "--feed", "invalid"][..],
    ] {
        assert!(parse(args).is_err(), "accepted invalid args: {args:?}");
    }
}
