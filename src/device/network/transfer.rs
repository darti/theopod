//! One strict-TLS HTTP transfer: buffers, body reading and chunk storage.
use super::{Clock, STOP, STOP_WAKE, at, bounded, domain, internal_free, protocol, request};
use allocator_api2::vec::Vec;
use core::{
    cell::Cell,
    sync::atomic::{AtomicU32, Ordering},
};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, with_timeout};
use embedded_io_async::{Read, Write};
use embedded_tls::{
    Aes128GcmSha256, Certificate, CertificateRef, CertificateVerifyRef, TlsCipherSuite, TlsClock,
    TlsConfig, TlsConnection, TlsContext, TlsError, TlsVerifier,
};
use reqwless::{
    request::{Method, Request, RequestBuilder},
    response::BodyReader,
};
use theo_podcasts::{
    catalogue::MAX_URL_BYTES,
    cover::COVER_MAX_JPEG,
    download::DownloadOutcome,
    media::AUDIO_CHUNK,
    network_policy::{Purpose, Redirects, ResponseHeaders, Root, endpoint, log_host},
    recorded::Recorded,
    runtime::{Command, FEED_CHUNK, FeedChunk, Reply, audio_chunk},
    search::SEARCH_MAX_BODY,
    worker::{self, Error},
};
struct StrictVerifier<'a>(embedded_tls::webpki::CertVerifier<'a, Aes128GcmSha256, Clock, 4096>);
impl TlsVerifier<Aes128GcmSha256> for StrictVerifier<'_> {
    fn set_hostname_verification(&mut self, host: &str) -> Result<(), TlsError> {
        self.0.set_hostname_verification(host)
    }
    fn verify_certificate(
        &mut self,
        hash: &<Aes128GcmSha256 as TlsCipherSuite>::Hash,
        cert: CertificateRef,
    ) -> Result<(), TlsError> {
        if Clock::now().is_none() {
            return Err(TlsError::InvalidCertificate);
        }
        self.0.verify_certificate(hash, cert)
    }
    fn verify_signature(&mut self, signature: CertificateVerifyRef) -> Result<(), TlsError> {
        self.0.verify_signature(signature)
    }
}
/// Body bytes per pump step: a whole TLS record (16 KiB of plaintext), so
/// storing one record overlaps decrypting the next (t-160), as one audio
/// request (t-162).
const BODY_STEP_BYTES: usize = AUDIO_CHUNK;
/// TCP receive buffer, hence the advertised window (in PSRAM; smoltcp
/// scales the window above 64 KiB). With the Wi-Fi RX buffers below, the
/// socket stays full during a download: the board, not the network, bounds
/// it (t-161).
const TCP_RX_BYTES: usize = 256 * 1024;
/// Longest silence tolerated mid-body (t-208). At weak RSSI the link
/// freezes for tens of seconds while TCP backs off its retransmissions;
/// aborting at 15 s forced a new TCP + TLS handshake, which failed first.
const BODY_STALL: Duration = Duration::from_secs(45);

