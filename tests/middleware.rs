// The adapter through a real axum router, plus the shared conformance corpus
// asserted end to end rather than against the core directly.
//
// What is NOT here is the condition matrix, fail-open and the selectors: those
// are framework-independent and are asserted once for Rust, in the base SDK's
// tests/middleware.rs. Repeating them per adapter is how two adapters end up
// disagreeing about which copy is right.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::extract::{ConnectInfo, Query, State};
use axum::response::IntoResponse;
use axum::routing::get;
use http::{HeaderValue, Request, StatusCode};
use internetdata::middleware::{Condition, OnMissingField, Options, from_json, header, xff};
use internetdata_axum::{Found, InternetData, MaybeFound};
use serde_json::{Value, json};
use tower::ServiceExt;

const PUBLIC_IP: &str = "45.83.91.1";

/// A stub API, served by axum on a random port, that answers every lookup from
/// one body and records what it was asked about - so "never touched the
/// network" is asserted rather than assumed.
struct Api {
    base_url: String,
    asked: Arc<Mutex<Vec<String>>>,
    authorizations: Arc<Mutex<Vec<Option<String>>>>,
    agents: Arc<Mutex<Vec<String>>>,
}

impl Api {
    /// Answers as given, for a body that is already a whole answer.
    async fn serving(body: Value, status: StatusCode) -> Self {
        Self::answering(body, status, http::HeaderMap::new()).await
    }

    async fn answering(body: Value, status: StatusCode, headers: http::HeaderMap) -> Self {
        let agents = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let authorizations = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new().route("/{ip}", get(answer)).with_state(Canned {
            body,
            status,
            asked: Arc::clone(&asked),
            authorizations: Arc::clone(&authorizations),
            agents: Arc::clone(&agents),
            headers,
        });

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
        Self { base_url: format!("http://{addr}"), asked, authorizations, agents }
    }

    /// A served answer carries every member the spec requires, so a test's own
    /// members go over the free answer rather than standing alone.
    async fn ok(members: Value) -> Self {
        let mut body = free_answer();
        for (name, value) in members.as_object().expect("an object") {
            body[name] = value.clone();
        }
        Self::serving(body, StatusCode::OK).await
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn authorizations(&self) -> Vec<Option<String>> {
        self.authorizations.lock().unwrap().clone()
    }

    fn options(&self) -> Options {
        Options::new().base_url(&self.base_url)
    }
}

/// The corpus's free answer: the basics with nothing flagged, and no `company`
/// or `abuse`.
fn free_answer() -> Value {
    corpus()["lookup"]
        .as_array()
        .expect("lookup cases")
        .iter()
        .find(|case| case["name"] == "free-answer")
        .expect("the corpus has a free-answer lookup case")["body"]
        .clone()
}

fn corpus() -> Value {
    serde_json::from_str(include_str!("../testdata/testdata.json")).expect("the corpus")
}

#[derive(Clone)]
struct Canned {
    body: Value,
    status: StatusCode,
    asked: Arc<Mutex<Vec<String>>>,
    authorizations: Arc<Mutex<Vec<Option<String>>>>,
    agents: Arc<Mutex<Vec<String>>>,
    headers: http::HeaderMap,
}

async fn answer(
    State(canned): State<Canned>,
    axum::extract::Path(ip): axum::extract::Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: http::HeaderMap,
) -> impl IntoResponse {
    canned.agents.lock().unwrap().extend(query.get("user_agent").cloned());
    canned.asked.lock().unwrap().push(ip.clone());
    let authorization = headers.get(http::header::AUTHORIZATION);
    canned
        .authorizations
        .lock()
        .unwrap()
        .push(authorization.and_then(|v| v.to_str().ok()).map(str::to_owned));
    let mut body = canned.body.clone();
    if let Some(object) = body.as_object_mut() {
        object.insert("ip".into(), json!(ip));
    }
    (canned.status, canned.headers.clone(), axum::Json(body))
}

/// An app whose one handler reports back what the middleware attached.
fn app(guard: InternetData) -> Router {
    Router::new()
        .route(
            "/{*rest}",
            get(|found: MaybeFound| async move {
                let MaybeFound(found) = found;
                axum::Json(json!({
                    "attached": found.is_some(),
                    "ip": found.as_ref().and_then(|f| f.ip.clone()),
                    "country": found.as_ref().and_then(|f| f.result.as_ref())
                        .map(|r| r.location.country.clone()),
                    "is_vpn": found.as_ref().and_then(|f| f.result.as_ref()).and_then(|r| r.is_vpn),
                    "company": found.as_ref().and_then(|f| f.result.as_ref())
                        .and_then(|r| r.company.as_ref()).map(|c| c.name.clone()),
                    "abuse": found.as_ref().and_then(|f| f.result.as_ref())
                        .and_then(|r| r.abuse.as_ref()).map(|a| a.email.clone()),
                    "capped": found.as_ref().and_then(|f| f.error.as_ref())
                        .and_then(|e| e.capped()).and_then(|c| c.lookup())
                        .map(|l| l.location.country.clone()),
                    "is_bogon": found.as_ref().and_then(|f| f.result.as_ref()).map(|r| r.is_bogon),
                    "error": found.as_ref().and_then(|f| f.error.as_ref()).map(|e| e.to_string()),
                }))
            }),
        )
        .layer(guard)
}

/// One request through the whole stack. `peer` is what
/// `into_make_service_with_connect_info` would have put there.
async fn call(
    app: Router,
    path: &str,
    peer: Option<&str>,
    headers: &[(&str, &str)],
) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).expect("request");
    if let Some(peer) = peer {
        let addr: SocketAddr = format!("{peer}:54321").parse().expect("peer");
        request.extensions_mut().insert(ConnectInfo(addr));
    }
    let answer = app.oneshot(request).await.expect("call");
    let status = answer.status();
    let bytes = axum::body::to_bytes(answer.into_body(), 64 * 1024).await.expect("body");
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// The stub's options with a key, for a test that counts what is said: a
/// middleware with none says so when it is built.
fn keyed(api: &Api) -> Options {
    api.options().api_key("key")
}

