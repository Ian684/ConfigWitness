use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    extract::Request as AxumRequest,
    http::{
        HeaderMap, HeaderValue, Method, StatusCode, Version,
        header::{CONTENT_LENGTH, CONTENT_TYPE, EXPECT, TRANSFER_ENCODING},
    },
    response::Response,
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::{io, net::TcpListener, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::Semaphore,
    time::{Instant, timeout, timeout_at},
};

const HEAD_LIMIT: usize = 8192;
const BODY_LIMIT: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(4);
const MAX_CONNECTIONS: usize = 8;

#[derive(Clone, Copy)]
struct AcceptedAt(Instant);

pub(crate) struct Request {
    pub method: String,
    pub route: String,
    headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(name)
            .and_then(|value| std::str::from_utf8(value.as_bytes()).ok())
            .map(str::trim)
    }
}

pub(crate) fn run(listener: TcpListener, router: Router) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
            let mut http = http1::Builder::new();
            http.keep_alive(false)
                .auto_date_header(false)
                .max_buf_size(HEAD_LIMIT)
                .max_headers(40)
                .timer(TokioTimer::new())
                .header_read_timeout(DEADLINE);
            loop {
                let (mut socket, _) = listener.accept().await?;
                let Ok(slot) = Arc::clone(&connections).try_acquire_owned() else {
                    let _ = timeout(
                        DEADLINE,
                        socket.write_all(b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: text/plain\r\nContent-Length: 15\r\n\r\nStudio is busy."),
                    ).await;
                    continue;
                };
                let router = router.clone().layer(Extension(AcceptedAt(Instant::now())));
                let connection = http.serve_connection(TokioIo::new(socket), TowerToHyperService::new(router));
                tokio::spawn(async move {
                    let _slot = slot;
                    let _ = timeout(DEADLINE * 2, connection).await;
                });
            }
        })
}

pub(crate) async fn read(request: AxumRequest) -> Result<Request, ()> {
    let started = request
        .extensions()
        .get::<AcceptedAt>()
        .map_or_else(Instant::now, |time| time.0);
    let (head, body) = request.into_parts();
    let route = head.uri.path();
    if head.version != Version::HTTP_11
        || head.uri.authority().is_some()
        || head.uri.query().is_some()
        || route.len() > 512
        || !route.starts_with('/')
        || route.starts_with("//")
        || route.contains(['#', '\\'])
        || head.headers.contains_key(TRANSFER_ENCODING)
        || head.headers.contains_key(EXPECT)
        || head
            .headers
            .keys()
            .any(|name| head.headers.get_all(name).iter().count() != 1)
        || head
            .headers
            .values()
            .any(|value| std::str::from_utf8(value.as_bytes()).is_err())
    {
        return Err(());
    }
    let length = head
        .headers
        .get(CONTENT_LENGTH)
        .map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.trim().parse::<usize>().ok())
                .ok_or(())
        })
        .transpose()?
        .unwrap_or(0);
    if length > BODY_LIMIT || (head.method != Method::POST && length != 0) {
        return Err(());
    }
    let body = timeout_at(started + DEADLINE, to_bytes(body, BODY_LIMIT))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;
    if body.len() != length {
        return Err(());
    }
    Ok(Request {
        method: head.method.to_string(),
        route: route.to_owned(),
        headers: head.headers,
        body: body.to_vec(),
    })
}

pub(crate) fn reply(status: u16, content_type: &'static str, body: impl Into<Body>) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() =
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    headers.insert("content-security-policy", HeaderValue::from_static(
        "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'none'",
    ));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    response
}