/// Monotonic count of TLS errors that ended a request or body (t-207);
/// timeouts are logged at their stage and not counted here.
pub(super) static TRANSPORT_FAULTS: AtomicU32 = AtomicU32::new(0);
/// Logs the TLS error behind a failed `stage`, which reqwless flattens
/// into `Network(Other)` (t-207), and counts it.
fn transport_fault(stage: &'static str, last: &Cell<Option<TlsError>>) {
    if let Some(error) = last.take() {
        TRANSPORT_FAULTS.fetch_add(1, Ordering::Relaxed);
        log::warn!("network: {stage} transport {error:?}");
    }
}
pub(super) struct Buffers {
    tcp_rx: Vec<u8, &'static esp_alloc::ExternalMemory>,
    tcp_tx: Vec<u8, &'static esp_alloc::ExternalMemory>,
    tls_rx: Vec<u8, &'static esp_alloc::ExternalMemory>,
    tls_tx: Vec<u8, &'static esp_alloc::ExternalMemory>,
    headers: Vec<u8, &'static esp_alloc::ExternalMemory>,
    chunk: Vec<u8, &'static esp_alloc::ExternalMemory>,
    /// The audio step being stored while `chunk` is filled (t-160).
    back: Vec<u8, &'static esp_alloc::ExternalMemory>,
    /// A cover body (t-265): empty, without capacity, outside a cover pass.
    pub(super) cover: Vec<u8, &'static esp_alloc::ExternalMemory>,
}
fn buffer(n: usize) -> Result<Vec<u8, &'static esp_alloc::ExternalMemory>, Error> {
    let mut bytes = Vec::new_in(&esp_alloc::ExternalMemory);
    bytes.try_reserve_exact(n).map_err(|_| Error::Network)?;
    bytes.resize(n, 0);
    Ok(bytes)
}
impl Buffers {
    pub(super) fn new() -> Result<Self, Error> {
        Ok(Self {
            // The receive window: the server keeps sending while a chunk is
            // stored. At 4 KB each chunk waited a round trip (t-133).
            tcp_rx: buffer(TCP_RX_BYTES)?,
            tcp_tx: buffer(4096)?,
            tls_rx: buffer(16640)?,
            tls_tx: buffer(4096)?,
            headers: buffer(8192)?,
            chunk: buffer(BODY_STEP_BYTES)?,
            back: buffer(BODY_STEP_BYTES)?,
            cover: Vec::new_in(&esp_alloc::ExternalMemory),
        })
    }
}
/// A `Protocol` error for a URL the policy refuses, logged with its reason.
///
/// Names the stage and only the URL's host, so an `Authority` refusal shows
/// which origin to review (t-222).
fn policy<'a>(
    stage: &'static str,
    purpose: Purpose,
    url: &'a str,
) -> impl Fn(theo_podcasts::network_policy::Error) -> Error + 'a {
    move |reason| {
        log::warn!(
            "network: {purpose:?} URL of {} refused by policy ({reason:?})",
            log_host(url)
        );
        protocol(stage)
    }
}