fn guard(options: Options) -> InternetData {
    InternetData::new(options).expect("build")
}

#[tokio::test]
async fn enriches_the_request_and_leaves_the_decision_to_the_handler() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let app = app(guard(api.options()));

    let (status, body) = call(app, "/anything", Some(PUBLIC_IP), &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["attached"], json!(true));
    assert_eq!(body["country"], json!("AT"));
    assert_eq!(body["is_vpn"], json!(true));
    assert_eq!(body["ip"], json!(PUBLIC_IP));
    assert_eq!(api.asked(), vec![PUBLIC_IP]);
}

/// The README's first condition.
fn countries() -> Vec<Condition> {
    vec![Condition::from([("location", Condition::from([("country", vec!["CU", "IR", "KP"])]))])]
}

fn located(country: &str) -> Value {
    let mut location = free_answer()["location"].clone();
    location["country"] = json!(country);
    json!({ "location": location })
}

#[tokio::test]
async fn blocks_before_the_handler_runs() {
    let api = Api::ok(located("IR")).await;
    let blocking = app(guard(api.options().block_condition(countries())));

    let (status, body) = call(blocking, "/anything", Some(PUBLIC_IP), &[]).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body, json!({ "error": "access denied" }));
    assert!(body.get("attached").is_none(), "the handler answered a blocked request");

    let elsewhere = Api::ok(located("AT")).await;
    let passing = app(guard(elsewhere.options().block_condition(countries())));
    let (status, body) = call(passing, "/anything", Some(PUBLIC_IP), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["country"], json!("AT"));
}

#[tokio::test]
async fn on_blocked_replaces_the_refusal() {
    let api = Api::ok(located("IR")).await;
    let app = app(guard(api.options().block_condition(countries())).on_blocked(|_parts, found| {
        let country = found.result.as_ref().map(|r| r.location.country.clone()).unwrap_or_default();
        (StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS, country).into_response()
    }));

    let answer = app
        .oneshot({
            let mut request = Request::builder().uri("/x").body(Body::empty()).expect("request");
            request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([45, 83, 91, 1], 1))));
            request
        })
        .await
        .expect("call");

    assert_eq!(answer.status().as_u16(), 451);
    let bytes = axum::body::to_bytes(answer.into_body(), 1024).await.expect("body");
    assert_eq!(&bytes[..], b"IR");
}

#[tokio::test]
async fn skip_leaves_the_request_untouched() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let app = app(guard(api.options().block_condition(vec![Condition::from([("is_vpn", true)])]))
        .skip(|parts| parts.uri.path().starts_with("/healthz")));

    let (status, body) = call(app, "/healthz/live", Some(PUBLIC_IP), &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["attached"], json!(false));
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_failing_lookup_lets_the_visitor_through() {
    let api = Api::serving(json!({ "error": "boom" }), StatusCode::INTERNAL_SERVER_ERROR).await;
    let app = app(guard(
        api.options().retries(0).block_condition(vec![Condition::from([("is_vpn", true)])]),
    ));

    let (status, body) = call(app, "/x", Some(PUBLIC_IP), &[]).await;

    assert_eq!(status, StatusCode::OK, "our outage must not become theirs");
    assert!(body["error"].as_str().expect("an error").contains("server_error"));
}

// The test that matters. Every other assertion here would pass whether or not
// the selector is right, because a direct connection has nothing to confuse.
#[tokio::test]
async fn a_forged_x_forwarded_for_is_ignored_by_default() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let default = app(guard(api.options()));

    let (_, body) = call(default, "/x", Some("10.0.0.7"), &[("X-Forwarded-For", PUBLIC_IP)]).await;

    assert_eq!(body["ip"], json!("10.0.0.7"), "ConnectInfo is the socket peer, not the header");
    assert_eq!(body["is_bogon"], json!(true));
    assert!(api.asked().is_empty(), "and a bogon is answered locally, so nothing was asked");

    let trusting = Api::ok(json!({ "is_vpn": true })).await;
    let explicit = app(guard(trusting.options().ip_selector(xff(0))));
    let (_, body) = call(explicit, "/x", Some("10.0.0.7"), &[("X-Forwarded-For", PUBLIC_IP)]).await;
    assert_eq!(body["ip"], json!(PUBLIC_IP));
    assert_eq!(trusting.asked(), vec![PUBLIC_IP]);
}

