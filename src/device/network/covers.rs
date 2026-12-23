//! Show covers, fetched before and after each sync (t-265, t-487,
//! ADR-0045).
//!
//! A failed cover is logged and never fails the sync. A per-cover error
//! (status, policy, size, decode, storage) moves on to the next show; a
//! transport error ends the pass, since every other show would wait out the
//! same dead network. Only STOP ends the pass with an error.
use super::{
    domain,
    transfer::{Buffers, transfer},
};
use allocator_api2::vec::Vec;
use heapless::String;
use theo_podcasts::{
    catalogue::SubscriptionId,
    cover::{self, COVER_CHUNK, COVER_MAX_JPEG, COVER_URL_BYTES},
    network_policy::Purpose,
    runtime::{Command, Reply, audio_chunk},
    worker::Error,
};

/// `NextCover` calls one pass may make. Each one fetches a cover or scans
/// subscriptions, so a storage fault cannot keep the pass going.
const MAX_COVER_STEPS: usize = 64;

/// Fetches, decodes and stores every cover the catalogue asks for. Outside
/// any catalogue batch: `NextCover` is refused inside one. `Err` only for
/// [`Error::Stopped`]; a transport error ends the pass early with `Ok`.
pub(super) async fn fetch_covers(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
) -> Result<(), Error> {
    let result = pass(stack, buffers).await;
    // The 64 KiB body buffer is held only for the pass.
    buffers.cover = Vec::new_in(&esp_alloc::ExternalMemory);
    result
}

async fn pass(stack: embassy_net::Stack<'_>, buffers: &mut Buffers) -> Result<(), Error> {
    let mut resume = None;
    for _ in 0..MAX_COVER_STEPS {
        let scan = match domain(Command::NextCover(resume)).await {
            Ok(Reply::Cover(scan)) => scan,
            Err(Error::Stopped) => return Err(Error::Stopped),
            Ok(reply) => {
                log::warn!("cover: next cover got {}", reply.name());
                return Ok(());
            }
            Err(error) => {
                log::warn!("cover: next cover {error:?}");
                return Ok(());
            }
        };
        if let Some((show, url)) = scan.job {
            match fetch_one(stack, buffers, show, url).await {
                Ok(()) => log::info!("cover {show:?}: stored"),
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(error) if cover::cover_error_ends_pass(error) => {
                    log::warn!("cover {show:?}: {error:?}, pass ended");
                    return Ok(());
                }
                Err(error) => log::warn!("cover {show:?}: {error:?}"),
            }
        }
        resume = scan.resume;
        if resume.is_none() {
            return Ok(());
        }
    }
    log::warn!("cover: pass stopped after {MAX_COVER_STEPS} steps");
    Ok(())
}

/// One show: fetch its JPEG, decode it, then store it as `CoverStart`, the
/// chunks and the `CoverEnd` commit marker, in that order.
async fn fetch_one(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
    show: SubscriptionId,
    url: String<COVER_URL_BYTES>,
) -> Result<(), Error> {
    let Some(fetch) = cover::fetch_url(&url) else {
        log::warn!("cover {show:?}: not an https URL");
        return Err(Error::Protocol);
    };
    if buffers.cover.capacity() < COVER_MAX_JPEG {
        buffers
            .cover
            .try_reserve_exact(COVER_MAX_JPEG)
            .map_err(|_| Error::Network)?;
    }
    // A status alone does not say which URL the server refused (t-487).
    transfer(stack, &fetch, Purpose::Cover, buffers)
        .await
        .inspect_err(|error| {
            if *error != Error::Stopped {
                log::warn!("cover {show:?}: {error:?} from {fetch}");
            }
        })?;
    let pixels = cover::decode(&buffers.cover, &esp_alloc::ExternalMemory).map_err(|error| {
        log::warn!("cover {show:?}: decode {error:?}");
        Error::Protocol
    })?;
    let mut chunks = pixels.0.chunks(COVER_CHUNK).enumerate();
    let mut url = Some(url);
    // `CoverStart`, every chunk, then the `CoverEnd` commit marker. One
    // await site: each one holds a 2 KB `Reply` in the network task's frame.
    let mut command = Some(Command::CoverStart(show));
    while let Some(next) = command {
        match domain(next).await? {
            Reply::Done => (),
            reply => {
                log::warn!("cover {show:?}: store got {}", reply.name());
                return Err(Error::Protocol);
            }
        }
        command = match chunks.next() {
            Some((index, bytes)) => Some(Command::CoverChunk {
                show,
                index: u8::try_from(index).map_err(|_| Error::Protocol)?,
                bytes: audio_chunk(bytes, &esp_alloc::ExternalMemory).ok_or(Error::Network)?,
            }),
            None => url.take().map(|url| Command::CoverEnd { show, url }),
        };
    }
    Ok(())
}
