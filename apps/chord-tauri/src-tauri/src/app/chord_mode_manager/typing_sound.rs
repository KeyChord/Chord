use anyhow::Result;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, Source};
use std::io::Cursor;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

const CLIPS: [&[u8]; 6] = [
    include_bytes!("../../../assets/typing-sounds/uhk-soft-1.wav"),
    include_bytes!("../../../assets/typing-sounds/uhk-soft-2.wav"),
    include_bytes!("../../../assets/typing-sounds/uhk-soft-3.wav"),
    include_bytes!("../../../assets/typing-sounds/uhk-soft-4.wav"),
    include_bytes!("../../../assets/typing-sounds/uhk-soft-5.wav"),
    include_bytes!("../../../assets/typing-sounds/uhk-soft-6.wav"),
];
const MAX_CLICK_DELAY: Duration = Duration::from_millis(350);
const AUDIO_IDLE_TIMEOUT: Duration = Duration::from_secs(5);

enum SoundRequest {
    Prepare,
    Click,
}

#[derive(Default)]
pub(super) struct TypingSound(OnceLock<Option<SyncSender<(SoundRequest, Instant)>>>);

impl TypingSound {
    pub(super) fn prepare(&self) {
        self.send(SoundRequest::Prepare);
    }

    pub(super) fn play(&self) {
        self.send(SoundRequest::Click);
    }

    fn send(&self, request: SoundRequest) {
        let queued_at = Instant::now();
        let player = self.0.get_or_init(|| {
            let (sender, receiver) = sync_channel(2);
            match thread::Builder::new()
                .name("chord-typing-sound".into())
                .spawn(move || {
                    if let Err(error) = play_clicks(receiver) {
                        log::warn!("Typing sounds stopped: {error:#}");
                    }
                }) {
                Ok(_) => Some(sender),
                Err(error) => {
                    log::warn!("Could not start typing sounds: {error}");
                    None
                }
            }
        });
        if let Some(sender) = player {
            // Input always proceeds, even if audio output is busy or unavailable.
            let _ = sender.try_send((request, queued_at));
        }
    }
}

fn decode_clip(bytes: &'static [u8]) -> Result<SamplesBuffer> {
    let clip = Decoder::new_wav(Cursor::new(bytes))?;
    Ok(SamplesBuffer::new(
        clip.channels(),
        clip.sample_rate(),
        clip.amplify(0.35).collect::<Vec<_>>(),
    ))
}

fn play_clicks(receiver: Receiver<(SoundRequest, Instant)>) -> Result<()> {
    let clips = CLIPS
        .into_iter()
        .map(decode_clip)
        .collect::<Result<Vec<_>>>()?;
    let mut index = fastrand::usize(0..clips.len());
    while let Ok((mut request, mut queued_at)) = receiver.recv() {
        if queued_at.elapsed() > MAX_CLICK_DELAY {
            continue;
        }
        let mut sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => sink,
            Err(error) => {
                log::debug!("Typing sound output is unavailable: {error:#}");
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        sink.log_on_drop(false);
        loop {
            if matches!(request, SoundRequest::Click) && queued_at.elapsed() <= MAX_CLICK_DELAY {
                sink.mixer().add(clips[index].clone());
                index = (index + fastrand::usize(1..clips.len())) % clips.len();
            }
            // Release the device when idle so the next chord can use a new output.
            let Ok(next) = receiver.recv_timeout(AUDIO_IDLE_TIMEOUT) else {
                break;
            };
            (request, queued_at) = next;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_clicks_decode_as_short_quiet_samples() {
        for bytes in CLIPS {
            let clip = decode_clip(bytes).unwrap();
            assert_eq!(clip.total_duration(), Some(Duration::from_millis(190)));
            let peak = clip.map(f32::abs).fold(0.0, f32::max);
            assert!(peak > 0.01 && peak <= 0.35, "unexpected click peak: {peak}");
        }
    }
}