// Some proxies, Azure's gateways among them, forward a visitor with their port,
// and sent so the lookup failed and the visitor was let in. The default needs no
// such case: `ConnectInfo` holds a `SocketAddr`, whose port is left off.
#[tokio::test]
async fn corpus_an_address_forwarded_with_its_port_is_looked_up_without_it() {
    let section = corpus()["middleware"]["forwardedPort"].clone();
    let condition = from_json(&section["condition"]).expect("condition");

    for case in section["cases"].as_array().expect("cases") {
        let address = case["address"].as_str().expect("an address");
        let asked = case["asked"].as_str().expect("asked");
        let forwarded = [("X-Forwarded-For", address)];
        let api = Api::ok(json!({ "is_vpn": true })).await;
        let options = api.options().ip_selector(xff(0));

        let blocking = app(guard(options.clone().block_condition(condition.clone())));
        let (status, _) = call(blocking, "/x", Some("10.0.0.7"), &forwarded).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{address}");

        let (_, body) = call(app(guard(options)), "/x", Some("10.0.0.7"), &forwarded).await;
        assert_eq!(body["ip"], json!(asked), "{address}");
        assert_eq!(api.asked(), [asked, asked], "{address}");
    }
}

#[tokio::test]
async fn a_header_selector_reads_the_edge_that_writes_it() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let app = app(guard(api.options().ip_selector(header("CF-Connecting-IP"))));

    call(app, "/x", Some("10.0.0.7"), &[("CF-Connecting-IP", "45.83.91.9")]).await;

    assert_eq!(api.asked(), vec!["45.83.91.9"]);
}

#[tokio::test]
async fn depth_counts_trusted_hops_from_the_right() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let app = app(guard(api.options().ip_selector(xff(1))));

    call(
        app,
        "/x",
        Some("10.0.0.7"),
        &[("X-Forwarded-For", "45.83.91.1, 70.41.3.18, 150.172.238.178")],
    )
    .await;

    assert_eq!(api.asked(), vec!["150.172.238.178"]);
}

/// A proxy that adds a line of its own rather than appending to the visitor's
/// leaves two `X-Forwarded-For` lines, one list (RFC 9110 section 5.3): the
/// visitor's forged first line is not the trusted hop. Through 3.0.1 only the
/// first line was read.
#[tokio::test]
async fn a_repeated_x_forwarded_for_reads_as_one_list() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let app = app(guard(api.options().ip_selector(xff(1))));

    call(
        app,
        "/x",
        Some("10.0.0.7"),
        &[("X-Forwarded-For", "6.6.6.6"), ("X-Forwarded-For", PUBLIC_IP)],
    )
    .await;

    assert_eq!(api.asked(), vec![PUBLIC_IP]);
}

// Serving without into_make_service_with_connect_info leaves no peer at all,
// which is a wiring mistake the middleware has to survive rather than panic on.
#[tokio::test]
async fn no_connect_info_warns_and_lets_the_visitor_through() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let warned = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&warned);
    let app =
        app(guard(keyed(&api).block_condition(vec![Condition::from([("is_vpn", true)])]).on_warn(
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        )));

    let (status, body) = call(app, "/x", None, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert!(body["error"].as_str().expect("an error").contains("no client address"));
    assert_eq!(warned.load(Ordering::SeqCst), 1);
    assert!(api.asked().is_empty());
}

/// The corpus's bogonWarning: private addresses through a header selector warn
/// once, however many, and a zoned address's warning names it without its zone,
/// which is any text a visitor wrote.
#[tokio::test]
async fn corpus_non_public_client_addresses_warn_once_through_a_request() {
    let case = corpus()["middleware"]["bogonWarning"].clone();
    let api = Api::ok(json!({ "is_vpn": false })).await;
    let edge = |warnings: &Arc<Mutex<Vec<String>>>| {
        let sink = Arc::clone(warnings);
        app(guard(
            keyed(&api)
                .block_condition(vec![Condition::from([("is_hosting", true)])])
                .ip_selector(header("X-Client-IP"))
                .on_warn(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
        ))
    };
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let guarded = edge(&warnings);
    let ips = case["ips"].as_array().expect("ips");
    let expected = case["warnings"].as_u64().expect("warnings") as usize;

    for ip in ips {
        let ip = ip.as_str().expect("an ip");
        let (status, body) = call(guarded.clone(), "/x", None, &[("X-Client-IP", ip)]).await;
        assert_eq!(status, StatusCode::OK, "{ip}");
        assert_eq!(body["is_bogon"], json!(true), "{ip}");
    }
    assert!(api.asked().is_empty(), "no lookup is sent");
    let said = warnings.lock().unwrap().clone();
    assert_eq!(said.len(), expected, "{said:?}");

    // A warning of another kind still comes out.
    call(guarded, "/x", None, &[("X-Client-IP", PUBLIC_IP)]).await;
    {
        let warnings = warnings.lock().unwrap();
        assert_eq!(warnings.len(), expected + 1, "{warnings:?}");
        assert!(warnings[expected].contains("is_hosting"), "{warnings:?}");
    }

    // HTTP refuses a control character in a header, so the zone goes without its escape.
    let zoned: String =
        case["zoned"]["ip"].as_str().expect("an ip").chars().filter(|c| !c.is_control()).collect();
    let named = case["zoned"]["names"].as_str().expect("names");
    let warnings = Arc::new(Mutex::new(Vec::new()));
    call(edge(&warnings), "/x", None, &[("X-Client-IP", &zoned)]).await;
    let warnings = warnings.lock().unwrap();
    let want = format!("as {named}, which is not a public address");
    assert!(warnings.first().is_some_and(|warning| warning.contains(&want)), "{warnings:?}");
    assert!(!warnings[0].contains("forged"), "{}", warnings[0]);
}

/// Its reason goes to standard error, which only another process can read, so
/// the test runs itself and reads what the child wrote.
#[tokio::test]
async fn found_rejects_where_the_layer_is_not_mounted() {
    if std::env::var_os("FOUND_CHILD").is_none() {
        let child = std::process::Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", "found_rejects_where_the_layer_is_not_mounted", "--nocapture"])
            .env("FOUND_CHILD", "1")
            .output()
            .expect("run");
        let stderr = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "{stderr}");
        assert_eq!(stderr.matches("extract MaybeFound instead").count(), 2, "{stderr}");
        for route in ["a request to /answers/{id} was", "a request to /b was"] {
            assert_eq!(stderr.matches(route).count(), 1, "{route}: {stderr}");
        }
        assert!(!stderr.contains("/answers/7"), "the visitor's path: {stderr}");
        return;
    }
    let unguarded: Router = Router::new()
        .route("/answers/{id}", get(|Found(_): Found| async { "unreachable" }))
        .route("/b", get(|Found(_): Found| async { "unreachable" }));

    for path in ["/answers/7", "/answers/7", "/b"] {
        let (status, body) = call(unguarded.clone(), path, Some(PUBLIC_IP), &[]).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "a wiring mistake, not a visitor's");
        assert_eq!(body, json!({ "error": "internal error" }));
    }
}

