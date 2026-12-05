//! The audio download IO: owner commands and transfers for `download_one`.
use super::{
    domain,
    transfer::{Buffers, transfer},
};
use theo_podcasts::{
    network_policy::{self, Purpose},
    runtime::{Command, Reply},
    worker::{self, Error},
};
pub(super) struct AudioIo<'a, 's> {
    pub(super) stack: embassy_net::Stack<'s>,
    pub(super) buffers: &'a mut Buffers,
    /// The episode whose `DownloadStart` got `Ready`, for the outcome log.
    pub(super) job: Option<theo_podcasts::catalogue::EpisodeId>,
}
/// The download command kinds whose replies `AudioIo` logs.
#[derive(Clone, Copy)]
enum Step {
    Next,
    Start(theo_podcasts::catalogue::EpisodeId),
    End,
    Other,
}
impl worker::DownloadIo for AudioIo<'_, '_> {
    async fn command(&mut self, command: Command) -> Result<Reply, Error> {
        let name = command.name();
        let step = match &command {
            Command::NextJob(_) => Step::Next,
            Command::DownloadStart(job) => Step::Start(job.id),
            Command::DownloadEnd(_) => Step::End,
            _ => Step::Other,
        };
        let reply = domain(command).await?;
        match (step, &reply) {
            (Step::Next, Reply::Job { .. })
            | (Step::Start(_), Reply::Pending)
            | (Step::Other, _) => (),
            (Step::Start(id), Reply::Ready) => self.job = Some(id),
            // `download_one` skips the episode on any other start reply.
            (Step::Start(id), Reply::Downloaded(outcome)) => {
                log::info!("podcasts: episode {id:?} not started: {outcome:?}");
            }
            (Step::End, Reply::Downloaded(outcome)) => match self.job.take() {
                Some(id) => log::info!("podcasts: episode {id:?} download {outcome:?}"),
                None => log::info!("podcasts: download {outcome:?}"),
            },
            (Step::Start(_) | Step::Next | Step::End, reply) => {
                log::warn!("network: {name} got {}", reply.name());
            }
        }
        Ok(reply)
    }
    fn refused(
        &mut self,
        id: theo_podcasts::catalogue::EpisodeId,
        url: &str,
        reason: network_policy::Error,
    ) {
        log::warn!(
            "podcasts: episode {id:?} skipped: URL of {} refused by policy ({reason:?})",
            network_policy::log_host(url)
        );
    }
    async fn transfer(&mut self, url: &str) -> Result<(), Error> {
        transfer(self.stack, url, Purpose::Audio, self.buffers).await
    }
}
