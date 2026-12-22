#[cfg(not(target_vendor = "apple"))]
use std::time::Duration;

#[cfg(target_vendor = "apple")]
pub(crate) use super::apple::{now, sleep_until};

#[cfg(not(target_vendor = "apple"))]
pub(crate) fn now() -> Duration {
    static ORIGIN: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    ORIGIN.get_or_init(web_time::Instant::now).elapsed()
}

#[cfg(not(target_vendor = "apple"))]
pub(crate) async fn sleep_until(deadline: Duration) {
    let remaining = deadline.saturating_sub(now());
    #[cfg(not(target_arch = "wasm32"))]
    futures_timer::Delay::new(remaining).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(
        remaining
            .as_nanos()
            .div_ceil(1_000_000)
            .min(i32::MAX as u128) as u32,
    )
    .await;
}

/// Waits for a short duration in a Send future, including on WebAssembly.
pub(crate) async fn sleep_for(delay: std::time::Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    sleep_until(now() + delay).await;
    #[cfg(target_arch = "wasm32")]
    {
        // Keep the JS timer out of the future. Only the sender lives until the timer fires.
        let (wake, wait) = futures_channel::oneshot::channel();
        gloo_timers::callback::Timeout::new(delay.as_millis() as u32, move || {
            let _ = wake.send(());
        })
        .forget();
        let _ = wait.await;
    }
}
