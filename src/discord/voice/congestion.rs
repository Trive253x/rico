//! The system's network queue, full for a moment: on Windows it is error
//! 10055 (`WSAENOBUFS`). It is not a lost connection: the packet is skipped,
//! as if the network had lost it, and the call goes on.

use std::io;
use std::time::Duration;

use tokio::time::Instant;

/// Full for this long without a break, it is a problem of the socket after
/// all: the connection starts again with a new one.
const TOO_LONG: Duration = Duration::from_secs(3);

/// `WSAENOBUFS` on Windows, `ENOBUFS` elsewhere.
#[cfg(windows)]
const FULL: i32 = 10055;
#[cfg(target_os = "linux")]
const FULL: i32 = 105;
#[cfg(not(any(windows, target_os = "linux")))]
const FULL: i32 = 55;

/// One direction of the socket.
#[derive(Default)]
pub struct Congestion {
    /// Since when every packet has been refused.
    since: Option<Instant>,
    /// Packets skipped in the whole connection.
    skipped: u64,
}

impl Congestion {
    /// What became of a packet: `Ok(None)` if the queue was full and it is
    /// skipped, the error if it is another one or this lasts too long.
    pub fn check<T>(&mut self, result: io::Result<T>, now: Instant) -> io::Result<Option<T>> {
        match result {
            Ok(done) => {
                self.since = None;
                Ok(Some(done))
            }
            Err(e) if e.raw_os_error() == Some(FULL) => {
                let since = *self.since.get_or_insert(now);
                if now.duration_since(since) >= TOO_LONG {
                    return Err(e);
                }
                self.skipped += 1;
                // Few lines however many packets.
                if self.skipped.is_power_of_two() {
                    tracing::warn!(
                        "voice: network queue full, {} packets skipped so far",
                        self.skipped
                    );
                }
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> io::Result<usize> {
        Err(io::Error::from_raw_os_error(FULL))
    }

    #[test]
    fn a_full_queue_skips_packets_but_not_forever() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut c = Congestion::default();
        // A burst refused at once, however many packets.
        for _ in 0..1000 {
            assert!(matches!(c.check(full(), at(0)), Ok(None)));
        }
        assert!(matches!(c.check(full(), at(2900)), Ok(None)));
        // One that leaves: it starts from zero.
        assert!(matches!(c.check(Ok(12), at(2950)), Ok(Some(12))));
        assert!(matches!(c.check(full(), at(3100)), Ok(None)));
        assert!(matches!(c.check(full(), at(6000)), Ok(None)));
        assert_eq!(c.skipped, 1003);
        assert!(c.check(full(), at(6100)).is_err(), "3 s without a break");
    }

    #[test]
    fn the_other_errors_stay_errors() {
        let refused = Err::<usize, _>(io::Error::from(io::ErrorKind::ConnectionRefused));
        let mut c = Congestion::default();
        assert!(c.check(refused, Instant::now()).is_err());
        assert_eq!(c.skipped, 0);
    }
}
