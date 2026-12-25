//! Capture requests from an installed command and replay a fixed HTTP reply.

mod server;

use server::Answer;
use std::io;
use std::net::Ipv4Addr;
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

/// Wire details needed for the client contract. Never retain credential values.
#[derive(Clone, Debug)]
pub struct Call {
    /// HTTP method.
    pub method: String,
    /// Request target, including any query.
    pub path: String,
    /// Was a credential sent?
    pub authorized: bool,
    /// The request line and the headers as they came, without the value of a credential.
    pub head: String,
    /// Raw request body.
    pub body: String,
    /// Ephemeral client TCP port, used to check connection reuse.
    pub peer_port: Option<u16>,
}

/// Run a command against a loopback-only endpoint and serve one reply.
pub fn replay(command: &mut Command, status: u16, body: &str) -> io::Result<(Output, Vec<Call>)> {
    scripted(&[(status, body)], |url| {
        command.args(["--url", url]).output()
    })
}

/// Run a caller with a sequence of fixed replies. Unexpected calls receive HTTP 500.
pub fn scripted<T: Send>(
    replies: &[(u16, &str)],
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let responses: Vec<Reply<'_>> = replies
        .iter()
        .map(|&(status, body)| (status, body, &[][..]))
        .collect();
    with_headers(&responses, execute)
}

/// Status, fixed body, and additional response headers.
pub type Reply<'a> = (u16, &'a str, &'a [(&'a str, &'a str)]);

