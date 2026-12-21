//! Local USB setup grammar; never used for remotely supplied input.
use crate::{
    catalogue::{EpisodeId, SubscriptionId},
    radio_france::FeedUrl,
    search::{self, MAX_QUERY_BYTES},
};
use theo_wifi::{Passphrase, Ssid};
use zeroize::Zeroize;
// Keep local setup parsing allocation-free and explicitly bounded.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum SetupCommand {
    Time(u32),
    Follow(heapless::String<256>),
    /// `UNFOLLOW <show id>`: stop following, then forget its episodes
    /// (ADR-0052).
    Unfollow(SubscriptionId),
    /// `ERASE`: delete every downloaded episode and mark every episode
    /// read; later ones download as usual (ADR-0053).
    Erase,
    Read(EpisodeId),
    /// `DOWNLOAD <id>`: download the episode next (t-463).
    Download(EpisodeId),
    /// `PLAY` (the first downloaded episode) or `PLAY <id>`.
    Play(Option<EpisodeId>),
    Stop,
    /// `VOL <0-100>`: playback volume in percent, 0.5 dB per step up to
    /// 0 dB at 100 (t-204).
    Volume(u8),
    Sync,
    Retry,
    Status,
    /// `WIFI <ssid> <passphrase>`: remember and join a network (t-342).
    ///
    /// Split at the last space, so an SSID may hold spaces; a passphrase
    /// with spaces goes through the screen. Open networks are not settable.
    Wifi {
        ssid: Ssid,
        passphrase: Passphrase,
    },
    /// `SEARCH <query>`: search shows on the feed host, log the rows
    /// (t-343). The query is trimmed, 1 to 64 bytes.
    Search(heapless::String<MAX_QUERY_BYTES>),
}
#[derive(Debug)]
pub struct InvalidSetup;
pub fn parse(line: &str) -> Result<SetupCommand, InvalidSetup> {
    let line = line.trim();
    Ok(if let Some(time) = line.strip_prefix("TIME ") {
        let time = time.parse().map_err(|_| InvalidSetup)?;
        if !(1704067200..=4102444800).contains(&time) {
            return Err(InvalidSetup);
        }
        SetupCommand::Time(time)
    } else if let Some(feed) = line.strip_prefix("FOLLOW ") {
        if FeedUrl::parse(feed).map_err(|_| InvalidSetup)?.page != 0 {
            return Err(InvalidSetup);
        }
        SetupCommand::Follow(feed.try_into().map_err(|_| InvalidSetup)?)
    } else if let Some(id) = line.strip_prefix("UNFOLLOW ") {
        let id = id.parse().map_err(|_| InvalidSetup)?;
        if id == 0 {
            return Err(InvalidSetup);
        }
        SetupCommand::Unfollow(SubscriptionId(id))
    } else if let Some(id) = line.strip_prefix("READ ") {
        let id = id.parse().map_err(|_| InvalidSetup)?;
        if id == 0 {
            return Err(InvalidSetup);
        }
        SetupCommand::Read(EpisodeId(id))
    } else if let Some(id) = line.strip_prefix("DOWNLOAD ") {
        let id = id.parse().map_err(|_| InvalidSetup)?;
        if id == 0 {
            return Err(InvalidSetup);
        }
        SetupCommand::Download(EpisodeId(id))
    } else if let Some(id) = line.strip_prefix("PLAY ") {
        let id = id.parse().map_err(|_| InvalidSetup)?;
        if id == 0 {
            return Err(InvalidSetup);
        }
        SetupCommand::Play(Some(EpisodeId(id)))
    } else if let Some(percent) = line.strip_prefix("VOL ") {
        let percent = percent.parse().map_err(|_| InvalidSetup)?;
        if percent > 100 {
            return Err(InvalidSetup);
        }
        SetupCommand::Volume(percent)
    } else if let Some(rest) = line.strip_prefix("WIFI ") {
        // The error never carries the line: it holds a passphrase.
        let (ssid, passphrase) = rest.rsplit_once(' ').ok_or(InvalidSetup)?;
        SetupCommand::Wifi {
            ssid: Ssid::new(ssid).map_err(|_| InvalidSetup)?,
            passphrase: Passphrase::new(passphrase).map_err(|_| InvalidSetup)?,
        }
    } else if let Some(query) = line.strip_prefix("SEARCH ") {
        let query = query.trim();
        search::query_url(query).map_err(|_| InvalidSetup)?;
        SetupCommand::Search(query.try_into().map_err(|_| InvalidSetup)?)
    } else {
        match line {
            "PLAY" => SetupCommand::Play(None),
            "STOP" => SetupCommand::Stop,
            "SYNC" => SetupCommand::Sync,
            "RETRY" => SetupCommand::Retry,
            "STATUS" => SetupCommand::Status,
            "ERASE" => SetupCommand::Erase,
            _ => return Err(InvalidSetup),
        }
    })
}
#[derive(Default)]
pub struct SetupInput {
    line: heapless::Vec<u8, 512>,
    overflow: bool,
}
impl SetupInput {
    pub fn push(&mut self, byte: u8) -> Option<Result<SetupCommand, InvalidSetup>> {
        if byte == b'\r' {
            return None;
        }
        if byte == b'\n' {
            let result = if self.overflow {
                Err(InvalidSetup)
            } else {
                core::str::from_utf8(&self.line)
                    .map_err(|_| InvalidSetup)
                    .and_then(parse)
            };
            // The line may hold a passphrase: wipe it, whatever the outcome.
            self.line.as_mut_slice().zeroize();
            self.line.clear();
            self.overflow = false;
            Some(result)
        } else {
            if self.line.push(byte).is_err() {
                self.overflow = true;
            }
            None
        }
    }
}
#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