/// One reason must not silence another: which member a request meets depends on
/// its answer and on the agent it sent.
#[tokio::test]
async fn each_reason_for_a_500_is_logged() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&errors);
    let guard = guard(
        keyed(&api)
            .allow_bots(true)
            .block_condition(vec![Condition::from([("is_hosting", true)])])
            .on_missing_field(OnMissingField::Fail)
            .on_error(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
    );
    let crawler = [("User-Agent", "Googlebot/2.1")];

    for headers in [&crawler[..], &[], &crawler[..], &[]] {
        let (status, _) = call(app(guard.clone()), "/x", Some(PUBLIC_IP), headers).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    let errors = errors.lock().unwrap();
    assert_eq!(errors.len(), 2, "each reason once: {errors:?}");
    assert!(errors[0].contains("user_agent"), "{errors:?}");
    assert!(errors[1].contains("is_hosting"), "{errors:?}");
}

#[test]
fn an_empty_block_condition_list_is_refused_but_omitting_it_is_valid() {
    let options = || Options::new().api_key("key");
    InternetData::new(options()).expect("no condition means enrichment only");
    let empty = from_json(&json!([])).expect("a readable list");
    let Err(error) = InternetData::new(options().block_condition(empty)) else {
        panic!("the layer accepted an empty block condition list");
    };
    assert!(matches!(error, internetdata::Error::Config(_)));
    assert!(error.to_string().contains("empty"), "{error}");
}

/// Every condition the corpus says is refused when it is built is refused by the
/// layer's constructor, before a request could meet it.
#[test]
fn corpus_invalid_conditions_are_refused_when_the_layer_is_built() {
    let cases = corpus()["middleware"]["invalidConditions"].clone();
    let cases = cases.as_array().expect("cases");
    assert!(!cases.is_empty());
    for case in cases {
        let condition = from_json(&case["condition"]);
        let built = condition.map(|condition| {
            InternetData::new(Options::new().api_key("key").block_condition(condition))
        });
        assert!(!matches!(built, Ok(Ok(_))), "{}: {}", case["name"], case["why"]);
    }
}

/// Built exactly as the README builds it, the key read the way the README reads
/// it, set and unset, and served through `into_make_service_with_connect_info`
/// on a real socket. Every other test here hands the layer a stub's base URL.
/// The visitor is the loopback, a bogon answered locally, so the default API is
/// never asked.
#[tokio::test]
async fn the_readme_build_serves_a_request() {
    for key in [Some("key"), None] {
        let options = Options::new().api_key(readme_key(key).unwrap_or_default());
        let guard = InternetData::new(options).expect("build");
        let app = Router::new()
            .route(
                "/",
                get(|Found(found): Found| async move {
                    let result = found.result.as_ref().expect("a result");
                    format!("bogon={} country={:?}", result.is_bogon, result.location.country)
                }),
            )
            .layer(guard);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
                .await
                .expect("serve");
        });

        let mut socket = tokio::net::TcpStream::connect(addr).await.expect("connect");
        socket
            .write_all(b"GET / HTTP/1.1\r\nHost: app\r\nConnection: close\r\n\r\n")
            .await
            .expect("send");
        let mut answer = String::new();
        socket.read_to_string(&mut answer).await.expect("read");

        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.ends_with("bogon=true country=\"\""), "{answer}");
    }
}

/// What the README's `std::env::var("INTERNETDATA_API_KEY")` answers with the
/// variable set to `key`, or unset; edition 2024 makes setting one `unsafe`.
fn readme_key(key: Option<&str>) -> Result<String, std::env::VarError> {
    key.map(str::to_owned).ok_or(std::env::VarError::NotPresent)
}

