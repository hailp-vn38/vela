use crate::{GatewayBinding, GatewayVendor, ModelRef, ModelRefError};

#[test]
fn g2_model_ref_round_trip() {
    let short = ModelRef::parse("cx/gpt-6-luna").expect("short vendor code");
    let long = ModelRef::parse("openai_codex/gpt-6-luna").expect("long vendor name");
    let upper = ModelRef::parse("CX/gpt-6-luna").expect("upper-case vendor code");

    assert_eq!(short, long);
    assert_eq!(short, upper);
    assert_eq!(short.to_string(), "cx/gpt-6-luna");
    assert_eq!(ModelRef::parse(&short.to_string()), Ok(short));

    let pinned = ModelRef::parse("openai_codex/gpt-6-luna@codex_main").expect("pinned account");
    assert_eq!(pinned.to_string(), "cx/gpt-6-luna@codex_main");
    assert_eq!(ModelRef::parse(&pinned.to_string()), Ok(pinned));
}

#[test]
fn g2_model_keeps_case_and_inner_slash() {
    let model = ModelRef::parse("gm/models/Gemini-3-Pro").expect("namespaced model");

    assert_eq!(model.vendor(), GatewayVendor::Gemini);
    assert_eq!(model.model(), "models/Gemini-3-Pro");
    assert_eq!(model.to_string(), "gm/models/Gemini-3-Pro");
}

#[test]
fn model_ref_rejects_malformed_input() {
    assert_eq!(
        ModelRef::parse("zz/gpt-6-luna"),
        Err(ModelRefError::UnknownVendor)
    );
    assert_eq!(ModelRef::parse("cx"), Err(ModelRefError::MissingSeparator));
    assert_eq!(ModelRef::parse("cx/"), Err(ModelRefError::MissingModel));
    assert_eq!(
        ModelRef::parse("cx/gpt 6"),
        Err(ModelRefError::InvalidModel)
    );
    assert_eq!(
        ModelRef::parse("cx/gpt-6-luna@"),
        Err(ModelRefError::EmptyAccount)
    );
    assert_eq!(
        ModelRef::parse("cx/gpt-6-luna@bad key"),
        Err(ModelRefError::InvalidAccount)
    );
}

#[test]
fn model_ref_binds_pool_or_pinned_account() {
    let pool = ModelRef::parse("gm/gemini-model").expect("pool ref");
    let pinned = ModelRef::parse("cx/gpt-6-luna@codex_main").expect("pinned ref");

    assert_eq!(pool.binding(), GatewayBinding::Pool(GatewayVendor::Gemini));
    assert_eq!(
        pinned.binding(),
        GatewayBinding::Account("codex_main".to_owned())
    );
}
