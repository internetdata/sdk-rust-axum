//! The official [axum](https://github.com/tokio-rs/axum) middleware for the
//! [InternetData](https://internetdata.io) API.
//!
//! It looks up the visitor behind each request - where they are, which network
//! they come from, and whether it is a VPN, a proxy, Tor or a hosting server -
//! and puts the answer on the request. Blocking is opt-in.
//!
//! It is a [`tower_layer::Layer`] for a tower service whose response is axum's
//! [`Response`], as an axum router's and its handlers' are. A service that
//! answers another type, `http::Response<Full<Bytes>>` say, doesn't compile
//! under it.
//!
//! ```no_run
//! use axum::{Router, routing::get};
//! use internetdata_axum::{Found, InternetData};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let guard = InternetData::new(
//!     internetdata::middleware::Options::new()
//!         .api_key(std::env::var("INTERNETDATA_API_KEY")?),
//! )?;
//!
//! let app: Router = Router::new().route("/", get(hello)).layer(guard);
//!
//! async fn hello(Found(found): Found) -> String {
//!     match &found.result {
//!         Some(result) => format!("Hello, visitor from {}", result.location.country_name),
//!         None => "Hello".to_owned(),
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! By default nothing is blocked. Every request carries a
//! [`internetdata::middleware::Lookup`] and your own handlers decide what that
//! means: a currency to show, a sign-up to review, a page to keep from some
//! countries.
//!
//! # Where the client address comes from
//!
//! By default the middleware reads axum's [`axum::extract::ConnectInfo`], which
//! is the socket peer - and which is **absent unless you served the app with
//! [`axum::Router::into_make_service_with_connect_info`]**. In a test, axum's
//! [`axum::extract::connect_info::MockConnectInfo`] stands in for it, as it
//! does for axum's own extractor. Behind nginx, a
//! load balancer or a CDN, that peer is your proxy: every visitor gets its
//! country and network, and a hosting rule would block every visitor you have.
//! Name your edge's header instead:
//!
//! ```
//! # use internetdata::middleware::Options;
//! Options::new().ip_selector(internetdata::middleware::header("CF-Connecting-IP"));
//! ```

use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::extract::connect_info::MockConnectInfo;
use axum::extract::{ConnectInfo, MatchedPath};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use http::{Request, StatusCode};
use internetdata::middleware::{ConditionError, Core, Lookup, Options, RequestView, Warn};

pub use internetdata::middleware;

/// How a blocked request is answered, and which requests are classified at all.
///
/// Both are here rather than in [`Options`] because both need the framework's
/// own request type, which the shared core deliberately does not know.
type Blocked = Arc<dyn Fn(&http::request::Parts, &Lookup) -> Response + Send + Sync>;
type Skip = Arc<dyn Fn(&http::request::Parts) -> bool + Send + Sync>;

/// How long one reason for a `500` stays unsaid after it is said.
const LOG_GAP: Duration = Duration::from_secs(60);

/// Where the reason for a `500` goes: it names what the site blocks on, so it is
/// for the developer's log and never for the visitor. Every request raises it,
/// so each reason is said at most once a minute.
#[derive(Clone)]
struct Failures {
    on_error: Option<Warn>,
    /// When each reason was last said. The reasons are the condition's own
    /// members, so there are only so many of them.
    said: Arc<Mutex<HashMap<String, Instant>>>,
}

impl Failures {
    /// Says why a request was answered `500`, unless the same reason was said
    /// within the last minute: which members are missing depends on the answer,
    /// so one reason must not silence another.
    fn say(&self, error: &ConditionError) {
        let message = error.to_string();
        let due = self.said.lock().is_ok_and(|mut said| {
            let due = said.get(&message).is_none_or(|at| at.elapsed() >= LOG_GAP);
            if due {
                said.insert(message.clone(), Instant::now());
            }
            due
        });
        if !due {
            return;
        }
        let message = message.strip_prefix("internetdata: ").unwrap_or(&message);
        match &self.on_error {
            Some(log) => log(message),
            None => eprintln!("[internetdata] error: {message}"),
        }
    }
}

