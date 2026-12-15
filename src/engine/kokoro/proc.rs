//! Child-process helper shared by the phonemizer and the player.
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

/// Wait for `child` for at most `limit`. On expiry the child is killed and
/// reaped and `Ok(None)` is returned.
pub(crate) fn wait_deadline(
    child: &mut Child,
    limit: Duration,
) -> std::io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
