//! Child processes that can be stopped together with everything they started.

use crate::{Error, Result};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

async fn stop(child: &mut Child) {
    let Some(pid) = child.id() else { return };
    #[cfg(unix)]
    {
        use nix::sys::signal::{Signal, killpg};
        let group = nix::unistd::Pid::from_raw(pid.cast_signed());
        let _ = killpg(group, Signal::SIGTERM);
        // The one we started may be gone before what it started is, e.g. an
        // ffmpeg that is still writing the end of a recording.
        let all_gone = async {
            let _ = child.wait().await;
            while killpg(group, None).is_ok() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(4), all_gone).await.is_err() {
            let _ = killpg(group, Signal::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(0x0800_0000).output().await;
    }
    let _ = child.kill().await;
}

/// Runs to completion, handing over stdout line by line.
/// Returns whether it succeeded and the tail of stderr.
pub async fn run(mut cmd: Command, cancel: &CancellationToken, mut on_line: impl FnMut(&str)) -> Result<(bool, String)> {
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take().ok_or_else(|| std::io::Error::other("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| std::io::Error::other("no stderr"))?;
    let errors = tokio::spawn(async move {
        let mut tail = std::collections::VecDeque::new();
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            tracing::debug!(target: "child", "{l}");
            if tail.len() == 40 {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        Vec::from(tail).join("\n")
    });
    let mut lines = BufReader::new(stdout).lines();
    loop {
        tokio::select! {
            () = cancel.cancelled() => {
                stop(&mut child).await;
                return Err(Error::Canceled);
            }
            line = lines.next_line() => match line {
                Ok(Some(l)) => on_line(&l),
                Ok(None) => break,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    let status = tokio::select! {
        () = cancel.cancelled() => {
            stop(&mut child).await;
            return Err(Error::Canceled);
        }
        s = child.wait() => s?,
    };
    Ok((status.success(), errors.await.unwrap_or_default()))
}

/// Runs to completion and returns everything written to stdout (up to `max`).
pub async fn capture(mut cmd: Command, timeout: Duration, max: u64) -> Result<(bool, Vec<u8>, String)> {
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take().ok_or_else(|| std::io::Error::other("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| std::io::Error::other("no stderr"))?;
    let work = async {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut out_reader = stdout.take(max);
        let mut err_reader = stderr.take(256 * 1024);
        tokio::try_join!(out_reader.read_to_end(&mut out), err_reader.read_to_end(&mut err))?;
        Ok::<_, std::io::Error>((out, String::from_utf8_lossy(&err).into_owned()))
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(r) => {
            let (out, err) = r?;
            if out.len() as u64 >= max {
                stop(&mut child).await;
                return Err(Error::invalid("That page lists more than this app can read at once"));
            }
            Ok((child.wait().await?.success(), out, err))
        }
        Err(_) => {
            stop(&mut child).await;
            Err(Error::download(crate::ErrorCode::Network, "The site took too long to answer"))
        }
    }
}
