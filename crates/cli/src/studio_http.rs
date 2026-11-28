use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const HEAD_LIMIT: usize = 8192;
const BODY_LIMIT: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(4);

pub(crate) struct Request {
    pub method: String,
    pub route: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

struct Head {
    method: String,
    route: String,
    headers: Vec<(String, String)>,
    end: usize,
    content_length: usize,
}

pub(crate) fn read(stream: &mut TcpStream) -> io::Result<Request> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid HTTP request");
    let deadline = Instant::now() + DEADLINE;
    let mut bytes = Vec::with_capacity(HEAD_LIMIT + BODY_LIMIT);
    let head = loop {
        if let Some(head) = head(&bytes)? {
            break head;
        }
        if bytes.len() >= HEAD_LIMIT {
            return Err(invalid());
        }
        receive(stream, &mut bytes, HEAD_LIMIT, deadline)?;
    };
    let end = head.end + head.content_length;
    if bytes.len() > end {
        return Err(invalid());
    }
    while bytes.len() < end {
        receive(stream, &mut bytes, end, deadline)?;
    }
    Ok(Request {
        method: head.method,
        route: head.route,
        headers: head.headers,
        body: bytes.split_off(head.end),
    })
}

fn head(bytes: &[u8]) -> io::Result<Option<Head>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid HTTP header");
    let mut parsed_headers = [httparse::EMPTY_HEADER; 40];
    let mut request = httparse::Request::new(&mut parsed_headers);
    let httparse::Status::Complete(end) = request.parse(bytes).map_err(|_| invalid())? else {
        return Ok(None);
    };
    let method = request.method.ok_or_else(invalid)?;
    let route = request.path.ok_or_else(invalid)?;
    if request.version != Some(1)
        || end > HEAD_LIMIT
        || route.len() > 512
        || !route.starts_with('/')
        || route.starts_with("//")
        || route.contains(['?', '#', '\\'])
    {
        return Err(invalid());
    }
    let mut headers = Vec::<(String, String)>::new();
    for field in request.headers.iter() {
        let field_value = std::str::from_utf8(field.value)
            .map_err(|_| invalid())?
            .trim();
        if field.name.eq_ignore_ascii_case("transfer-encoding")
            || field.name.eq_ignore_ascii_case("expect")
            || headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(field.name))
        {
            return Err(invalid());
        }
        headers.push((field.name.into(), field_value.into()));
    }
    let size = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, size)| size.parse::<usize>().map_err(|_| invalid()))
        .transpose()?
        .unwrap_or(0);
    if size > BODY_LIMIT || (method != "POST" && size != 0) {
        return Err(invalid());
    }
    Ok(Some(Head {
        method: method.into(),
        route: route.into(),
        headers,
        end,
        content_length: size,
    }))
}

fn receive(
    stream: &mut TcpStream,
    bytes: &mut Vec<u8>,
    limit: usize,
    deadline: Instant,
) -> io::Result<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(remaining))?;
    let mut buffer = [0; 4096];
    let maximum = (limit - bytes.len()).min(buffer.len());
    let count = stream.read(&mut buffer[..maximum])?;
    if count == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    bytes.extend_from_slice(&buffer[..count]);
    Ok(())
}

pub(crate) fn reply(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Content Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    stream.set_write_timeout(Some(DEADLINE))?;
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Content-Security-Policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'none'\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}