/// The middleware, as a [`tower_layer::Layer`].
///
/// `.layer(guard)` on a [`axum::Router`], or around any tower service whose
/// response is axum's [`Response`].
#[derive(Clone)]
pub struct InternetData {
    core: Core,
    failures: Failures,
    on_blocked: Blocked,
    skip: Option<Skip>,
}

impl InternetData {
    /// Builds the middleware and a client when [`Options::client`] was not set.
    /// Refuses an empty condition list or a condition that constrains nothing.
    ///
    /// With [`OnMissingField::Fail`](middleware::OnMissingField::Fail), a
    /// condition naming a member your plan does not serve answers `500` with
    /// `{"error":"internal error"}`, and the reason goes to
    /// [`Options::on_error`], each one at most once a minute.
    pub fn new(options: Options) -> Result<Self, internetdata::Error> {
        let failures = Failures { on_error: options.on_error.clone(), said: Arc::default() };
        let core = Core::new(options)?;
        Ok(Self { core, failures, on_blocked: Arc::new(refuse), skip: None })
    }

    /// Answers a request the condition matched, replacing the `403`.
    ///
    /// The handler never runs either way.
    ///
    /// ```
    /// # use axum::response::IntoResponse;
    /// # use internetdata::middleware::Options;
    /// # fn f(key: String) -> Result<(), internetdata::Error> {
    /// internetdata_axum::InternetData::new(Options::new().api_key(key))?
    ///     .on_blocked(|_parts, found| {
    ///         let country = found.result.as_ref().map(|r| r.location.country.clone());
    ///         (axum::http::StatusCode::FORBIDDEN, format!("{country:?}")).into_response()
    ///     });
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn on_blocked<F>(mut self, on_blocked: F) -> Self
    where
        F: Fn(&http::request::Parts, &Lookup) -> Response + Send + Sync + 'static,
    {
        self.on_blocked = Arc::new(on_blocked);
        self
    }

    /// Skip classification for a request entirely - health checks, static
    /// assets, anything an app-wide layer would otherwise pay for.
    #[must_use]
    pub fn skip<F>(mut self, skip: F) -> Self
    where
        F: Fn(&http::request::Parts) -> bool + Send + Sync + 'static,
    {
        self.skip = Some(Arc::new(skip));
        self
    }
}

impl<S> tower_layer::Layer<S> for InternetData {
    type Service = InternetDataService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        InternetDataService {
            inner,
            core: self.core.clone(),
            failures: self.failures.clone(),
            on_blocked: Arc::clone(&self.on_blocked),
            skip: self.skip.clone(),
        }
    }
}

/// What [`InternetData`] wraps a service in. You never name this type.
#[derive(Clone)]
pub struct InternetDataService<S> {
    inner: S,
    core: Core,
    failures: Failures,
    on_blocked: Blocked,
    skip: Option<Skip>,
}

