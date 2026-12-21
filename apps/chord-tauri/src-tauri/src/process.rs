use anyhow::{Context, Result, bail};
use std::fmt::Write;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{oneshot, watch};

pub const COMMAND_OUTPUT_LIMIT: usize = 256 * 1024;
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// The most a pipe can hold, and so all a child can have left in it when it exits. A program it
/// left running may print without pause, which must not count as the child's output.
const PIPE_CAPACITY: usize = 1024 * 1024;

const READ_BUFFER_SIZE: usize = 16 * 1024;

#[derive(Debug)]
pub struct BoundedOutput {
    pub status: ExitStatus,
    pub stderr: BoundedStream,
    pub stdout: BoundedStream,
}

#[derive(Debug)]
pub struct BoundedStream {
    bytes: Vec<u8>,
    total_bytes: u64,
}

impl BoundedStream {
    fn push(&mut self, read: &[u8], limit: usize) {
        self.total_bytes = self.total_bytes.saturating_add(read.len() as u64);
        let remaining = limit.saturating_sub(self.bytes.len());
        self.bytes
            .extend_from_slice(&read[..read.len().min(remaining)]);
    }

    pub fn is_truncated(&self) -> bool {
        self.total_bytes > self.bytes.len() as u64
    }

    pub fn to_lossy_text(&self) -> String {
        let mut text = String::from_utf8_lossy(&self.bytes).into_owned();
        if self.is_truncated() {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let _ = write!(
                text,
                "[output truncated: retained {} of {} bytes]",
                self.bytes.len(),
                self.total_bytes
            );
        }
        text
    }
}

/// How soon the machine should run a child process when it is busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildPriority {
    /// Like any other program: level with whatever else is running.
    Ordinary,
    /// What a chord runs, which someone is waiting on: like an application. See
    /// `scheduling::give_application_role`.
    Chord,
}

/// Runs a child while continuously draining stdout and stderr, retaining at most `limit` bytes
/// from each stream. `kill_on_drop` and a separate Unix process group ensure aborting the future
/// cannot leave a verbose child running in the background.
///
/// On Unix the run ends when the child itself does. A program it leaves running (`command &`)
/// keeps running, and whatever that prints from then on is read and dropped. Windows pipes can't
/// be asked whether anything is left in them, so there the run ends once both streams do.
pub async fn bounded_output(
    command: &mut Command,
    limit: usize,
    timeout: Duration,
    priority: ChildPriority,
) -> Result<BoundedOutput> {
    command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    command.process_group(0);

    let mut child = command.spawn().context("failed to spawn child process")?;
    let child_id = child.id();
    if let (ChildPriority::Chord, Some(pid)) = (priority, child_id) {
        crate::scheduling::give_application_role(pid);
    }
    let mut process_group = ChildProcessGroupGuard::new(child_id);
    let stdout = child.stdout.take().context("child stdout was not piped")?;
    let stderr = child.stderr.take().context("child stderr was not piped")?;
    let (running, exited) = watch::channel(());
    let stdout = capture(stdout, limit, exited.clone());
    let stderr = capture(stderr, limit, exited);

    let read = |stream: Result<std::io::Result<BoundedStream>, oneshot::error::RecvError>| {
        stream
            .context("output reader stopped")?
            .context("failed to read child output")
    };
    let run = tokio::time::timeout(timeout, async {
        let status = child
            .wait()
            .await
            .context("failed to wait for child process")?;
        drop(running);
        Ok::<_, anyhow::Error>(BoundedOutput {
            status,
            stdout: read(stdout.await)?,
            stderr: read(stderr.await)?,
        })
    })
    .await;
    let Ok(output) = run else {
        process_group.kill();
        let _ = child.kill().await;
        let _ = child.wait().await;
        bail!("command timed out after {} seconds", timeout.as_secs());
    };
    // After any other failure the guard stops whatever is left.
    if output.is_ok() {
        process_group.disarm();
    }
    output
}

/// Collects a child's stream until its end, or until the child has exited and everything it
/// wrote is read. The stream is then still drained: closing it would kill a program the child
/// left running the next time that prints.
fn capture(
    mut pipe: impl ChildPipe,
    limit: usize,
    mut exited: watch::Receiver<()>,
) -> oneshot::Receiver<std::io::Result<BoundedStream>> {
    let (captured, result) = oneshot::channel();
    tokio::spawn(async move {
        let mut stream = BoundedStream {
            bytes: Vec::with_capacity(limit.min(READ_BUFFER_SIZE)),
            total_bytes: 0,
        };
        let mut buffer = [0_u8; READ_BUFFER_SIZE];
        let ended = loop {
            tokio::select! {
                biased;
                read = pipe.read(&mut buffer) => match read {
                    Ok(0) => break Ok(true),
                    Ok(read) => stream.push(&buffer[..read], limit),
                    Err(error) => break Err(error),
                },
                // Nothing is ever sent: the sender goes once the child has exited.
                _ = exited.changed(), if cfg!(unix) => {
                    let mut left = PIPE_CAPACITY;
                    break loop {
                        match pipe.read_available(&mut buffer) {
                            Ok(Some(0)) => break Ok(true),
                            Ok(Some(read)) => {
                                stream.push(&buffer[..read], limit);
                                left = left.saturating_sub(read);
                                if left == 0 {
                                    break Ok(false);
                                }
                            }
                            Ok(None) => break Ok(false),
                            Err(error) => break Err(error),
                        }
                    };
                }
            }
        };
        let is_open = matches!(ended, Ok(false));
        let _ = captured.send(ended.map(|_| stream));
        if is_open {
            while pipe.read(&mut buffer).await.is_ok_and(|read| read > 0) {}
        }
    });
    result
}

