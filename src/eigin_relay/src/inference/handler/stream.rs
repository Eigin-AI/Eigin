use super::Reservation;
use crate::AppState;
use crate::error::AppError;
use crate::inference::upstream::BoxStream;
use crate::inference::usage::{self, UsageBlock};
use crate::model_status::{Source, measurement::StreamMeasurement, store::now_ms};
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures::StreamExt;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;

/// The bounded queue applies backpressure when the client reads slowly.
const STREAM_CHANNEL_BUFFER: usize = 64;

type Downstream = mpsc::Sender<Result<Bytes, AppError>>;

pub(super) fn relay(
    mut upstream: BoxStream,
    started: Instant,
    state: Arc<AppState>,
    reservation: Reservation,
) -> Response {
    let (tx, rx) = mpsc::channel(STREAM_CHANNEL_BUFFER);
    let status = state.model_status.clone();
    tokio::spawn(async move {
        let mut relay = StreamRelay::new(started, &reservation.model.id);
        let end = relay.forward(&mut upstream, &tx).await;
        let usage = relay.delivered.finish();
        if end.reportable(&tx) {
            status.record(relay.measurement.finish(
                reservation.model.id.clone(),
                Source::Traffic,
                now_ms(),
                started.elapsed(),
            ));
        }
        reservation
            .settle(usage.reported, usage.output_shipped)
            .await;
    });

    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "text/event-stream".parse().unwrap());
    headers.insert("cache-control", "no-cache".parse().unwrap());
    headers.insert("x-accel-buffering", "no".parse().unwrap());
    (StatusCode::OK, headers, body).into_response()
}

struct StreamRelay<'a> {
    started: Instant,
    model_id: &'a str,
    measurement: StreamMeasurement,
    delivered: DeliveredUsage,
    downstream_backpressured: bool,
}

enum End {
    Cancelled,
    UpstreamFailure,
    Eof,
}

impl End {
    fn reportable(&self, tx: &Downstream) -> bool {
        match self {
            Self::Cancelled => false,
            Self::UpstreamFailure => true,
            Self::Eof => !tx.is_closed(),
        }
    }
}

impl<'a> StreamRelay<'a> {
    fn new(started: Instant, model_id: &'a str) -> Self {
        Self {
            started,
            model_id,
            measurement: StreamMeasurement::default(),
            delivered: DeliveredUsage::default(),
            downstream_backpressured: false,
        }
    }

    async fn forward(&mut self, upstream: &mut BoxStream, tx: &Downstream) -> End {
        while let Some(chunk) = upstream.next().await {
            let bytes = match chunk {
                Ok(bytes) => bytes,
                Err(error) => return self.forward_error(tx, error).await,
            };
            self.measurement.observe(&bytes, self.started.elapsed());
            self.note_backpressure(tx);
            // Count output only after its chunk was accepted by the response channel.
            if tx.send(Ok(bytes.clone())).await.is_err() {
                return End::Cancelled;
            }
            self.delivered.scan(&bytes);
        }
        End::Eof
    }

    fn note_backpressure(&mut self, tx: &Downstream) {
        if tx.capacity() > 0 {
            return;
        }
        self.measurement.mark_backpressure();
        if !self.downstream_backpressured {
            tracing::debug!(model = %self.model_id, "downstream backpressure; upstream rate sample omitted");
            self.downstream_backpressured = true;
        }
    }

    async fn forward_error(&mut self, tx: &Downstream, error: AppError) -> End {
        self.measurement.mark_failure();
        // Sample closure before sending the error; the client may close in response to it.
        let cancelled = tx.is_closed();
        let _ = tx.send(Err(error)).await;
        if cancelled {
            End::Cancelled
        } else {
            End::UpstreamFailure
        }
    }
}

#[derive(Default)]
struct DeliveredUsage {
    pending: Vec<u8>,
    reported: Option<UsageBlock>,
    output_shipped: bool,
}

impl DeliveredUsage {
    fn scan(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
        let scan_to = self
            .pending
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        if let Ok(text) = std::str::from_utf8(&self.pending[..scan_to]) {
            for line in text.lines() {
                if let Some(usage) = usage::extract_from_sse_line(line) {
                    self.reported = Some(usage);
                }
                self.output_shipped |= usage::carries_output(line);
            }
        }
        self.pending.drain(..scan_to);
    }

    fn finish(mut self) -> Self {
        if !self.pending.is_empty() {
            self.scan(b"\n");
        }
        self
    }
}
