/// Seconds since the Unix epoch, or `None` if the system clock is before it.
pub(crate) fn unix_seconds() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs() as i64)
}
