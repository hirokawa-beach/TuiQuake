use std::{
    io::{self, Cursor, Write},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use rodio::{Decoder, OutputStreamBuilder, Sink};

use crate::{data::Bulletin, settings::ForecastMinimum};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cue {
    Forecast,
    Warning,
}

impl Cue {
    fn audio(self) -> &'static [u8] {
        match self {
            Self::Forecast => include_bytes!("../data/sounds/eew_forecast.ogg"),
            Self::Warning => include_bytes!("../data/sounds/eew_warning3.ogg"),
        }
    }
}

#[derive(Default)]
pub struct DemoCues {
    forecast_announced: bool,
}

impl DemoCues {
    pub fn next(
        &mut self,
        previous: Option<&Bulletin>,
        current: &Bulletin,
        minimum: ForecastMinimum,
    ) -> Option<Cue> {
        let first = previous.is_none_or(|report| !report.eew || report.eew_cancelled);
        if first {
            self.forecast_announced = false;
        }
        if !current.eew || current.eew_cancelled {
            return None;
        }
        if current.has_eew_warning() {
            self.forecast_announced = true;
            return (first || previous.is_some_and(|report| !report.has_eew_warning()))
                .then_some(Cue::Warning);
        }
        if !self.forecast_announced && minimum.matches(current) {
            self.forecast_announced = true;
            return Some(Cue::Forecast);
        }
        None
    }
}

#[derive(Default)]
pub struct Player {
    send: Option<Sender<(Cue, bool)>>,
}

impl Player {
    pub fn play(&mut self, cue: Cue) {
        self.request(cue, false);
    }

    pub fn preview(&mut self, cue: Cue) {
        self.request(cue, true);
    }

    fn request(&mut self, cue: Cue, preview: bool) {
        if self.send.is_none() {
            let (send, receive) = mpsc::channel();
            let worker = thread::Builder::new()
                .name("eew-sound".into())
                .spawn(move || play_requested(receive));
            if worker.is_ok() {
                self.send = Some(send);
            }
        }
        if self
            .send
            .as_ref()
            .is_none_or(|send| send.send((cue, preview)).is_err())
        {
            self.send = None;
            terminal_bell();
        }
    }
}

fn play_requested(receive: Receiver<(Cue, bool)>) {
    let mut stream = None;
    let mut playing: Option<(Cue, Sink)> = None;
    while let Ok((cue, preview)) = receive.recv() {
        if !preview
            && playing.as_ref().is_some_and(|(previous, sink)| {
                *previous == Cue::Warning && cue == Cue::Forecast && !sink.empty()
            })
        {
            continue;
        }
        let Ok(source) = Decoder::new_vorbis(Cursor::new(cue.audio())) else {
            terminal_bell();
            continue;
        };
        if stream.is_none() {
            stream = OutputStreamBuilder::open_default_stream().ok();
            if let Some(stream) = &mut stream {
                stream.log_on_drop(false);
            }
        }
        let Some(stream) = &stream else {
            terminal_bell();
            continue;
        };
        drop(playing.take());
        let sink = Sink::connect_new(stream.mixer());
        sink.append(source);
        playing = Some((cue, sink));
    }
}

fn terminal_bell() {
    let mut output = io::stdout().lock();
    let _ = output.write_all(b"\x07").and_then(|()| output.flush());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_embedded_cues_decode_to_distinct_audio() {
        let samples = |cue: Cue| {
            Decoder::new_vorbis(Cursor::new(cue.audio()))
                .unwrap()
                .collect::<Vec<_>>()
        };
        let forecast = samples(Cue::Forecast);
        let warning = samples(Cue::Warning);
        assert!(forecast.iter().any(|sample| sample.abs() > 0.01));
        assert!(warning.iter().any(|sample| sample.abs() > 0.01));
        assert_ne!(forecast, warning);
    }
}