impl<S, B> tower_service::Service<Request<B>> for InternetDataService<S>
where
    S: tower_service::Service<Request<B>, Response = Response> + Clone + Send + 'static,
    S::Future: Send + 'static,
    B: Send + 'static,
{
    type Response = Response;
    type Error = S::Error;
    type Future = BoxFuture<'static, Result<Response, S::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request<B>) -> Self::Future {
        // The CLONE is the one that was polled ready; `self.inner` may not be.
        // Swapping rather than cloning in place is the tower idiom, and getting
        // it backwards is how a middleware calls a service that was never
        // readied.
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let core = self.core.clone();
        let failures = self.failures.clone();
        let on_blocked = Arc::clone(&self.on_blocked);
        let skip = self.skip.clone();

        Box::pin(async move {
            let (mut parts, body) = request.into_parts();
            if skip.is_some_and(|skip| skip(&parts)) {
                return inner.call(Request::from_parts(parts, body)).await;
            }

            let found = {
                // Every line of a repeated header, joined as one list (RFC 9110
                // section 5.3): reading the first alone let a visitor's own
                // `X-Forwarded-For` line stand in front of the proxy's.
                let header = |name: &str| {
                    // As bytes: a line holding any byte past ASCII was read as
                    // not sent, a proxy's `X-Forwarded-For` entry along with it.
                    let mut lines = parts
                        .headers
                        .get_all(name)
                        .iter()
                        .map(|v| String::from_utf8_lossy(v.as_bytes()));
                    let first = lines.next()?.into_owned();
                    Some(lines.fold(first, |joined, line| joined + ", " + &line))
                };
                let framework_ip = || {
                    let served = parts.extensions.get::<ConnectInfo<SocketAddr>>();
                    let mocked = || parts.extensions.get::<MockConnectInfo<SocketAddr>>();
                    served
                        .map(|ConnectInfo(addr)| *addr)
                        .or_else(|| mocked().map(|MockConnectInfo(addr)| *addr))
                        .map(|addr| addr.ip().to_string())
                };
                core.evaluate(&RequestView { header: &header, framework_ip: &framework_ip }).await
            };
            let found = match found {
                Ok(found) => found,
                // A condition naming a member the plan does not serve, with
                // OnMissingField::Fail. A LOOKUP failure never lands here: it
                // rides on Lookup::error and the visitor is let through.
                Err(error) => {
                    failures.say(&error);
                    return Ok(internal_error());
                }
            };

            if found.blocked {
                return Ok(on_blocked(&parts, &found));
            }
            parts.extensions.insert(found);
            inner.call(Request::from_parts(parts, body)).await
        })
    }
}

fn refuse(_parts: &http::request::Parts, _found: &Lookup) -> Response {
    // Written out rather than serialized: one fixed object is not worth a
    // serde_json dependency in a crate that otherwise needs none.
    (
        StatusCode::FORBIDDEN,
        [(http::header::CONTENT_TYPE, "application/json")],
        r#"{"error":"access denied"}"#,
    )
        .into_response()
}

/// Prints why [`Found`] rejected, once for each route, named as the app wrote
/// it rather than as the visitor asked for it.
fn tell_not_behind_the_layer(route: Option<&MatchedPath>) {
    static TOLD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let route = route.map_or("", MatchedPath::as_str);
    if !TOLD.lock().is_ok_and(|mut told| told.insert(route.to_owned())) {
        return;
    }
    let to = if route.is_empty() { String::new() } else { format!(" to {route}") };
    eprintln!(
        "[internetdata] error: a request{to} was answered 500: the route is not behind the \
         InternetData layer, or `skip` claimed the request; extract MaybeFound instead"
    );
}

/// The `500` a visitor gets, which says nothing of why.
fn internal_error() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(http::header::CONTENT_TYPE, "application/json")],
        r#"{"error":"internal error"}"#,
    )
        .into_response()
}

/// What the middleware found out about this visitor.
///
/// ```
/// use internetdata_axum::Found;
///
/// async fn handler(Found(found): Found) -> String {
///     format!("{:?}", found.result.map(|r| r.location.country.clone()))
/// }
/// ```
///
/// Rejects with `500` when the middleware did not run for this route, which is
/// a wiring mistake rather than something a visitor can cause. Use
/// [`MaybeFound`] on a route that is deliberately outside the layer, or one
/// `skip` claims. The body is `{"error":"internal error"}`; what is wrong is
/// printed to standard error, once for each route.
#[derive(Debug, Clone)]
pub struct Found(pub Lookup);

/// [`Found`], for a route where the middleware may not have run.
#[derive(Debug, Clone)]
pub struct MaybeFound(pub Option<Lookup>);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Found {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Lookup>().cloned().map(Self).ok_or_else(|| {
            tell_not_behind_the_layer(parts.extensions.get::<MatchedPath>());
            internal_error()
        })
    }
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for MaybeFound {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.extensions.get::<Lookup>().cloned()))
    }
}
