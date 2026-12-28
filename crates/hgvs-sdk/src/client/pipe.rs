//! Keep a blocked reader off the caller's thread and limit the data waiting for it.
use std::{
    io::{self, Read},
    sync::mpsc,
    thread,
    time::Duration,
};

const PIPE_POLL_INTERVAL: Duration = Duration::from_millis(10);
const PIPE_CHUNK_BYTES: usize = 64 * 1024;
const PIPE_CHANNEL_CAP: usize = 4;
const PIPE_THREAD_STACK_BYTES: usize = 256 * 1024;

struct Pipe {
    data_rx: mpsc::Receiver<io::Result<(Vec<u8>, usize)>>,
    free_tx: mpsc::SyncSender<Vec<u8>>,
    current: Option<(Vec<u8>, usize, usize)>,
    stopped: fn() -> bool,
}

/// Read in bounded chunks, returning WouldBlock while waiting for input.
pub fn interruptible(
    reader: impl Read + Send + 'static,
    stopped: fn() -> bool,
) -> io::Result<Box<dyn Read>> {
    let (data_tx, data_rx) = mpsc::sync_channel::<io::Result<(Vec<u8>, usize)>>(PIPE_CHANNEL_CAP);
    let (free_tx, free_rx) = mpsc::sync_channel::<Vec<u8>>(PIPE_CHANNEL_CAP);
    for _ in 0..PIPE_CHANNEL_CAP {
        let _ = free_tx.try_send(vec![0u8; PIPE_CHUNK_BYTES]);
    }
    thread::Builder::new()
        .name("hgvs-input".into())
        .stack_size(PIPE_THREAD_STACK_BYTES)
        .spawn(move || read_loop(reader, &free_rx, &data_tx, stopped))?;
    Ok(Box::new(Pipe {
        data_rx,
        free_tx,
        current: None,
        stopped,
    }))
}

fn read_loop(
    mut reader: impl Read,
    free_rx: &mpsc::Receiver<Vec<u8>>,
    data_tx: &mpsc::SyncSender<io::Result<(Vec<u8>, usize)>>,
    stopped: fn() -> bool,
) {
    while let Ok(mut buf) = free_rx.recv() {
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => {
                    if data_tx.send(Ok((buf, n))).is_err() {
                        return;
                    }
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    // Keep this buffer. Forward the pause so the consumer can flush pending
                    // rows, and notice when it has cancelled and closed its end.
                    if data_tx.send(Err(err)).is_err() {
                        return;
                    }
                    thread::park_timeout(PIPE_POLL_INTERVAL);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {
                    if stopped() {
                        return;
                    }
                }
                Err(err) => {
                    let _ = data_tx.send(Err(err));
                    return;
                }
            }
        }
    }
}

fn copy_from_buf(buf: &[u8], start: usize, len: usize, out: &mut [u8]) -> usize {
    let avail = len.saturating_sub(start);
    let n = avail.min(out.len());
    if let (Some(src), Some(dst)) = (buf.get(start..start + n), out.get_mut(..n)) {
        dst.copy_from_slice(src);
    }
    n
}

impl Read for Pipe {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if (self.stopped)() {
            return Err(io::Error::other("interrupted by Ctrl-C"));
        }
        if out.is_empty() {
            return Ok(0);
        }
        if self.current.is_none() {
            // Yield to pending output when the producer stops writing.
            match self.data_rx.recv_timeout(PIPE_POLL_INTERVAL) {
                Ok(data) => {
                    let (buf, len) = data?;
                    self.current = Some((buf, 0, len));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
        let Some((buf, pos, len)) = self.current.as_mut() else {
            return Ok(0);
        };
        let n = copy_from_buf(buf, *pos, *len, out);
        *pos += n;
        if *pos >= *len
            && let Some((done, _, _)) = self.current.take()
        {
            let _ = self.free_tx.try_send(done);
        }
        Ok(n)
    }
}

/// Opening a named pipe can itself block until a writer arrives.
pub(super) fn named_pipe(path: &std::path::Path) -> io::Result<Option<Box<dyn Read>>> {
    #[cfg(unix)]
    {
        use std::{
            fs::{File, metadata},
            os::unix::fs::FileTypeExt,
            path::PathBuf,
        };
        if metadata(path)?.file_type().is_fifo() {
            struct Fifo(PathBuf, Option<File>);
            impl Read for Fifo {
                fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                    let file = match &mut self.1 {
                        Some(file) => file,
                        None => self.1.insert(File::open(&self.0)?),
                    };
                    file.read(buf)
                }
            }
            return interruptible(Fifo(path.into(), None), || false).map(Some);
        }
    }
    #[cfg(windows)]
    super::disk_path(path)?;
    #[cfg(not(any(unix, windows)))]
    let _ = path;
    Ok(None)
}