trait ChildPipe: AsyncRead + Unpin + Send + 'static {
    /// Reads what is in the pipe now: `None` if it is empty but some program still has it open.
    fn read_available(&mut self, buffer: &mut [u8]) -> std::io::Result<Option<usize>>;
}

#[cfg(unix)]
impl<T: AsyncRead + Unpin + Send + std::os::fd::AsRawFd + 'static> ChildPipe for T {
    fn read_available(&mut self, buffer: &mut [u8]) -> std::io::Result<Option<usize>> {
        // Asks the pipe itself. Tokio may not have heard yet that there is something to read.
        loop {
            let read =
                unsafe { libc::read(self.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
            if let Ok(read) = usize::try_from(read) {
                return Ok(Some(read));
            }
            let error = std::io::Error::last_os_error();
            match error.kind() {
                std::io::ErrorKind::Interrupted => {}
                std::io::ErrorKind::WouldBlock => return Ok(None),
                _ => return Err(error),
            }
        }
    }
}

#[cfg(not(unix))]
impl<T: AsyncRead + Unpin + Send + 'static> ChildPipe for T {
    fn read_available(&mut self, _: &mut [u8]) -> std::io::Result<Option<usize>> {
        unreachable!("only Unix reads what is left in the pipe once the child has exited")
    }
}

struct ChildProcessGroupGuard {
    armed: bool,
    child_id: Option<u32>,
}

impl ChildProcessGroupGuard {
    fn new(child_id: Option<u32>) -> Self {
        Self {
            armed: true,
            child_id,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }

    fn kill(&self) {
        #[cfg(unix)]
        {
            let Some(child_id) = self.child_id.and_then(|id| i32::try_from(id).ok()) else {
                return;
            };
            // The command is placed in a fresh process group above, so a negative pid is scoped
            // to this child and any descendants it spawned.
            unsafe {
                libc::kill(-child_id, libc::SIGKILL);
            }
        }
    }
}

impl Drop for ChildProcessGroupGuard {
    fn drop(&mut self) {
        if self.armed {
            self.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounds_both_output_streams_while_draining_the_child() {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("i=0; while [ $i -lt 4096 ]; do printf x; printf y >&2; i=$((i + 1)); done");

        let output = bounded_output(
            &mut command,
            128,
            Duration::from_secs(5),
            ChildPriority::Ordinary,
        )
        .await
        .unwrap();

        assert!(output.status.success());
        assert!(output.stdout.is_truncated());
        assert!(output.stderr.is_truncated());
        assert!(output.stdout.to_lossy_text().len() < 256);
        assert!(output.stderr.to_lossy_text().len() < 256);
    }

    #[tokio::test]
    async fn times_out_a_long_running_command() {
        let mut command = Command::new("sh");
        command.arg("-c").arg("sleep 30");

        let error = bounded_output(
            &mut command,
            128,
            Duration::from_millis(50),
            ChildPriority::Ordinary,
        )
        .await
        .unwrap_err();

        assert!(error.to_string().contains("timed out"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_left_printing_without_pause_does_not_hold_up_the_run() {
        // Stops by itself: it ends with the file that names it.
        let running = std::env::temp_dir().join(format!("chord-printing-{}", uuid::Uuid::new_v4()));
        std::fs::write(&running, "").unwrap();
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("(while [ -e \"$1\" ]; do head -c 100000 /dev/zero; done) &")
            .arg("sh")
            .arg(&running);
        let output = bounded_output(
            &mut command,
            128,
            Duration::from_secs(60),
            ChildPriority::Ordinary,
        )
        .await;
        std::fs::remove_file(running).unwrap();
        assert!(output.unwrap().status.success());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_left_running_neither_holds_up_the_run_nor_dies_with_it() {
        // Prints more than a pipe holds after the shell is gone, so it would block or be
        // killed if nobody read its output, and says when it is done.
        let done =
            std::env::temp_dir().join(format!("chord-left-running-{}", uuid::Uuid::new_v4()));
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(
                "echo started; (while [ ! -e \"$1.go\" ]; do sleep 0.05; done; \
                 head -c 200000 /dev/zero && touch \"$1\") &",
            )
            .arg("sh")
            .arg(&done);

        let output = bounded_output(
            &mut command,
            128,
            Duration::from_secs(60),
            ChildPriority::Ordinary,
        )
        .await
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.to_lossy_text(), "started\n");
        assert!(!done.exists());

        let go = done.with_extension("go");
        std::fs::write(&go, "").unwrap();
        tokio::time::timeout(Duration::from_secs(60), async {
            while !done.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the program was stopped or never finished printing");
        let _ = std::fs::remove_file(done);
        let _ = std::fs::remove_file(go);
    }
}

/// Execute the platform's standard command language, with the source passed intact.
pub(crate) fn shell_command(source: &str) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut command = tokio::process::Command::new("cmd.exe");
        command.args(["/d", "/s", "/c"]);
        command.raw_arg(format!("\"{source}\""));
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = tokio::process::Command::new("sh");
        command.arg("-c").arg(source);
        command
    }
}
