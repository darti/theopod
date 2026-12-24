//! Local command/status hooks over USB serial, and the podcast tasks.
use crate::device::{network, rtc, storage};
use embassy_executor::Spawner;
use embassy_time::Timer;
use esp_hal::{
    peripherals::{USB_DEVICE, WIFI},
    usb::usb_serial_jtag::UsbSerialJtag,
};
use theo_podcasts::{
    catalogue::SubscriptionId,
    runtime::{Command, Reply},
    setup::{SetupCommand, SetupInput},
};
use theo_wifi::Request;
pub fn spawn(spawner: Spawner, wifi: WIFI<'static>, usb: USB_DEVICE<'static>) {
    network::start(spawner, wifi);
    spawner.spawn(setup(usb).expect("USB setup once"));
    #[cfg(not(feature = "audio-bench"))]
    crate::device::library::spawn(spawner);
}
pub async fn follow(feed: heapless::String<256>) -> Result<(), ()> {
    let started = embassy_time::Instant::now();
    let reply = storage::command(Command::Follow(feed)).await;
    match &reply {
        Ok(Reply::Followed(_)) => (),
        Ok(other) => log::warn!(
            "podcasts: FOLLOW answered {} after {} ms",
            other.name(),
            started.elapsed().as_millis()
        ),
        Err(()) => log::warn!(
            "podcasts: FOLLOW storage request failed after {} ms",
            started.elapsed().as_millis()
        ),
    }
    let Reply::Followed(show) = reply? else {
        return Err(());
    };
    // The new show first and alone: the others keep their schedule (t-480).
    network::sync_show(show);
    Ok(())
}
/// Stops following `show`; the library task then forgets its episodes in
/// background steps (ADR-0052).
pub async fn unfollow(show: SubscriptionId) -> Result<(), ()> {
    match storage::command(Command::Unfollow(show)).await {
        Ok(Reply::Done) => {
            log::info!("podcasts: show {} unfollowed", show.0);
            // The bench has no library task: the next normal boot purges.
            #[cfg(not(feature = "audio-bench"))]
            crate::device::library::purge();
            Ok(())
        }
        Ok(other) => {
            log::warn!("podcasts: UNFOLLOW {} answered {}", show.0, other.name());
            Err(())
        }
        Err(()) => {
            log::warn!("podcasts: UNFOLLOW {} storage request failed", show.0);
            Err(())
        }
    }
}
/// Erases every episode imported so far: their audio is deleted and they
/// are marked read in background steps of the library task (ADR-0053).
pub async fn erase_all() -> Result<(), ()> {
    match storage::command(Command::EraseAll).await {
        Ok(Reply::Done) => {
            log::info!("podcasts: erase of every episode requested");
            // The bench has no library task: the next normal boot erases.
            #[cfg(not(feature = "audio-bench"))]
            crate::device::library::erase();
            Ok(())
        }
        Ok(other) => {
            log::warn!("podcasts: ERASE answered {}", other.name());
            Err(())
        }
        Err(()) => {
            log::warn!("podcasts: ERASE storage request failed");
            Err(())
        }
    }
}
/// Bench `SEARCH <query>`: sends it like the screen, then logs the rows of
/// its answer (t-343). Polled every 250 ms for 30 s, like the screen.
async fn search(query: &str) -> Result<(), ()> {
    let ticket = network::search::request(query).ok_or(())?;
    for _ in 0..120 {
        Timer::after_millis(250).await;
        let Some(answer) = network::search::answer().filter(|a| a.ticket == ticket) else {
            continue;
        };
        match &answer.outcome {
            Ok(hits) => {
                log::info!("podcasts: SEARCH {query}: {} show(s)", hits.len());
                for hit in hits {
                    log::info!(
                        "podcasts:   {} — {}{}",
                        hit.title,
                        hit.feed,
                        if hit.followed { " (followed)" } else { "" }
                    );
                }
                return Ok(());
            }
            Err(phase) => {
                log::warn!("podcasts: SEARCH {query}: {phase:?}");
                return Err(());
            }
        }
    }
    log::warn!("podcasts: SEARCH {query}: no answer in 30 s");
    Err(())
}
#[embassy_executor::task]
async fn setup(usb: USB_DEVICE<'static>) {
    // Receive only. Serial log transmission stays with the existing logger.
    let (mut rx, _tx) = UsbSerialJtag::new(usb).split();
    let mut input = SetupInput::default();
    loop {
        // Bound input processing even if the host floods the USB FIFO.
        for _ in 0..64 {
            let Ok(byte) = rx.read_byte() else {
                break;
            };
            if let Some(command) = input.push(byte) {
                let result = match command {
                    Ok(SetupCommand::Time(unix)) => {
                        rtc::set(unix);
                        Ok(())
                    }
                    Ok(SetupCommand::Follow(feed)) => follow(feed).await,
                    Ok(SetupCommand::Unfollow(show)) => unfollow(show).await,
                    Ok(SetupCommand::Erase) => erase_all().await,
                    Ok(SetupCommand::Read(id)) => network::mark_read(id).await,
                    Ok(SetupCommand::Download(id)) => network::want(id).await,
                    Ok(SetupCommand::Sync) => {
                        network::sync();
                        Ok(())
                    }
                    Ok(SetupCommand::Retry) => {
                        network::retry();
                        Ok(())
                    }
                    Ok(SetupCommand::Status) => {
                        log::info!("podcasts: {}", network::status());
                        Ok(())
                    }
                    #[cfg(not(feature = "audio-bench"))]
                    Ok(SetupCommand::Play(id)) => {
                        // Like the UI's `start`: Lire's wait ends (t-483).
                        crate::device::library::cancel_pending();
                        crate::device::player::request(crate::device::player::Request::Play(id));
                        Ok(())
                    }
                    #[cfg(not(feature = "audio-bench"))]
                    Ok(SetupCommand::Stop) => {
                        crate::device::player::request(crate::device::player::Request::Stop);
                        Ok(())
                    }
                    #[cfg(not(feature = "audio-bench"))]
                    Ok(SetupCommand::Volume(percent)) => {
                        crate::device::set_volume(percent);
                        log::info!("podcasts: volume {percent} %");
                        Ok(())
                    }
                    // The bench owns the speaker (t-164).
                    #[cfg(feature = "audio-bench")]
                    Ok(SetupCommand::Play(_) | SetupCommand::Stop | SetupCommand::Volume(_)) => {
                        Err(())
                    }
                    // Refused: joining would not switch it back on (t-493).
                    Ok(SetupCommand::Wifi { .. }) if !crate::device::settings::wifi_on() => {
                        log::warn!("podcasts: Wi-Fi is off");
                        Err(())
                    }
                    // Joins like the Wi-Fi screen, stored on success (t-342).
                    // The network task logs the request, password redacted.
                    Ok(SetupCommand::Wifi { ssid, passphrase }) => {
                        let request = Request::Connect {
                            ssid,
                            passphrase: Some(passphrase),
                        };
                        network::wifi::request(request).map(|_| ()).ok_or(())
                    }
                    Ok(SetupCommand::Search(query)) => search(&query).await,
                    Err(_) => Err(()),
                };
                if result.is_err() {
                    log::warn!("podcast setup command rejected");
                }
            }
        }
        Timer::after_millis(20).await;
    }
}
