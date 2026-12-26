//! As much of an HTTP server as the tests need: one for each caller, gone when the caller is.
//!
//! It ends without a call to itself. A closed connection keeps its port for half a minute or
//! longer, and the tests start thousands of servers, so one more connection for each used up
//! nearly all the ports of a Mac.

use crate::Call;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

/// How often the server looks whether its caller has finished.
const LOOK: Duration = Duration::from_millis(1);
/// A longer body goes out in chunks, as from servers that don't count first.
const CHUNKED_FROM: usize = 32 * 1024;

/// The reply to one request.
pub(crate) struct Answer {
    /// Hold the request open for this long. No reply comes if the caller finishes first.
    pub(crate) wait: Option<Duration>,
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) raw: Option<Vec<u8>>,
}

impl Answer {
    pub(crate) fn now(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            wait: None,
            status,
            headers: Vec::new(),
            body: body.into(),
            raw: None,
        }
    }

    fn write(&self, mut stream: &TcpStream) -> io::Result<()> {
        if let Some(raw) = &self.raw {
            return stream.write_all(raw);
        }
        let mut reply = format!("HTTP/1.1 {} Reply\r\n", self.status);
        for (name, value) in &self.headers {
            reply += &format!("{name}: {value}\r\n");
        }
        let (length, body) = (self.body.len(), &self.body);
        let end: &[u8] = if length < CHUNKED_FROM {
            reply += &format!("Content-Length: {length}\r\n\r\n");
            b""
        } else {
            reply += &format!("Transfer-Encoding: chunked\r\n\r\n{length:x}\r\n");
            b"\r\n0\r\n\r\n"
        };
        stream.write_all(&[reply.as_bytes(), body, end].concat())
    }
}

/// Give each row of a VCF in a fixed reply the name that was sent, with its genome build. A test
/// writes such a reply without the build.
fn name_as_sent(call: &Call, body: &mut Vec<u8>) {
    let names = call.body.split('"').filter(|name| name.contains("|GRCh3"));
    let mut names = names.peekable();
    if names.peek().is_none() {
        return;
    }
    let Ok(text) = str::from_utf8(body) else {
        return;
    };
    let mut text = text.to_owned();
    for name in names {
        if let Some((row, _)) = name.rsplit_once('|') {
            for input in ["\"input\":", "\"input\": "] {
                text = text.replace(&format!("{input}\"{row}\""), &format!("{input}\"{name}\""));
            }
        }
    }
    *body = text.into_bytes();
}

/// Whether the caller has finished.
#[derive(Default)]
struct Finished(Mutex<bool>, Condvar);

impl Finished {
    /// Wait until the caller has finished, but no longer than this. True if it has.
    fn within(&self, limit: Duration) -> bool {
        let wait = self
            .1
            .wait_timeout_while(lock(&self.0), limit, |finished| !*finished);
        *wait.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Says that the caller has finished, also if it panics.
struct Finish<'a>(&'a Finished);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        *lock(&self.0.0) = true;
        self.0.1.notify_all();
    }
}

struct HangUp<'a>(&'a TcpStream);

impl Drop for HangUp<'_> {
    fn drop(&mut self) {
        // The other side may have hung up already.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Answer requests until `execute` is done. `decide` gets one at a time, in the order in which
/// they came, with its number and the address of the server.
#[expect(
    clippy::disallowed_methods,
    reason = "Only the test helper binds an ephemeral IPv4 loopback port"
)]
pub(crate) fn run<T: Send>(
    decide: impl FnMut(usize, &Call, &str) -> Answer + Send,
    execute: impl FnOnce(&str) -> io::Result<T> + Send,
) -> io::Result<(T, Vec<Call>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}", listener.local_addr()?);
    let (finished, seen) = (Finished::default(), Mutex::new((decide, Vec::new())));
    let output = thread::scope(|scope| {
        let caller = scope.spawn(|| {
            let _finish = Finish(&finished);
            execute(&url)
        });
        let mut open: Vec<Weak<TcpStream>> = Vec::new();
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let stream = Arc::new(stream);
                    open.retain(|s| s.strong_count() > 0);
                    open.push(Arc::downgrade(&stream));
                    let (url, finished, seen) = (&url, &finished, &seen);
                    scope.spawn(move || {
                        let _hang_up = HangUp(&stream);
                        // A caller that breaks off is no fault of the server.
                        let _ = talk(&stream, url, finished, seen);
                    });
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    if finished.within(LOOK) {
                        break;
                    }
                }
                Err(err) if err.kind() == ErrorKind::ConnectionAborted => {}
                Err(err) => return Err(err),
            }
        }
        for stream in &open {
            if let Some(stream) = stream.upgrade() {
                drop(HangUp(&stream));
            }
        }
        caller
            .join()
            .map_err(|_| io::Error::other("caller panicked"))?
    })?;
    let (_, calls) = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
    Ok((output, calls))
}

/// Answer the requests of one connection, one after the other.
fn talk(
    stream: &TcpStream,
    url: &str,
    finished: &Finished,
    seen: &Mutex<(impl FnMut(usize, &Call, &str) -> Answer, Vec<Call>)>,
) -> io::Result<()> {
    // Some systems hand the listener's setting on.
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    let port = stream.peer_addr()?.port();
    let mut reader = BufReader::new(stream);
    while let Some(call) = read(&mut reader, port)? {
        let answer = {
            let (decide, calls) = &mut *lock(seen);
            let mut answer = decide(calls.len(), &call, url);
            name_as_sent(&call, &mut answer.body);
            calls.push(call);
            answer
        };
        if answer.wait.is_some_and(|wait| finished.within(wait)) {
            break;
        }
        answer.write(stream)?;
        if answer.raw.is_some() {
            break;
        }
    }
    Ok(())
}

/// The next request, or None if the caller has hung up.
fn read(reader: &mut impl BufRead, port: u16) -> io::Result<Option<Call>> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace().map(str::to_owned);
    let (Some(method), Some(path)) = (words.next(), words.next()) else {
        return Ok(None);
    };
    let (mut length, mut authorized) = (0, false);
    let mut head = line;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.split_once(':') else {
            break;
        };
        let is_credential = name.eq_ignore_ascii_case("Authorization");
        authorized |= is_credential;
        head += if is_credential { name } else { &line };
        if name.eq_ignore_ascii_case("Content-Length") {
            length = value.trim().parse().map_err(io::Error::other)?;
        }
        if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Err(io::Error::other("the clients send a length"));
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(Call {
        method,
        path,
        authorized,
        head,
        body: String::from_utf8(body).map_err(io::Error::other)?,
        peer_port: Some(port),
    }))
}