/// Every page/redirect has a fresh hostname-verifying TLS connection. Body
/// facts reach the owner only after validated framing; arbitrary EOF is rejected.
pub(super) async fn transfer(
    stack: embassy_net::Stack<'_>,
    original: &str,
    purpose: Purpose,
    buffers: &mut Buffers,
) -> Result<(), Error> {
    let mut redirects =
        Redirects::new(original, purpose).map_err(policy("redirect policy", purpose, original))?;
    let mut url = heapless_url(original)?;
    let mut range = heapless::String::<32>::new();
    loop {
        if Clock::now().is_none() {
            return Err(Error::Trust);
        }
        let requested = url.clone();
        let target =
            endpoint(&requested, purpose).map_err(policy("endpoint", purpose, &requested))?;
        let ips = bounded(
            10,
            stack.dns_query(target.host, embassy_net::dns::DnsQueryType::A),
        )
        .await
        .map_err(at("dns"))?
        .map_err(|_| at("dns")(Error::Network))?;
        let ip = *ips.first().ok_or(Error::Network)?;
        let mut socket =
            embassy_net::tcp::TcpSocket::new(stack, &mut buffers.tcp_rx, &mut buffers.tcp_tx);
        socket.set_timeout(Some(Duration::from_secs(15)));
        bounded(10, socket.connect((ip, 443)))
            .await
            .map_err(at("connect"))?
            .map_err(|_| at("connect")(Error::Network))?;
        let root: &[u8] = match target.root {
            Root::GtsR4 => include_bytes!("../../../docs/experiments/t106-runtime/gtsr4.der"),
            Root::IsrgX1 => include_bytes!("../../../docs/experiments/t106-runtime/isrgrootx1.der"),
        };
        let config = TlsConfig::new().with_server_name(target.host);
        let verifier = StrictVerifier(embedded_tls::webpki::CertVerifier::new(Certificate::X509(
            root,
        )));
        let mut tls = TlsConnection::<_, Aes128GcmSha256>::new(
            socket,
            &mut buffers.tls_rx,
            &mut buffers.tls_tx,
        );
        bounded(20, tls.open(TlsContext::new(&config, verifier)))
            .await
            .map_err(at("handshake"))?
            .map_err(|e| {
                log::warn!("network: TLS {e:?}");
                worker::handshake_error(e)
            })?;
        let last_tls = Cell::new(None);
        let mut tls = Recorded::new(&mut tls, &last_tls);
        // A kept audio partial resumes with `Range`/`If-Range` (t-156,
        // ADR-0029), sent on every hop: a redirect ignores them, and
        // If-Range makes the final host send the whole body unless its
        // representation matches. One query site for both purposes: each
        // awaited `Reply` costs 2 KB of this frame on core0's stack. A cover
        // is fetched unconditionally (t-265).
        let (etag, modified, from) = if purpose == Purpose::Audio
            || (purpose == Purpose::Feed && redirects.forward_conditionals())
        {
            match domain(if purpose == Purpose::Audio {
                Command::DownloadRange
            } else {
                Command::SyncConditionals
            })
            .await?
            {
                Reply::Conditionals { etag, modified } => (etag, modified, 0),
                // The If-Range validator travels in `etag`.
                Reply::Range { from, validator } => (validator, heapless::String::new(), from),
                reply => {
                    log::warn!("network: conditionals got {}", reply.name());
                    return Err(Error::Protocol);
                }
            }
        } else {
            (heapless::String::new(), heapless::String::new(), 0)
        };
        if from > 0 {
            log::info!("network: resuming audio at {from} B");
        }
        let headers = theo_podcasts::network_policy::request_headers(
            &mut range,
            from,
            etag.as_str(),
            modified.as_str(),
        );
        bounded(
            15,
            Request::get(target.path)
                .host(target.host)
                .headers(&headers)
                .build()
                .write_header(&mut tls),
        )
        .await
        .map_err(at("request"))?
        .map_err(|_| {
            transport_fault("request", &last_tls);
            at("request")(Error::Network)
        })?;
        bounded(15, tls.flush())
            .await
            .map_err(at("flush"))?
            .map_err(|_| {
                transport_fault("flush", &last_tls);
                at("flush")(Error::Network)
            })?;
        let response = bounded(
            15,
            reqwless::response::Response::read(&mut tls, Method::GET, &mut buffers.headers),
        )
        .await
        .map_err(at("response"))?
        .map_err(|e| {
            log::warn!("network: response {e:?}");
            transport_fault("response", &last_tls);
            Error::Protocol
        })?;
        let status = response.status.0;
        log::info!("network: {purpose:?} {} {status}", target.host);
        let facts =
            ResponseHeaders::parse(response.headers()).map_err(|_| protocol("response headers"))?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            url = redirects.follow(&facts.location).map_err(policy(
                "redirect",
                purpose,
                &facts.location,
            ))?;
            continue;
        }
        if matches!(status, 429 | 503) {
            return Err(Error::Retry(facts.retry_after.unwrap_or(30)));
        }
        if status == 304 && purpose == Purpose::Feed {
            if !redirects.accepts_not_modified(!etag.is_empty() || !modified.is_empty()) {
                return Err(protocol("not modified"));
            }
            domain(Command::SyncHeaders {
                status,
                etag: facts.etag,
                modified: facts.modified,
            })
            .await?;
            return Ok(());
        }
        if status != 200 && !(status == 206 && from > 0) {
            return Err(protocol("status"));
        }
        if facts.length.is_none() && !facts.chunked {
            return Err(protocol("unframed body"));
        }
        match purpose {
            Purpose::Feed => {
                domain(Command::SyncHeaders {
                    status,
                    etag: facts.etag,
                    modified: facts.modified,
                })
                .await?;
            }
            Purpose::Audio => {
                domain(Command::DownloadHeaders {
                    status,
                    length: facts.length,
                    range: facts.range,
                    etag: facts.etag,
                    modified: facts.modified,
                })
                .await?;
            }
            // The body is kept in PSRAM, not handed to storage (t-265); a
            // search answer too, in the same buffer (t-343).
            Purpose::Cover | Purpose::Search => buffers.cover.clear(),
        }
        let mut body = Body {
            reader: response.body().reader(),
            purpose,
            absolute: Instant::now()
                + Duration::from_secs(if purpose == Purpose::Audio { 3600 } else { 300 }),
            total: 0,
            started: Instant::now(),
            timing: &Timing::default(),
            last_tls: &last_tls,
        };
        let mut sink = Store {
            purpose,
            timing: body.timing,
            cover: &mut buffers.cover,
        };
        // Audio stores chunk N on core1 while chunk N+1 is read and
        // decrypted here (t-160); a feed chunk is consumed in parts, so it
        // is stored before the next read.
        theo_podcasts::body::pump(
            &mut body,
            &mut sink,
            &mut buffers.chunk,
            &mut buffers.back,
            purpose == Purpose::Audio,
            || async {
                if !STOP.load(Ordering::Acquire) {
                    STOP_WAKE.wait().await;
                }
            },
            crate::device::storage::handed_off,
        )
        .await?;
        let complete = match &body.reader {
            BodyReader::Empty => true,
            BodyReader::FixedLength(reader) => reader.remaining == 0,
            BodyReader::Chunked(reader) => reader.is_done(),
            BodyReader::ToEnd(_) => false,
        };
        return if complete {
            log::info!(
                "network: {purpose:?} body complete, {} B in {} s",
                body.total,
                body.started.elapsed().as_secs()
            );
            Ok(())
        } else {
            log::warn!(
                "network: {purpose:?} body ended early after {} B",
                body.total
            );
            Err(Error::Protocol)
        };
    }
}
/// Time spent waiting for the network and for storage, per MiB.
#[derive(Default)]
struct Timing {
    read_us: Cell<u64>,
    store_us: Cell<u64>,
    reads: Cell<u32>,
    last_store: Cell<u64>,
    slowest: Cell<u64>,
    /// End of the previous MiB: wall time shows how much the two overlap.
    mark: Cell<Option<Instant>>,
}
/// A response body, read in bounded steps under the transfer's deadline.
struct Body<'t, B> {
    reader: BodyReader<B>,
    purpose: Purpose,
    absolute: Instant,
    total: usize,
    started: Instant,
    timing: &'t Timing,
    /// The TLS error behind a failed read (t-207).
    last_tls: &'t Cell<Option<TlsError>>,
}
impl<B: Read> theo_podcasts::body::BodyRead for Body<'_, B> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        let purpose = self.purpose;
        if Instant::now() >= self.absolute {
            log::warn!("network: {purpose:?} transfer over its absolute deadline");
            return Err(Error::Network);
        }
        // reqwless0.14's fixed reader does not clamp the caller's slice
        // to remaining bytes, so enforce that limit before every read.
        let limit = match &self.reader {
            BodyReader::FixedLength(reader) => reader.remaining.min(buf.len()),
            _ => buf.len(),
        };
        let t = self.timing;
        let read = Instant::now();
        let read_step = with_timeout(BODY_STALL, self.reader.read(&mut buf[..limit]));
        let step = match select(read_step, super::job::aborted()).await {
            Either::First(step) => step,
            Either::Second(()) => {
                // A radio action cut the job; the partial resumes (ADR-0029).
                log::info!("network: body cut after {} B for the radio", self.total);
                return Err(Error::Network);
            }
        };
        let n = step
            .map_err(|_| {
                log::warn!(
                    "network: body stalled after {} B in {} s, last store {} ms, slowest {} ms, at {} ms, internal heap free {} B",
                    self.total,
                    self.started.elapsed().as_secs(),
                    t.last_store.get(),
                    t.slowest.get(),
                    Instant::now().as_millis(),
                    internal_free(),
                );
                Error::Network
            })?
            .map_err(|e| {
                log::warn!("network: body {e:?}");
                transport_fault("body", self.last_tls);
                Error::Network
            })?;
        t.read_us.set(t.read_us.get() + read.elapsed().as_micros());
        t.reads.set(t.reads.get() + 1);
        let total = self.total + n;
        if total >> 20 != self.total >> 20 {
            let mark = t.mark.replace(Some(Instant::now())).unwrap_or(self.started);
            log::debug!(
                "network: {} MiB in {} s, last MiB: wall {} ms, read {} ms, store {} ms, {} reads, slowest store {} ms, internal heap free {} B",
                total >> 20,
                self.started.elapsed().as_secs(),
                mark.elapsed().as_millis(),
                t.read_us.take() / 1000,
                t.store_us.take() / 1000,
                t.reads.take(),
                t.slowest.get(),
                internal_free(),
            );
        }
        self.total = total;
        Ok(n)
    }
}
/// Hands body bytes to the storage owner, one chunk request at a time.
struct Store<'t> {
    purpose: Purpose,
    timing: &'t Timing,
    /// Where a cover body accumulates, up to [`COVER_MAX_JPEG`], or a
    /// search answer, up to [`SEARCH_MAX_BODY`].
    cover: &'t mut Vec<u8, &'static esp_alloc::ExternalMemory>,
}
impl theo_podcasts::body::ChunkSink for Store<'_> {
    async fn store(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let (purpose, n) = (self.purpose, bytes.len());
        let limit = match purpose {
            Purpose::Cover => Some((COVER_MAX_JPEG, "cover over its size limit", "cover buffer")),
            Purpose::Search => Some((
                SEARCH_MAX_BODY,
                "search over its size limit",
                "search buffer",
            )),
            Purpose::Feed | Purpose::Audio => None,
        };
        if let Some((limit, over, buffer)) = limit {
            if self.cover.len().saturating_add(n) > limit {
                return Err(protocol(over));
            }
            self.cover.try_reserve(n).map_err(|_| protocol(buffer))?;
            self.cover.extend_from_slice(bytes);
            return Ok(());
        }
        let store = Instant::now();
        let mut at = 0;
        let mut pending = 0;
        // One commit per podcast request (ADR-0022): the owner consumes
        // a feed chunk in parts and makes space in steps, so resend
        // what it did not take. Each request is bounded by the
        // storage owner's IO budget; `pump` races them against STOP.
        while at < n {
            let (piece, command) = match purpose {
                Purpose::Feed => {
                    let piece = n.min(at + FEED_CHUNK) - at;
                    let chunk = FeedChunk::from_slice(&bytes[at..at + piece])
                        .map_err(|_| protocol("feed chunk"))?;
                    (piece, Command::SyncChunk(chunk))
                }
                Purpose::Audio => {
                    // A whole record in one request: core1 then waits for
                    // core0, busy decrypting the next record, once per
                    // record rather than once per 4 KB (t-162).
                    let piece = n.min(at + AUDIO_CHUNK) - at;
                    let chunk = audio_chunk(&bytes[at..at + piece], &esp_alloc::ExternalMemory)
                        .ok_or(Error::Network)?;
                    (piece, Command::DownloadChunk(chunk))
                }
                // Kept in `cover` above, before any storage request.
                Purpose::Cover | Purpose::Search => return Err(protocol("body purpose")),
            };
            match (purpose, request(command).await?) {
                (Purpose::Feed, Reply::Consumed(used)) if used > 0 && used <= piece => {
                    at += used;
                }
                (Purpose::Audio, Reply::Done) => {
                    at += piece;
                    pending = 0;
                }
                // Resend the same piece, but not forever (t-150).
                (Purpose::Audio, Reply::Pending) if pending < worker::MAX_PENDING_STEPS => {
                    pending += 1;
                }
                (Purpose::Audio, Reply::Pending) => {
                    log::warn!(
                        "network: audio chunk still pending after {} steps",
                        worker::MAX_PENDING_STEPS
                    );
                    return Err(Error::Protocol);
                }
                (Purpose::Audio, Reply::Downloaded(DownloadOutcome::WaitingForSpace)) => {
                    return Err(Error::Waiting);
                }
                (_, reply) => {
                    // `request` already turned Rejected/Offline into errors.
                    match reply {
                        Reply::Consumed(used) => {
                            log::warn!("network: {purpose:?} chunk: bad consumed count {used}");
                        }
                        reply => log::warn!(
                            "network: {purpose:?} chunk: unexpected reply {}",
                            reply.name()
                        ),
                    }
                    return Err(Error::Protocol);
                }
            }
        }
        let t = self.timing;
        let elapsed = store.elapsed();
        t.store_us.set(t.store_us.get() + elapsed.as_micros());
        t.last_store.set(elapsed.as_millis());
        t.slowest.set(t.slowest.get().max(elapsed.as_millis()));
        Ok(())
    }
}
pub(super) fn heapless_url(url: &str) -> Result<heapless::String<MAX_URL_BYTES>, Error> {
    url.try_into().map_err(|_| protocol("url length"))
}
