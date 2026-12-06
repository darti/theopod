//! Storage faults name their cause (t-246).
use super::*;
use crate::{
    catalogue::{self, EpisodeMetadata, MAX_RECORD_BYTES, SubscriptionId},
    media::{MediaFault, MediaStore},
    media_test_support::Disk,
    test_support::{Image, audio_chunk},
    unit_media::{UnitError, UnitMedia},
    units::UNIT_SECTORS,
};
use allocator_api2::alloc::Global;
use futures::executor::block_on;
use theo_storage::sector::SectorError;

type Owner = Runtime<UnitMedia<Disk, Global>>;

/// A runtime over unit media with one queued 4-byte episode, and its job.
fn owner(image: &Image) -> (Owner, DownloadJob) {
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = cat
        .upsert(
            SubscriptionId(1),
            EpisodeMetadata {
                guid: Some("one"),
                title: "one",
                enclosure: "https://cdn.example/audio",
                description: None,
                published: Some(1),
                enclosure_bytes: Some(4),
                duration_seconds: None,
            },
            &mut scratch,
        )
        .unwrap()
        .id;
    let job = DownloadJob::from_episode(cat.get(id, &mut scratch).unwrap().unwrap()).unwrap();
    let units = 64;
    let media = UnitMedia::open_in(
        &mut cat,
        Disk::counting(units * UNIT_SECTORS),
        units,
        Global,
    )
    .unwrap();
    (Runtime::new(cat, media), job)
}

/// Repeat `DownloadStart` until it is ready or fails.
async fn start(owner: &mut Owner, job: &DownloadJob, scratch: &mut [u8]) -> Result<Reply, Error> {
    for _ in 0..16 {
        match owner
            .handle(Command::DownloadStart(job.clone()), scratch)
            .await
        {
            Ok(Reply::Pending) => (),
            other => return other,
        }
    }
    panic!("DownloadStart never left Pending");
}

#[test]
fn download_start_catalogue_write_failure_names_the_catalogue_fault() {
    // Regression (t-246): a failed catalogue commit reached the log only as
    // `Some(Io)`; the runtime error now carries the catalogue error.
    block_on(async {
        let image = Image::new();
        let (mut owner, job) = owner(&image);
        let mut scratch = [0; MAX_RECORD_BYTES];
        // `image.disk` backs the catalogue only; the media has its own disk.
        image.disk.state().fail_writes = true;
        assert_eq!(
            start(&mut owner, &job, &mut scratch).await.err(),
            Some(Error::Storage(Fault::Catalogue(catalogue::Error::Storage)))
        );
    });
}

#[test]
fn download_end_tail_write_failure_names_the_media_device_fault() {
    // Regression (t-246): a failed media sector write is reported as a media
    // device fault, not a bare storage error.
    block_on(async {
        let image = Image::new();
        let (mut owner, job) = owner(&image);
        let mut scratch = [0; MAX_RECORD_BYTES];
        assert!(matches!(
            start(&mut owner, &job, &mut scratch).await,
            Ok(Reply::Ready)
        ));
        owner
            .handle(
                Command::DownloadHeaders {
                    status: 200,
                    length: Some(4),
                    range: None,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        assert!(matches!(
            owner
                .handle(Command::DownloadChunk(audio_chunk(&[7; 4])), &mut scratch)
                .await,
            Ok(Reply::Done)
        ));
        // The 4 bytes wait in the tail sector: publishing writes it.
        let device = owner.media.device_mut();
        device.fail_at = Some(device.writes);
        assert_eq!(
            owner
                .handle(Command::DownloadEnd(true), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Media(MediaFault::Device)))
        );
    });
}

#[test]
fn handle_after_a_storage_fault_reports_the_runtime_disabled() {
    // Regression (t-246): later requests say the runtime is already disabled,
    // so the log shows which failure came first.
    block_on(async {
        let image = Image::new();
        let (mut owner, job) = owner(&image);
        let mut scratch = [0; MAX_RECORD_BYTES];
        image.disk.state().fail_writes = true;
        assert!(matches!(
            start(&mut owner, &job, &mut scratch).await,
            Err(Error::Storage(Fault::Catalogue(_)))
        ));
        assert_eq!(
            owner
                .handle(Command::NextJob(None), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Disabled))
        );
    });
}

#[test]
fn unit_media_fault_classifies_every_unit_error() {
    // Regression (t-246): each fatal unit error keeps its own cause in the
    // log; the non-fatal ones never reach it and read as `Other`.
    let fault = <UnitMedia<Disk, Global> as MediaStore>::fault;
    let cases = [
        (
            UnitError::Catalogue(catalogue::Error::Storage),
            MediaFault::Catalogue(catalogue::Error::Storage),
        ),
        (UnitError::Device(SectorError::Io), MediaFault::Device),
        (UnitError::Alloc, MediaFault::Alloc),
        (UnitError::Disabled, MediaFault::Disabled),
        (UnitError::Full, MediaFault::Other),
        (UnitError::Invalid, MediaFault::Other),
        (UnitError::Exists, MediaFault::Other),
    ];
    for (error, expected) in cases {
        assert_eq!(fault(&error), expected, "{error:?}");
    }
}
