use super::*;
use futures::StreamExt;
use jcode_base::config::{NamedProviderConfig, NamedProviderModelConfig};

fn model(
    id: &str,
    max: Option<u32>,
    efforts: &[&str],
    disable: Option<&str>,
) -> NamedProviderModelConfig {
    NamedProviderModelConfig {
        reasoning_required: false,
        id: id.to_string(),
        max_output_tokens: max,
        reasoning_efforts: efforts.iter().map(|e| e.to_string()).collect(),
        reasoning_disable_mode: disable.map(str::to_string),
        ..Default::default()
    }
}

fn provider(models: Vec<NamedProviderModelConfig>) -> OpenRouterProvider {
    let profile = NamedProviderConfig {
        base_url: "http://127.0.0.1:9/v1".to_string(),
        api_key: Some("test".to_string()),
        default_model: Some("gpt-5.6-luna".to_string()),
        api: Some("openai-responses".to_string()),
        model_catalog: false,
        disable_reasoning_heuristics: true,
        headers: [
            ("User-Agent".into(), "migration-test-client/1.0".into()),
            ("originator".into(), "migration-test".into()),
            ("x-codex-beta-features".into(), "none".into()),
        ]
        .into(),
        models,
        ..Default::default()
    };
    OpenRouterProvider::new_named_openai_compatible("custom-gateway", &profile).unwrap()
}

fn at(base: String, mut p: OpenRouterProvider) -> OpenRouterProvider {
    p.api_base = base;
    p
}

fn body(p: OpenRouterProvider, setup: impl FnOnce(&OpenRouterProvider)) -> serde_json::Value {
    let (base, rx) = super::tests::spawn_single_response_chat_server();
    let p = at(base, p);
    setup(&p);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Ok(mut stream) = p.complete(&[Message::user("hi")], &[], "sys", None).await {
            while stream.next().await.is_some() {}
        }
    });
    let raw = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(raw.starts_with("POST /v1/responses "), "{raw}");
    assert_named_headers(&raw);
    serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap()
}

fn assert_named_headers(raw: &str) {
    let headers = raw.split("\r\n\r\n").next().unwrap().to_ascii_lowercase();
    for expected in [
        "user-agent: migration-test-client/1.0",
        "originator: migration-test",
        "x-codex-beta-features: none",
    ] {
        assert!(headers.lines().any(|line| line == expected), "{headers}");
    }
}

#[tokio::test]
async fn named_headers_preserve_anthropic_catalog_auth_rules() {
    let p = provider(Vec::new());
    let request = (p.auth)()
        .unwrap()
        .apply_catalog(
            p.client.get("https://api.anthropic.com/v1/models"),
            "https://api.anthropic.com/v1",
        )
        .await
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(request.headers()["x-api-key"], "test");
    assert_eq!(request.headers()["user-agent"], "migration-test-client/1.0");
    assert_eq!(request.headers()["originator"], "migration-test");
    assert!(request.headers().contains_key("anthropic-version"));
}

#[test]
fn responses_body_uses_current_model_max_tokens_and_unclamped_max_effort() {
    let models = vec![
        model("gpt-5.6-luna", Some(111), &["low", "xhigh", "max"], None),
        model("grok-4.7", Some(222), &["high"], Some("none-effort")),
    ];
    let request = body(provider(models.clone()), |p| {
        p.set_reasoning_effort("max").unwrap()
    });
    assert_eq!(request["max_output_tokens"], 111);
    assert_eq!(request["instructions"], "sys");
    assert!(request.get("input").is_some() && request.get("messages").is_none());
    assert_eq!(request["reasoning"]["effort"], "max");
    assert_eq!(
        provider(models.clone()).available_efforts(),
        vec!["none", "low", "xhigh", "max"]
    );

    let request = body(provider(models.clone()), |p| {
        p.set_reasoning_effort("xhigh").unwrap()
    });
    assert_eq!(request["reasoning"]["effort"], "xhigh");

    let p = provider(models);
    assert!(p.set_reasoning_effort("medium").is_err());
    p.set_model("grok-4.7").unwrap();
    assert_eq!(p.available_efforts(), vec!["none", "high"]);
    let request = body(p, |p| p.set_reasoning_effort("none").unwrap());
    assert_eq!(request["model"], "grok-4.7");
    assert_eq!(request["max_output_tokens"], 222);
    assert_eq!(request["reasoning"]["effort"], "none");
}

#[test]
fn fork_preserves_model_parameters_and_none_is_omitted_without_disable_mode() {
    let models = vec![model("grok-4.7", Some(333), &["low"], None)];
    let p = provider(models);
    p.set_model("grok-4.7").unwrap();
    p.set_reasoning_effort("none").unwrap();
    let (base, rx) = super::tests::spawn_single_response_chat_server();
    let p = at(base, p);
    let fork = p.fork();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Ok(mut stream) = fork
            .complete(&[Message::user("hi")], &[], "sys", None)
            .await
        {
            while stream.next().await.is_some() {}
        }
    });
    let raw = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(raw.starts_with("POST /v1/responses "), "{raw}");
    assert_named_headers(&raw);
    assert!(
        raw.to_ascii_lowercase()
            .contains("authorization: bearer test"),
        "{raw}"
    );
    let request: serde_json::Value =
        serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(request["max_output_tokens"], 333);
    assert!(request.get("reasoning").is_none());
}

#[test]
fn unconfigured_model_keeps_legacy_behavior() {
    let request = body(provider(Vec::new()), |_| {});
    assert!(request.get("max_output_tokens").is_none());
    assert!(request.get("reasoning").is_none());
}

#[test]
fn profile_without_responses_api_still_uses_chat_completions() {
    let (base, rx) = super::tests::spawn_single_response_chat_server();
    let profile = NamedProviderConfig {
        base_url: base,
        api_key: Some("test".to_string()),
        default_model: Some("gpt-5.6-luna".to_string()),
        model_catalog: false,
        ..Default::default()
    };
    let p = OpenRouterProvider::new_named_openai_compatible("custom-gateway", &profile).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Ok(mut stream) = p.complete(&[Message::user("hi")], &[], "sys", None).await {
            while stream.next().await.is_some() {}
        }
    });
    let raw = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(raw.starts_with("POST /v1/chat/completions "), "{raw}");
}

#[test]
fn explicit_effort_list_rejects_undeclared_max_and_required_models_reject_none() {
    let mut required = model("grok-4.7", None, &["low", "high"], None);
    required.reasoning_required = true;
    let p = provider(vec![
        model("gpt-5.6-luna", None, &["low", "high"], None),
        required,
    ]);
    let err = p.set_reasoning_effort("max").unwrap_err().to_string();
    assert!(err.contains("not supported"), "{err}");
    p.set_reasoning_effort("none").unwrap();
    assert_eq!(p.reasoning_effort().as_deref(), Some("none"));
    p.set_model("grok-4.7").unwrap();
    assert_eq!(p.available_efforts(), vec!["low", "high"]);
    assert!(p.set_reasoning_effort("none").is_err());
    let request = body(p, |p| p.set_reasoning_effort("high").unwrap());
    assert_eq!(request["model"], "grok-4.7");
    assert_eq!(request["reasoning"]["effort"], "high");
}
