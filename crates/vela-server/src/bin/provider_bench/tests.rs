use super::{ParsedTarget, parse_args_from};

fn parse(args: &[&str]) -> Result<super::Args, ()> {
    parse_args_from(args.iter().copied().map(str::to_owned))
}

#[test]
fn parses_each_target_with_shared_options() {
    for (args, expected) in [
        (&["tts", "provider"][..], ParsedTarget::TtsProvider),
        (&["tts", "delivery"][..], ParsedTarget::TtsDelivery),
        (&["asr", "--workload", "asr.json"][..], ParsedTarget::Asr),
        (&["vad", "--workload", "vad.json"][..], ParsedTarget::Vad),
        (&["llm", "--workload", "llm.json"][..], ParsedTarget::Llm),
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
    assert_eq!(args.warmup_runs, 0);
    assert_eq!(args.runs, 7);
    assert_eq!(
        args.config.as_deref(),
        Some(std::path::Path::new("bench.toml"))
    );
    assert_eq!(
        args.output.as_deref(),
        Some(std::path::Path::new("out.json"))
    );
    assert!(args.overwrite);
    assert_eq!(args.target, ParsedTarget::AsrRealtime);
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