/// The README's build again, from a PUBLIC peer with a forged
/// `X-Forwarded-For`, the lookup answered by a recording stub: a layer that
/// dropped the key, or read the header by default, would pass the test above,
/// since a loopback peer is answered with no request.
#[tokio::test]
async fn the_readme_key_reaches_the_api_for_a_public_peer() {
    for (key, sent) in [(Some("key"), Some("Bearer key")), (None, None)] {
        let api = Api::ok(json!({})).await;
        let options = Options::new().api_key(readme_key(key).unwrap_or_default());
        let app = app(guard(options.base_url(&api.base_url)));

        let (status, body) =
            call(app, "/x", Some(PUBLIC_IP), &[("X-Forwarded-For", "1.1.1.1")]).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["ip"],
            json!(PUBLIC_IP),
            "the default is the socket peer, never the header"
        );
        assert_eq!(body["country"], json!("AT"));
        assert_eq!(api.asked(), vec![PUBLIC_IP]);
        assert_eq!(
            api.authorizations(),
            vec![sent.map(str::to_owned)],
            "the key must reach the API"
        );
    }
}

/// A lookup with no key answers the basics, which carry no `company` and no
/// `abuse`: the request still carries the answer, those two reading absent, and
/// a condition on a term inside one never blocks and is reported once by the
/// object's name, never by the term's path.
#[tokio::test]
async fn a_free_answer_without_company_or_abuse_reaches_the_handler() {
    let api = Api::ok(json!({})).await;
    assert!(api.asked().is_empty());
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&warnings);
    let app = app(guard(
        keyed(&api)
            .block_condition(vec![Condition::from([(
                "company",
                Condition::from([("type", "hosting")]),
            )])])
            .on_warn(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
    ));

    for _ in 0..2 {
        let (status, body) = call(app.clone(), "/x", Some(PUBLIC_IP), &[]).await;

        assert_eq!(status, StatusCode::OK, "a company the answer lacks never matches");
        assert_eq!(body["country"], json!("AT"), "the rest of the answer is served");
        assert_eq!(body["company"], Value::Null, "no company reads absent");
        assert_eq!(body["abuse"], Value::Null, "no abuse contact reads absent");
    }

    assert_eq!(api.asked(), vec![PUBLIC_IP], "the second request is the cache's");
    let warnings = warnings.lock().unwrap();
    assert_eq!(warnings.len(), 1, "warned once: {warnings:?}");
    assert!(warnings[0].contains("names company,"), "{}", warnings[0]);
    assert!(!warnings[0].contains("company.type"), "{}", warnings[0]);
}

/// A capped answer is a failed lookup: the handler runs with nothing attached
/// but the error, which still holds the basics, or the request is refused under
/// `fail_closed`; and the error is logged once however many requests fail open.
#[tokio::test]
async fn a_capped_lookup_fails_open_and_closed_and_logs_once() {
    let capped = corpus()["middleware"]["capped"].clone();
    let body = capped["body"].clone();
    let names = capped["expect"]["log"]["names"].as_str().expect("what the log names").to_owned();
    assert_eq!(capped["expect"]["failOpen"], json!("next"));
    assert_eq!(capped["expect"]["failClosed"], json!("refuse"));
    let api = Api::serving(body, StatusCode::OK).await;

    for fail_closed in [false, true] {
        let logged = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&logged);
        let app = app(guard(
            api.options()
                .block_condition(vec![Condition::from([("is_vpn", true)])])
                .fail_closed(fail_closed)
                .on_error(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
        ));

        for _ in 0..4 {
            let (status, body) = call(app.clone(), "/x", Some(PUBLIC_IP), &[]).await;

            if fail_closed {
                assert_eq!(status, StatusCode::FORBIDDEN, "failClosed refuses");
            } else {
                assert_eq!(status, StatusCode::OK, "fail open calls the handler");
                assert_eq!(body["attached"], json!(true));
                assert_eq!(body["country"], Value::Null, "no answer is attached");
                assert!(body["error"].as_str().expect("an error").contains("quota_exceeded"));
                assert_eq!(body["capped"], json!("AT"), "the error still holds the basics");
            }
        }

        let logged = logged.lock().unwrap();
        assert_eq!(logged.len(), 1, "one log however many requests fail open: {logged:?}");
        assert!(logged[0].contains(&names), "{}", logged[0]);
    }
}

