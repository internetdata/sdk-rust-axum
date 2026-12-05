// Every code block in README.md, compiled but never run.
//
// The README is the API contract customers actually read, so a rename or a
// signature change that invalidates it should fail the build rather than reach
// a reader. Mirror any README edit here.
#![allow(unused, path_statements, clippy::no_effect)]

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::{Router, routing::get};
use internetdata::middleware::{
    Bound, Condition, IpSelector, OnMissingField, Options, header, xff,
};
use internetdata_axum::{Found, InternetData, MaybeFound};

async fn getting_started() -> Result<(), Box<dyn std::error::Error>> {
    let guard = InternetData::new(Options::new().api_key(std::env::var("INTERNETDATA_API_KEY")?))?;

    let app = Router::new().route("/", get(hello)).layer(guard);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .await?;
    Ok(())
}

async fn hello(Found(found): Found) -> String {
    match &found.result {
        Some(result) => format!("Hello, visitor from {}", result.location.country_name),
        None => "Hello".to_owned(),
    }
}

fn blocking(key: String) -> Result<(), Box<dyn std::error::Error>> {
    Options::new().block_condition(vec![Condition::from([(
        "location",
        Condition::from([("country", vec!["CU", "IR", "KP"])]),
    )])]);

    // anycast space or a Tor exit: a list is OR
    vec![Condition::from([("is_anycast", true)]), Condition::from([("is_tor", true)])];

    // the network's type, on the Data plan
    Condition::from([("asn", Condition::from([("type", "hosting")]))]);

    // traffic from servers, not people
    vec![Condition::from([("is_hosting", true)]), Condition::from([("is_cdn", true)])];

    // crawlers and other bots, on the Data plan
    Condition::from([("is_bot", true)]);

    // an ISP proxy, on the Data plan: a proxy server in a datacenter on address space an internet
    // service provider registers or announces, so you can treat it apart from a datacenter proxy
    Condition::from([("is_ispproxy", true)]);

    // anonymity
    vec![
        Condition::from([("is_vpn", true)]),
        Condition::from([("is_tor", true)]),
        Condition::from([("is_resproxy", true)]),
    ];

    // one provider
    Condition::new().with("is_vpn", true).with("vpn", Condition::from([("provider", "nordvpn")]));

    // a numeric threshold
    Condition::from([("resproxy", Condition::from([("hits", Bound::gte(5.0))]))]);

    Bound::gte(5.0).and_lt(100.0);

    let condition = internetdata::middleware::from_json(&serde_json::json!({
        "location": { "country": ["CU", "IR", "KP"] },
    }))?;

    Options::new()
        .api_key(std::env::var("INTERNETDATA_API_KEY")?)
        .allow_bots(true)
        .block_condition(vec![Condition::from([("is_hosting", true)])]);
    Condition::from([("user_agent", Condition::from([("verdict", "spoofed")]))]);

    InternetData::new(Options::new().api_key(key))?.on_blocked(|_parts, _found| {
        (axum::http::StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS, "Not available in your country")
            .into_response()
    });
    Ok(())
}

fn selectors(key: String) -> Result<(), internetdata::Error> {
    Options::new().ip_selector(header("CF-Connecting-IP")); // or True-Client-IP
    Options::new().ip_selector(xff(0));
    Options::new().ip_selector(xff(1));

    let mine: IpSelector = Arc::new(|view| (view.header)("x-real-ip"));
    Options::new().ip_selector(mine);

    Options::new().fail_closed(true);
    Options::new().on_missing_field(OnMissingField::Fail);

    InternetData::new(Options::new().api_key(key))?
        .skip(|parts| parts.uri.path().starts_with("/healthz"));
    Ok(())
}

async fn failure(Found(found): Found) -> &'static str {
    if let Some(error) = &found.error {
        // tracing::warn!(%error, "internetdata unavailable") in the README; the
        // adapter does not depend on tracing, so this stands in for it.
        eprintln!("internetdata unavailable: {error}");
    }
    "ok"
}

async fn capped(Found(found): Found) -> String {
    match found.error.as_deref().and_then(|error| error.capped()).and_then(|capped| capped.lookup())
    {
        Some(capped) => {
            format!("Hello, visitor from {} (capped)", capped.location.country_name)
        }
        None => "Hello".to_owned(),
    }
}

fn logging_a_capped_lookup() {
    // tracing::error!("{message}") in the README; the adapter does not depend on tracing.
    Options::new().on_error(Arc::new(|message| eprintln!("{message}")));
}

fn absent_is_not_false(result: &internetdata::Lookup) -> bool {
    result.is_vpn.unwrap_or(false);
    result.is_bot.is_none();
    result.company.is_none();
    result.asn.r#type.is_none()
}
