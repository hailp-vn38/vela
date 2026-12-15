use super::test_pool;
use crate::store::providers::list_llm_configs;

#[tokio::test]
async fn list_llm_configs_returns_only_llm_rows_in_id_order() {
    let pool = test_pool().await;
    for (key, name, kind, config) in [
        ("asr-main", "ASR", "asr", "{}"),
        (
            "gw-b",
            "Gateway B",
            "llm",
            r#"{"gateway_binding":"pool:cx"}"#,
        ),
        ("gw-a", "Gateway A", "llm", "{}"),
    ] {
        sqlx::query("INSERT INTO providers (key, name, type, config_json) VALUES (?, ?, ?, ?)")
            .bind(key)
            .bind(name)
            .bind(kind)
            .bind(config)
            .execute(&pool)
            .await
            .expect("insert provider row");
    }

    let rows = list_llm_configs(&pool).await.expect("list llm configs");

    assert_eq!(
        rows,
        vec![
            (
                "gw-b".to_owned(),
                "Gateway B".to_owned(),
                r#"{"gateway_binding":"pool:cx"}"#.to_owned(),
            ),
            ("gw-a".to_owned(), "Gateway A".to_owned(), "{}".to_owned()),
        ]
    );
}