/// A key past its quota gets a `429` with no answer, the same failed lookup as a
/// capped one: the visitor passes with nothing attached, `fail_closed` refuses
/// it, and the error is logged once however many requests are refused, naming
/// `quota_exceeded`. A failure that is not a spent quota writes no such line.
#[tokio::test]
async fn a_spent_quota_is_a_failed_lookup_logged_once() {
    let corpus = corpus();
    let case = &corpus["middleware"]["quotaSpent"];
    let spent = StatusCode::from_u16(case["status"].as_u64().expect("a status") as u16).unwrap();
    assert_eq!(spent, StatusCode::TOO_MANY_REQUESTS);
    let condition = from_json(&case["condition"]).expect("a readable condition");
    let names = case["expect"]["log"]["names"].as_str().expect("what the log names").to_owned();
    let said = case["body"]["error"].as_str().expect("the API's message").to_owned();

    for (fail_closed, want) in [(false, StatusCode::OK), (true, StatusCode::FORBIDDEN)] {
        let api = Api::serving(case["body"].clone(), spent).await;
        let errors = Arc::new(Mutex::new(Vec::<String>::new()));
        let warnings = Arc::new(Mutex::new(Vec::<String>::new()));
        let (error_sink, warn_sink) = (Arc::clone(&errors), Arc::clone(&warnings));
        let app = app(guard(
            keyed(&api)
                .block_condition(condition.clone())
                .fail_closed(fail_closed)
                .on_error(Arc::new(move |m: &str| error_sink.lock().unwrap().push(m.to_owned())))
                .on_warn(Arc::new(move |m: &str| warn_sink.lock().unwrap().push(m.to_owned()))),
        ));

        for round in 0..3 {
            let (status, body) = call(app.clone(), "/x", Some(PUBLIC_IP), &[]).await;

            assert_eq!(status, want, "fail_closed {fail_closed}, round {round}");
            if !fail_closed {
                assert_eq!(body["is_vpn"], Value::Null, "no answer is attached");
                assert!(
                    body["error"].as_str().expect("an error").contains("quota_exceeded"),
                    "{body}"
                );
            }
        }
        assert_eq!(api.asked().len(), 3, "a spent quota is never retried");
        let errors = errors.lock().unwrap();
        assert_eq!(errors.len(), 1, "once a minute, not once a request: {errors:?}");
        assert!(errors[0].contains(&names), "naming quota_exceeded: {}", errors[0]);
        assert!(errors[0].contains(&said), "saying what the API said: {}", errors[0]);
        assert!(warnings.lock().unwrap().is_empty(), "no condition was evaluated");
    }

    // An outage is a failed lookup too, and not this line.
    let api = Api::serving(json!({ "error": "down" }), StatusCode::INTERNAL_SERVER_ERROR).await;
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&errors);
    let app = app(guard(
        api.options()
            .block_condition(condition)
            .on_error(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
    ));
    let (status, body) = call(app, "/x", Some(PUBLIC_IP), &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["error"].is_string(), "the outage is on Lookup::error: {body}");
    assert!(errors.lock().unwrap().is_empty(), "an outage writes no quota line");
}

/// The README's build from a PUBLIC peer, blocking on `is_bot`, which a paid
/// answer serves: a bot's address is refused before the handler runs and any
/// other reaches it, the key reaching the API each time.
#[tokio::test]
async fn an_is_bot_condition_blocks_a_bots_public_address() {
    const BOT_IP: &str = "66.249.66.1";
    for (is_bot, want) in [(true, StatusCode::FORBIDDEN), (false, StatusCode::OK)] {
        let api = Api::ok(json!({ "is_bot": is_bot })).await;
        let options = Options::new()
            .api_key(readme_key(Some("key")).unwrap_or_default())
            .block_condition(vec![Condition::from([("is_bot", true)])]);
        let app = app(guard(options.base_url(&api.base_url)));

        let (status, _) = call(app, "/x", Some(BOT_IP), &[]).await;

        assert_eq!(status, want, "is_bot {is_bot}");
        assert_eq!(api.asked(), vec![BOT_IP], "the public peer must be looked up");
        assert_eq!(api.authorizations(), vec![Some("Bearer key".to_owned())]);
    }
}

/// The same build from a PUBLIC peer, blocking on `is_place` and on the place's
/// category, which a paid answer serves: an address in a place is refused before
/// the handler runs, a hotel passes an airport rule, and any address with no
/// place reaches it, the key reaching the API each time.
#[tokio::test]
async fn an_is_place_condition_blocks_a_places_public_address() {
    const AIRPORT_IP: &str = "37.218.227.5";
    let airport = json!({ "is_place": true, "place": { "category": "airport", "name": "Zayed International Airport" } });
    let hotel = json!({ "is_place": true, "place": { "category": "hotel" } });
    let nowhere = json!({ "is_place": false, "place": {} });
    let by_flag = vec![Condition::from([("is_place", true)])];
    let by_category =
        vec![Condition::from([("place", Condition::from([("category", "airport")]))])];

    for (members, condition, want) in [
        (airport.clone(), by_flag.clone(), StatusCode::FORBIDDEN),
        (hotel.clone(), by_flag.clone(), StatusCode::FORBIDDEN),
        (nowhere.clone(), by_flag, StatusCode::OK),
        (airport, by_category.clone(), StatusCode::FORBIDDEN),
        (hotel, by_category.clone(), StatusCode::OK),
        (nowhere, by_category, StatusCode::OK),
    ] {
        let api = Api::ok(members.clone()).await;
        let options = Options::new()
            .api_key(readme_key(Some("key")).unwrap_or_default())
            .block_condition(condition.clone());
        let app = app(guard(options.base_url(&api.base_url)));

        let (status, _) = call(app, "/x", Some(AIRPORT_IP), &[]).await;

        assert_eq!(status, want, "{members} against {condition:?}");
        assert_eq!(api.asked(), vec![AIRPORT_IP], "the public peer must be looked up");
        assert_eq!(api.authorizations(), vec![Some("Bearer key".to_owned())]);
    }
}

