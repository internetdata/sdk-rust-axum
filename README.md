# [<img src="https://s3.internetdata.io/internetdata-public/brand/mark.svg" alt="InternetData" height="28"/>](https://internetdata.io/?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum) InternetData axum Middleware

[![crates.io](https://img.shields.io/crates/v/internetdata-axum.svg)](https://crates.io/crates/internetdata-axum)
[![docs.rs](https://img.shields.io/docsrs/internetdata-axum)](https://docs.rs/internetdata-axum)
[![license](https://img.shields.io/github/license/internetdata/sdk-rust-axum.svg)](LICENSE)

The official [axum](https://github.com/tokio-rs/axum) middleware for the [InternetData](https://internetdata.io/?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum) API.

It looks up the visitor behind each request, where they are, which network they come from and whether it's a VPN, a proxy, Tor or a hosting server, and puts the answer on the request. Blocking is opt-in.

It is a `tower::Layer` for a tower service whose response is axum's `Response`, as an axum router's and its handlers' are. A service that answers another type, `http::Response<Full<Bytes>>` say, doesn't compile under it.

## Getting Started

```bash
cargo add internetdata-axum internetdata
```

Requires Rust 1.85 or newer, and axum 0.8.

**Start with a free API key**, no card needed: create one in the [console](https://app.internetdata.io/?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum) and pass it in. A free key answers the basics on its organization's quota: the Tor, relay and anycast flags, the hostname, `location` to the country and `asn` without its `type`. Past the quota, each lookup raises `quota_exceeded` until the quota resets, which here is a failed lookup ([below](#when-a-lookup-fails)). A paid plan answers more, the company and its abuse contact, the VPN and proxy flags, the city, WHOIS, the services and a domain's records among them, at the volume you need ([pricing](https://internetdata.io/pricing?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum)).

```rust
use axum::{Router, routing::get};
use internetdata::middleware::Options;
use internetdata_axum::{Found, InternetData};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let guard = InternetData::new(
        Options::new().api_key(std::env::var("INTERNETDATA_API_KEY")?),
    )?;

    let app = Router::new().route("/", get(hello)).layer(guard);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn hello(Found(found): Found) -> String {
    match &found.result {
        Some(result) => format!("Hello, visitor from {}", result.location.country_name),
        None => "Hello".to_owned(),
    }
}
```

By default nothing is blocked. Every request carries a `Lookup` and your own handlers decide what it means: a currency to show, a sign-up to review, a page to keep from some countries.

`Found` rejects with `500` on a route the layer does not cover, which is a wiring mistake rather than something a visitor can cause. Use `MaybeFound` where that is deliberate.

## Blocking

Set a `block_condition` and a matching request is answered with `403` and never reaches your handlers.

To look up visitors without blocking anyone, leave out `block_condition`. An empty list can never match a request, so `InternetData::new` returns an error if you pass `block_condition(vec![])`.

```rust
use internetdata::middleware::{Condition, Options};

Options::new().block_condition(vec![Condition::from([(
    "location",
    Condition::from([("country", vec!["CU", "IR", "KP"])]),
)])]);
```

A condition is written in the shape of a result, keyed by the same names the API uses, and only the members you name are considered, so it can refuse on anything in the answer. The country works on every plan, and so does the first of these:

```rust
use internetdata::middleware::{Bound, Condition};

// anycast space or a Tor node: a list is OR
vec![Condition::from([("is_anycast", true)]), Condition::from([("is_tor", true)])];

// crawlers and other bots, on a paid plan
Condition::from([("is_bot", true)]);

// an ISP proxy, on a paid plan that includes it: a proxy server in a datacenter on address space an internet
// service provider registers or announces, so you can treat it apart from a datacenter proxy
Condition::from([("is_ispproxy", true)]);

// anonymity
vec![Condition::from([("is_vpn", true)]), Condition::from([("is_tor", true)])];

// one provider
Condition::new()
    .with("is_vpn", true)
    .with("vpn", Condition::from([("provider", "nordvpn")]));

// a numeric threshold
Condition::from([("dcproxy", Condition::from([("hits", Bound::gte(5.0))]))]);
```

Values are matched by equality, strings without regard to case. A `Vec` means any-of. A member the answer holds as a list (`web`'s rows, `pubproxy.protocols`) matches when any one element does, an object term against a single row. `Bound::gte`, `gt`, `lte` and `lt` compare numbers and chain into a range (`Bound::gte(5.0).and_lt(100.0)`); every bound you give must hold. Members set to `false` or `Value::Null` are ignored, and so is an entry of a `Vec` that names nothing (`false`, `Value::Null`, an empty condition or list, a bound with no end set), so a condition states the signals you act on; one that constrains nothing would match every request, and is refused when the middleware is built rather than silently blocking all your traffic.

A rule on residential proxies or on hosting also refuses people on iCloud Private Relay, Apple's service for iPhone and Mac users, because the addresses it uses are often seen as both. If you act on either, do it in a handler and let `is_relay` through first:

```rust
# use internetdata_axum::Found;
async fn sign_up(Found(found): Found) -> &'static str {
    match &found.result {
        Some(result) if result.is_relay => "welcome",
        Some(result) if result.is_resproxy == Some(true) || result.is_hosting == Some(true) => {
            "please confirm your email"
        }
        _ => "welcome",
    }
}
```

A policy that lives in your app's config rather than in its source is read with `from_json`, which takes the same shape:

```rust
let condition = internetdata::middleware::from_json(&serde_json::json!({
    "location": { "country": ["CU", "IR", "KP"] },
}))?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

### Let verified crawlers through

`allow_bots(true)` sends a request's own `User-Agent` with its lookup when it names a crawler, and a request whose answer's `user_agent` verdict is `verified`, a real Googlebot say, is never refused, whatever `block_condition` matches. The answer still reaches your handler, its `user_agent` naming the agent and the verdict:

```rust
use internetdata::middleware::{Condition, Options};

Options::new()
    .api_key(std::env::var("INTERNETDATA_API_KEY")?)
    .allow_bots(true)
    .block_condition(vec![Condition::from([("is_bot", true)])]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

It is off by default, so the cache holds one answer per address rather than one per agent. Any other agent, or none, is not sent, since its verdict could only be `not_bot`. One address is looked up with at most four crawler agents an hour: past those its lookup sends none, and a request passes as a crawler only where the answer's `bot.verified` is true. The verdict needs a paid plan that includes it: a key on any other plan is never answered one, so nothing is let through and the middleware says so once, as `on_missing_field` says. With it on, a condition can name the verdict too: `Condition::from([("user_agent", Condition::from([("verdict", "spoofed")]))])` refuses a request posing as a crawler. It doesn't refuse one past its address's four agents, whose verdict is never asked, and nothing tells such a request apart yet.

Replace the refusal with `on_blocked`:

```rust
# use axum::response::IntoResponse;
# use internetdata::middleware::Options;
# fn f(key: String) -> Result<(), internetdata::Error> {
internetdata_axum::InternetData::new(Options::new().api_key(key))?
    .on_blocked(|_parts, _found| {
        (axum::http::StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS, "Not available in your country")
            .into_response()
    });
# Ok(())
# }
```

## Where the client address comes from

This is the setting that decides whether any of the above works, and it is the one thing only you can get right.

By default the middleware reads axum's `ConnectInfo<SocketAddr>`, which is the socket peer, and which is **absent entirely unless you serve the app with `into_make_service_with_connect_info`**, as the example above does. Behind nginx, a load balancer, or a CDN, that peer is your proxy, and that is the address that gets looked up: every visitor gets your proxy's country and network, and if it is a hosting address, a hosting rule blocks everyone. nginx on the same machine is `127.0.0.1` and a load balancer usually has a private address, which the middleware answers locally without a lookup, as an address with no country, and logs a warning.

For an edge that writes the address into its own header, name the header:

```rust
use internetdata::middleware::{Options, header};

Options::new().ip_selector(header("CF-Connecting-IP")); // or True-Client-IP
```

That header is read from every connection, whatever your proxy settings, so name it only when your edge is the one way in: let only its published address ranges reach the app, or have your own proxy drop the header from every other connection. Otherwise a visitor who reaches the app directly picks the address that gets looked up.

In a test, axum's `MockConnectInfo` stands in for `ConnectInfo`, as it does for axum's own extractor.

`xff(0)` reads the left-most `X-Forwarded-For` entry. Be aware that the left-most entry is whatever the caller sent, because proxies append to that header, so it's only trustworthy when an edge you control overwrites it. If you know how many proxies sit in front, count from the right instead: `xff(1)` is the address your nearest proxy saw.

Some proxies write the visitor's address with its port. Whichever selector answers it, the port and any brackets are left off, so `45.83.91.1:51234` is looked up as `45.83.91.1`.

Anything else, pass your own closure. It receives a `RequestView` and returns an address:

```rust
use std::sync::Arc;
use internetdata::middleware::{IpSelector, Options};

let mine: IpSelector = Arc::new(|view| (view.header)("x-real-ip"));
Options::new().ip_selector(mine);
```

If the address resolves to a private one, the middleware says so once through `on_warn`. That is expected on localhost and is the signal to fix your configuration anywhere else.

## When a lookup fails

The request is let through, and the reason is on `Lookup::error`. Our outage should not become yours, so a network failure, a rate limit, a spent quota or a rejected key all fail open.

```rust
# use internetdata_axum::Found;
async fn handler(Found(found): Found) -> &'static str {
    if let Some(error) = &found.error {
        tracing::warn!(%error, "internetdata unavailable");
    }
    "ok"
}
```

Set `fail_closed(true)` to block instead. Private addresses are answered locally and never fail, so this will not lock you out in development.

The middleware also says so in your log, each at most once a minute. A key the API refuses (`unauthorized`, `forbidden`) is an error, since no request is being checked until you set one that works, and goes to `on_error`. A network failure, a server error or a rate limit is a warning, and goes to `on_warn`. A `bad_request` is not logged, since a visitor can cause one, but for a `404`: your `base_url` names no lookup API, so no request is being checked, and that is an error too. Built with no key, or a blank one, and no client of yours, the middleware warns once that it looks addresses up on the small quota your server's own address has. Both default to standard error.

A spent quota is a `429`, which `internetdata` raises as `quota_exceeded`. Here it is a failed lookup like any other: nothing is attached (`found.result` is `None`) and the request goes on, or is refused under `fail_closed(true)`. The error is on `found.error`. An answer with a true `cap_reached` (none does today) is raised as a capped error instead, and its `capped()` holds the answer:

```rust
# use internetdata_axum::Found;
async fn hello(Found(found): Found) -> String {
    match found.error.as_deref().and_then(|error| error.capped()).and_then(|capped| capped.lookup())
    {
        Some(capped) => {
            format!("Hello, visitor from {} (capped)", capped.location.country_name)
        }
        None => "Hello".to_owned(),
    }
}
```

A site that fails open would not otherwise hear that its key is past the quota, so the middleware logs a spent quota's `429` and a capped answer alike at error level, naming `quota_exceeded`, at most once a minute. It goes to standard error unless you say where:

```rust
# use std::sync::Arc;
# use internetdata::middleware::Options;
Options::new().on_error(Arc::new(|message| tracing::error!("{message}")));
```

## Cost and latency

Answers are cached per middleware for an hour, so a returning visitor costs nothing, and private addresses never leave the process. A cache miss is one request to our API, bounded at 2500 ms by default and not retried: on a request path, failing open quickly beats holding a visitor while we try again. Both are adjustable, and so is the cache, through a client you build yourself and pass as `client`.

Layer the routes that matter rather than the whole router, or skip what you do not care about:

```rust
# use internetdata::middleware::Options;
# fn f(key: String) -> Result<(), internetdata::Error> {
internetdata_axum::InternetData::new(Options::new().api_key(key))?
    .skip(|parts| parts.uri.path().starts_with("/healthz"));
# Ok(())
# }
```

If you already hold an `internetdata::Client`, pass it as `client` and the middleware will share it rather than building a second cache.

Beyond a few million distinct visitors a day, stop calling the API per request: look addresses up locally in [our databases](https://internetdata.io/databases?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum) instead.

## Absent is not false

A free key's answers are the basics, which leave out `is_vpn`, `is_hosting`, `is_cdn`, the five proxy flags (`is_ispproxy` and `ispproxy` among them), `is_bot` and the carrier, satellite and service flags, the detail behind them, `company` and `abuse`, and the paid members inside `location` and `asn`, such as `location.city`. A field the answer leaves out is `None`, which means "not in this answer" rather than "checked, and no". That is every member, `is_bot`, `is_carrier`, `is_satellite`, `is_ssh`, `is_smtp`, `is_web`, `is_dns_resolver` and `is_bittorrent`, `asn.type`, `company` and `abuse` included, with no exception; a `block_condition` on one still reports the gap, by the object's name for a term inside `company` or `abuse`.

```rust
# fn f(result: &internetdata::Lookup) -> bool {
result.is_vpn.unwrap_or(false);   // when you only want the flag
result.is_bot.is_none();          // in the basics: not served
result.company.is_none();         // in the basics: no company
# }
```

A `block_condition` naming a member your plan does not serve, `location.city`, `asn.type`, `company` or `is_bot` in the basics included, can never match, so the middleware warns once instead of failing silently. Set `on_missing_field(OnMissingField::Fail)` to make it an error: each request is then answered `500` with `{"error":"internal error"}`, and the reason, which names the members, goes to `on_error`, each reason at most once a minute.

## Other Libraries

There are official InternetData client libraries available for many languages including PHP, Python, Go, Java, and Ruby. See our GitHub at https://github.com/internetdata for more.

## About InternetData

Geolocation, anonymity, ownership, network, service and domain data for any IP address, AS or domain, by API or as databases you download.

[<picture><source media="(prefers-color-scheme: dark)" srcset="https://s3.internetdata.io/internetdata-public/brand/logo-dark.svg"><img src="https://s3.internetdata.io/internetdata-public/brand/logo.svg" alt="InternetData" height="40"/></picture>](https://internetdata.io/?utm_source=readme&utm_medium=referral&utm_campaign=sdk-rust-axum)

## License

This project is licensed under the [MIT License](LICENSE).