/// Replay fixed responses including timing and correlation headers.
pub fn with_headers<T: Send>(
    replies: &[Reply<'_>],
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let decide = |i: usize, _: &Call, url: &str| {
        let (status, body, headers) = replies.get(i).copied().unwrap_or((500, "", &[]));
        let owned = |&(name, value): &(&str, &str)| (name.to_owned(), value.to_owned());
        let mut headers: Vec<_> = headers.iter().map(owned).collect();
        if status == 307 {
            headers.push(("Location".to_owned(), format!("{url}/other")));
        }
        Answer {
            headers,
            ..Answer::now(status, body.to_owned())
        }
    };
    server::run(decide, execute)
}

/// Serve requests with a dynamic handler on an ephemeral loopback port until `execute` finishes.
pub fn serve<T: Send>(
    handler: impl Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync,
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let decide = |_: usize, call: &Call, _: &str| {
        let (status, body, headers) = handler(call);
        Answer {
            headers,
            ..Answer::now(status, body)
        }
    };
    server::run(decide, execute)
}

/// Behavior for one scripted request on a concurrent loopback server.
#[derive(Debug)]
pub enum Action {
    /// Reply immediately with HTTP status and body.
    Reply {
        /// HTTP status code.
        status: u16,
        /// Response body.
        body: String,
    },
    /// Wait for `delay` before replying (interruptible on server shutdown).
    Delayed {
        /// Minimum delay before sending the response.
        delay: Duration,
        /// HTTP status code.
        status: u16,
        /// Response body.
        body: String,
    },
    /// Reply with a packed body.
    Packed {
        /// The body as gzip makes it.
        body: Vec<u8>,
    },
    /// Reply with explicit headers and raw body bytes (`{url}` in header values becomes the server URL).
    ReplyWith {
        /// HTTP status code.
        status: u16,
        /// Additional response headers.
        headers: Vec<(String, String)>,
        /// Response body bytes.
        body: Vec<u8>,
    },
    /// Write raw HTTP response bytes and close the connection.
    Raw(Vec<u8>),
    /// Hold the request open until the test finishes.
    Stall,
}

/// Serve concurrent requests with per-request actions and an arrival hook.
pub fn serve_actions<T: Send>(
    actions: Vec<Action>,
    on_arrival: impl Fn(usize) + Send + Sync,
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let mut action_iter = actions.into_iter();
    serve_matching(
        |i, _| {
            on_arrival(i);
            action_iter.next().unwrap_or(Action::Reply {
                status: 500,
                body: String::new(),
            })
        },
        execute,
    )
}

/// Choose the reply by input when request arrival order is unspecified.
pub fn serve_matching<T: Send>(
    mut action_for: impl FnMut(usize, &str) -> Action + Send,
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    serve_calls(|i, call| action_for(i, &call.body), execute)
}

/// Choose the reply by the whole request, such as by its address.
pub fn serve_calls<T: Send>(
    mut action_for: impl FnMut(usize, &Call) -> Action + Send,
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let decide = |i: usize, call: &Call, url: &str| match action_for(i, call) {
        Action::Packed { body } => Answer {
            headers: vec![("Content-Encoding".to_owned(), "gzip".to_owned())],
            ..Answer::now(200, body)
        },
        Action::ReplyWith {
            status,
            headers,
            body,
        } => Answer {
            headers: headers
                .into_iter()
                .map(|(k, v)| (k, v.replace("{url}", url)))
                .collect(),
            ..Answer::now(status, body)
        },
        Action::Raw(raw) => Answer {
            raw: Some(raw),
            ..Answer::now(200, Vec::new())
        },
        Action::Reply { status, body } => Answer::now(status, body),
        Action::Delayed {
            delay,
            status,
            body,
        } => Answer {
            wait: Some(delay),
            ..Answer::now(status, body)
        },
        Action::Stall => Answer {
            wait: Some(Duration::MAX),
            ..Answer::now(503, String::new())
        },
    };
    server::run(decide, execute)
}

/// Failure at the raw TCP boundary before a normal recovery reply.
#[derive(Debug, Clone, Copy)]
pub enum Fault {
    /// Close with unread input to force an actual TCP reset.
    Reset,
    /// Advertise a longer body than the bytes sent.
    Truncated,
    /// Leave the client waiting for response headers until its deadline.
    Timeout,
    /// Announce a rate limit without finishing the response body.
    StalledLimit,
    /// Start a success response without finishing it.
    StalledSuccess,
}

/// Count attempts after breaking the first connection on an ephemeral loopback port.
#[expect(
    clippy::disallowed_methods,
    reason = "Only the test helper binds an ephemeral IPv4 loopback port to inject TCP faults"
)]
pub fn interrupt(
    command: &mut Command,
    fault: Fault,
    recovery: &str,
) -> io::Result<(Output, usize)> {
    use std::{
        io::Write,
        net::{Shutdown, TcpListener, TcpStream},
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    thread::scope(|scope| {
        let child = scope.spawn(|| {
            let output = command
                .arg("--url")
                .arg(format!("http://{address}"))
                .output();
            // A connection without any request wakes accept after the command exits.
            drop(TcpStream::connect(address)?);
            output
        });
        let mut attempts = 0;
        loop {
            let (mut socket, _) = listener.accept()?;
            if socket.peek(&mut [0])? == 0 {
                break;
            }
            attempts += 1;
            if attempts == 1 {
                match fault {
                    Fault::Reset => continue,
                    Fault::Truncated => socket.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Request-Id: cut\r\nContent-Length: 32\r\n\r\n{")?,
                    Fault::Timeout => {}
                    Fault::StalledLimit => socket.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 180\r\nX-Request-Id: busy\r\nContent-Length: 32\r\n\r\n{")?,
                    Fault::StalledSuccess => socket.write_all(b"HTTP/1.1 200 OK\r\nX-Request-Id: slow\r\nContent-Length: 32\r\n\r\n{")?,
                }
                if !matches!(fault, Fault::Truncated) {
                    io::copy(&mut socket, &mut io::sink())?;
                    continue;
                }
            } else {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    recovery.len(),
                    recovery
                )?;
            }
            socket.shutdown(Shutdown::Write)?;
            io::copy(&mut socket, &mut io::sink())?;
        }
        let output = child
            .join()
            .map_err(|_| io::Error::other("caller panicked"))??;
        Ok((output, attempts))
    })
}