#[tokio::test]
async fn corpus_conditions() {
    let corpus = corpus();
    for case in corpus["middleware"]["conditions"].as_array().expect("conditions") {
        let why = format!("{}: {}", case["name"], case["why"]);
        let bogon = case["bogon"].as_str();
        let ip = bogon
            .or_else(|| case["body"]["ip"].as_str())
            .expect("every case names an address")
            .to_owned();
        let mut body = case["body"].clone();
        if let Some(object) = body.as_object_mut() {
            object.remove("ip");
        }
        let api = if body.is_object() {
            Api::serving(body, StatusCode::OK).await
        } else {
            Api::ok(json!({})).await
        };

        let warnings = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&warnings);
        let app = app(guard(
            api.options()
                .block_condition(from_json(&case["condition"]).expect("a readable condition"))
                .ip_selector({
                    let ip = ip.clone();
                    Arc::new(move |_: &internetdata::middleware::RequestView<'_>| Some(ip.clone()))
                })
                .on_warn(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned()))),
        ));

        let (status, _) = call(app, "/x", None, &[]).await;

        let blocked = case["expect"]["blocked"].as_bool().expect("blocked");
        assert_eq!(status, if blocked { StatusCode::FORBIDDEN } else { StatusCode::OK }, "{why}");

        let missing = case["expect"]["missing"].as_array().expect("missing");
        let reported: Vec<String> = warnings
            .lock()
            .unwrap()
            .iter()
            .filter(|w| w.contains("does not include"))
            .cloned()
            .collect();
        assert_eq!(reported.len(), usize::from(!missing.is_empty()), "{why}");
        // The warning names exactly the expected members: a path that merely
        // contains one (`company.type` for `company`) is another member.
        if let Some(warning) = reported.first() {
            let listed = warning
                .split("block_condition names ")
                .nth(1)
                .and_then(|rest| rest.split(", which your plan").next())
                .unwrap_or_else(|| panic!("no listing in {warning}: {why}"));
            let mut named: Vec<&str> = listed.split(", ").collect();
            let mut expected: Vec<&str> =
                missing.iter().map(|member| member.as_str().expect("a member")).collect();
            named.sort_unstable();
            expected.sort_unstable();
            assert_eq!(named, expected, "{why}");
        }
    }
}

/// axum's own way to test an app that reads the peer: `MockConnectInfo`, which
/// its `ConnectInfo` extractor falls back to.
#[tokio::test]
async fn a_mocked_peer_is_looked_up_as_axums_own_extractor_reads_it() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let mocked: SocketAddr = format!("{PUBLIC_IP}:54321").parse().expect("peer");
    let app = app(guard(api.options())).layer(MockConnectInfo(mocked));

    let (status, body) = call(app, "/anything", None, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ip"], json!(PUBLIC_IP), "{body}");
    assert_eq!(body["error"], Value::Null, "{body}");
    assert_eq!(api.asked(), vec![PUBLIC_IP]);
}

/// A proxy appends the address it saw to whatever the visitor sent. A byte past
/// ASCII in the visitor's part hid the whole line, the proxy's entry with it, so
/// the proxy's own private address was read and nothing was checked.
#[tokio::test]
async fn a_forwarded_line_holding_bytes_past_ascii_is_still_read() {
    let api = Api::ok(json!({ "is_vpn": true })).await;
    let vpn = vec![Condition::from([("is_vpn", true)])];
    let app = app(guard(api.options().ip_selector(xff(1)).block_condition(vpn)));
    let forwarded = format!("\u{e9}, {PUBLIC_IP}");
    let mut request = Request::builder()
        .uri("/anything")
        .header("x-forwarded-for", HeaderValue::from_bytes(forwarded.as_bytes()).expect("bytes"))
        .body(Body::empty())
        .expect("request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([10, 0, 0, 1], 443))));

    let answer = app.oneshot(request).await.expect("call");

    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert_eq!(api.asked(), vec![PUBLIC_IP]);
}

/// A `500` names nothing to the visitor: the fields a site blocks on and what its
/// plan lacks are for the developer's log, once a minute.
#[tokio::test]
async fn a_failed_plan_check_tells_the_log_and_not_the_visitor() {
    let api = Api::ok(json!({})).await;
    let said = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&said);
    let options = api
        .options()
        .block_condition(vec![Condition::from([("is_vpn", true)])])
        .on_missing_field(OnMissingField::Fail)
        .on_error(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned())));
    let app = app(guard(options));

    for _ in 0..3 {
        let (status, body) = call(app.clone(), "/anything", Some(PUBLIC_IP), &[]).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({ "error": "internal error" }));
    }

    let said = said.lock().unwrap();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("block_condition names is_vpn"), "{}", said[0]);
}

/// Run again as a child process, since what `Found` prints goes to the process's
/// own standard error.
#[tokio::test]
async fn found_outside_the_layer_tells_the_log_and_not_the_visitor() {
    const CHILD: &str = "INTERNETDATA_AXUM_FOUND_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let app = Router::new().route("/", get(|Found(_): Found| async { "handled" }));
        for _ in 0..3 {
            let (status, body) = call(app.clone(), "/", Some(PUBLIC_IP), &[]).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(body, json!({ "error": "internal error" }));
        }
        return;
    }

    let name = "found_outside_the_layer_tells_the_log_and_not_the_visitor";
    let child = std::process::Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, "1")
        .output()
        .expect("the child run");

    let logged = String::from_utf8_lossy(&child.stderr);
    assert!(child.status.success(), "{logged}{}", String::from_utf8_lossy(&child.stdout));
    assert_eq!(logged.matches("extract MaybeFound instead").count(), 1, "{logged}");
}

