//! Serial off-thread worker wired into `Runtime` without killing the loop on EOF.

use super::{Result, Runtime};
use std::{
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};
use stilra_wlclient_transport::Poll;

/// Run jobs serially off the event thread and deliver results in submission order.
pub fn worker<M: 'static, J: Send + 'static, R: Send + 'static>(
    runtime: &mut Runtime<'_, M>,
    name: &str,
    mut process: impl FnMut(J) -> R + Send + 'static,
    mut receive: impl FnMut(&mut M, R) -> Result<()> + 'static,
) -> Result<Sender<J>> {
    let (jobs, requests) = mpsc::channel();
    let (results, replies) = mpsc::channel();
    let (reader, mut writer) = UnixStream::pair()?;
    thread::Builder::new().name(name.into()).spawn(move || {
        for job in requests {
            if results.send(process(job)).is_err() || writer.write_all(&[1]).is_err() {
                break;
            }
        }
    })?;
    let poll = runtime.poll.clone();
    runtime.on_readable(reader, move |model, reader| {
        handle_worker_readable(&poll, reader, &replies, model, &mut receive)
    })?;
    Ok(jobs)
}

fn handle_worker_readable<M, R>(
    poll: &Poll,
    reader: &mut UnixStream,
    replies: &Receiver<R>,
    model: &mut M,
    receive: &mut impl FnMut(&mut M, R) -> Result<()>,
) -> Result<bool> {
    let mut byte = [0u8; 1];
    match reader.read(&mut byte) {
        Ok(0) => {
            let _ = poll.unwatch(reader.as_fd());
            return Ok(true);
        }
        Ok(_) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
            ) =>
        {
            return Ok(true);
        }
        Err(error) => return Err(error),
    }

    match replies.recv() {
        Ok(reply) => receive(model, reply)?,
        Err(_) => {
            let _ = poll.unwatch(reader.as_fd());
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::handle_worker_readable;
    use std::{
        io::Write,
        os::{fd::AsFd, unix::net::UnixStream},
        sync::mpsc,
    };
    use stilra_wlclient_transport::Poll;

    #[test]
    fn worker_eof_unwatches_reader_without_killing_runtime() {
        let poll = Poll::new().unwrap();
        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        let (tx, rx) = mpsc::channel();
        poll.watch(reader.as_fd(), 1).unwrap();

        tx.send(42u32).unwrap();
        writer.write_all(&[1]).unwrap();

        let mut received = Vec::new();
        let keep_running =
            handle_worker_readable(&poll, &mut reader, &rx, &mut received, &mut |out, value| {
                out.push(value);
                Ok(())
            })
            .unwrap();
        assert!(keep_running);
        assert_eq!(received, vec![42]);

        // Simulate worker exit / Sender drop: writer closes -> EOF on reader.
        drop(tx);
        drop(writer);

        let keep_running =
            handle_worker_readable(&poll, &mut reader, &rx, &mut received, &mut |out, value| {
                out.push(value);
                Ok(())
            })
            .expect("worker EOF must not error and kill Runtime");
        assert!(keep_running, "worker EOF must keep Runtime alive");
        assert_eq!(
            poll.try_wait().unwrap(),
            None,
            "EOF reader must be unwatched so epoll does not busy-loop"
        );
    }
}