/// The corpus's failed lookups: what each lets through, and the one line it
/// writes, at error level or as a warning, however many requests fail.
#[tokio::test]
async fn corpus_a_failed_lookup_is_said_once_a_minute() {
    let failed = corpus()["middleware"]["failedLookups"].clone();
    for case in failed["cases"].as_array().expect("cases") {
        for fail_closed in [false, true] {
            let name = case["name"].as_str().expect("a name");
            let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("u16");
            let mut headers = http::HeaderMap::new();
            for (header, value) in case["headers"].as_object().expect("headers") {
                let header: http::HeaderName = header.parse().expect("a header name");
                headers.insert(header, value.as_str().expect("text").parse().expect("a value"));
            }
            let status = StatusCode::from_u16(status).expect("a status");
            let api = Api::answering(case["body"].clone(), status, headers).await;

            let said = Arc::new(Mutex::new(Vec::new()));
            let level = |level: &'static str| {
                let said = Arc::clone(&said);
                Arc::new(move |line: &str| said.lock().unwrap().push((level, line.to_owned())))
            };
            let options = api
                .options()
                .api_key("key")
                .block_condition(from_json(&failed["condition"]).expect("a condition"))
                .fail_closed(fail_closed)
                .on_error(level("error"))
                .on_warn(level("warn"));
            let app = app(guard(options));

            for _ in 0..3 {
                let (status, body) = call(app.clone(), "/x", Some(PUBLIC_IP), &[]).await;
                if fail_closed {
                    assert_eq!(status, StatusCode::FORBIDDEN, "{name}");
                } else {
                    assert_eq!(status, StatusCode::OK, "{name}");
                    assert_eq!(body["attached"], json!(true), "{name}");
                    assert_eq!(body["country"], Value::Null, "{name}: no answer");
                    assert!(body["error"].is_string(), "{name}: the lookup failed");
                }
            }

            let said = said.lock().unwrap();
            if case["log"].is_null() {
                assert!(said.is_empty(), "{name}: {said:?}");
                continue;
            }
            assert_eq!(said.len(), 1, "{name}: {said:?}");
            assert_eq!(json!(said[0].0), case["log"]["level"], "{name}");
            let kind = case["log"]["names"].as_str().expect("a kind");
            assert!(said[0].1.starts_with(&format!("a lookup raised {kind}")), "{}", said[0].1);
            let outcome = if fail_closed { "refused" } else { "let through" };
            assert!(said[0].1.contains(outcome), "{}", said[0].1);
            if name == "wrong-base-url" {
                assert!(
                    said[0].1.contains("404") && said[0].1.contains("base URL"),
                    "{}",
                    said[0].1
                );
                assert!(!said[0].1.contains(&api.base_url), "{}", said[0].1);
                assert!(!said[0].1.contains("not found"), "the answer's text: {}", said[0].1);
            }
        }
    }
}

#[tokio::test]
async fn corpus_a_middleware_without_a_key_says_so_when_it_is_built() {
    let no_key = corpus()["middleware"]["noKey"].clone();
    let names = no_key["names"].as_str().expect("names").to_owned();
    for key in no_key["keys"].as_array().expect("keys") {
        let api = Api::ok(json!({})).await;
        let said = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&said);
        let options =
            api.options().on_warn(Arc::new(move |m: &str| sink.lock().unwrap().push(m.to_owned())));
        let options = key.as_str().into_iter().fold(options, |options, key| options.api_key(key));
        let app = app(guard(options));

        for _ in 0..2 {
            let (status, _) = call(app.clone(), "/x", Some(PUBLIC_IP), &[]).await;
            assert_eq!(status, StatusCode::OK, "{key}: it still works");
        }

        let said = said.lock().unwrap();
        assert_eq!(json!(said.len()), no_key["warnings"], "{key}: {said:?}");
        assert!(said[0].contains(&names), "{}", said[0]);
    }
}

/// An agent too long for a lookup's URL is cut to the bytes the API reads, so
/// the request is still checked, and refused.
#[tokio::test]
async fn corpus_a_long_agent_is_cut_and_the_request_still_refused() {
    let long = corpus()["middleware"]["longAgent"].clone();
    let ip = long["ip"].as_str().expect("an ip");
    let number = |value: &Value| usize::try_from(value.as_u64().expect("a number")).expect("usize");
    for case in long["agents"].as_array().expect("agents") {
        let api = Api::ok(json!({ "is_vpn": true })).await;
        let condition = from_json(&long["condition"]).expect("a condition");
        let options = api.options().api_key("key").block_condition(condition).allow_bots(true);
        let app = app(guard(options.on_warn(Arc::new(|_: &str| {}))));
        let repeat = case["repeat"].as_str().expect("text").repeat(number(&case["times"]));
        let agent = case["prefix"].as_str().expect("text").to_owned() + &repeat;
        let mut request = Request::builder()
            .uri("/x")
            .header("user-agent", HeaderValue::from_bytes(agent.as_bytes()).expect("bytes"))
            .body(Body::empty())
            .expect("request");
        let peer: SocketAddr = format!("{ip}:443").parse().expect("peer");
        request.extensions_mut().insert(ConnectInfo(peer));

        let answer = app.oneshot(request).await.expect("call");

        assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{}", long["why"]);
        assert_eq!(json!(api.asked().len()), long["expect"]["requests"]);
        let sent = String::from_utf8(agent.as_bytes()[..number(&case["sentBytes"])].to_vec())
            .expect("cut between two characters");
        assert_eq!(*api.agents.lock().unwrap(), [sent]);
    }
}
