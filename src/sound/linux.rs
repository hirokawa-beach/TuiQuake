use std::{
    ffi::{CStr, c_int, c_long, c_uint, c_ulong, c_void},
    ptr::{self, NonNull},
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

use rodio::Source;

use super::{Cue, terminal_bell};

type Request = (Cue, bool);
type PcmPointer = *mut c_void;
type PcmOperation = unsafe extern "C" fn(PcmPointer) -> c_int;

const PLAYBACK: c_int = 0; // SND_PCM_STREAM_PLAYBACK
const NONBLOCK: c_int = 1; // SND_PCM_NONBLOCK
const RW_INTERLEAVED: c_int = 3; // SND_PCM_ACCESS_RW_INTERLEAVED
const FLOAT: c_int = if cfg!(target_endian = "little") {
    14
} else {
    15
}; // SND_PCM_FORMAT_FLOAT

pub(super) fn available() -> bool {
    Alsa::load().is_some()
}

pub(super) fn play_requested(receive: Receiver<Request>) {
    let mut alsa = None;
    let mut pending = None;
    while let Some((cue, _)) = pending.take().or_else(|| receive.recv().ok()) {
        if alsa.is_none() {
            alsa = Alsa::load();
        }
        match alsa
            .as_ref()
            .ok_or(())
            .and_then(|alsa| alsa.play(cue, &receive))
        {
            Ok(next) => pending = next,
            Err(()) => terminal_bell(),
        }
    }
}

struct Library(NonNull<c_void>);

impl Library {
    // The caller must supply the ABI and signature of the named libasound function.
    unsafe fn symbol<T: Copy>(&self, name: &CStr) -> Option<T> {
        let address = NonNull::new(unsafe { libc::dlsym(self.0.as_ptr(), name.as_ptr()) })?;
        Some(unsafe { std::mem::transmute_copy(&address.as_ptr()) })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // This Library owns the handle returned by dlopen.
        unsafe { libc::dlclose(self.0.as_ptr()) };
    }
}

struct Alsa {
    _library: Library,
    open: unsafe extern "C" fn(*mut PcmPointer, *const libc::c_char, c_int, c_int) -> c_int,
    set_params:
        unsafe extern "C" fn(PcmPointer, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    write: unsafe extern "C" fn(PcmPointer, *const c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(PcmPointer, c_int, c_int) -> c_int,
    drain: PcmOperation,
    drop_frames: PcmOperation,
    close: PcmOperation,
}

impl Alsa {
    fn load() -> Option<Self> {
        // The function definitions match the libasound.so.2 PCM API.
        unsafe {
            let library = Library(NonNull::new(libc::dlopen(
                c"libasound.so.2".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            ))?);
            Some(Self {
                open: library.symbol(c"snd_pcm_open")?,
                set_params: library.symbol(c"snd_pcm_set_params")?,
                write: library.symbol(c"snd_pcm_writei")?,
                recover: library.symbol(c"snd_pcm_recover")?,
                drain: library.symbol(c"snd_pcm_drain")?,
                drop_frames: library.symbol(c"snd_pcm_drop")?,
                close: library.symbol(c"snd_pcm_close")?,
                _library: library,
            })
        }
    }

    fn play(&self, cue: Cue, receive: &Receiver<Request>) -> Result<Option<Request>, ()> {
        let source = cue.decode().map_err(|_| ())?;
        let channels = u32::from(source.channels());
        let rate = source.sample_rate();
        let samples: Vec<_> = source.collect();

        let mut device = ptr::null_mut();
        // open stores a PCM handle in device on success.
        if unsafe { (self.open)(&mut device, c"default".as_ptr(), PLAYBACK, NONBLOCK) } < 0 {
            return Err(());
        }
        let pcm = Pcm { alsa: self, device };
        // The decoder produces native-endian f32 samples in interleaved channel order.
        if unsafe {
            (self.set_params)(
                pcm.device,
                FLOAT,
                RW_INTERLEAVED,
                channels,
                rate,
                1,
                100_000,
            )
        } < 0
        {
            return Err(());
        }

        let channels = channels as usize;
        let mut remaining = samples.as_slice();
        loop {
            // ALSA counts frames. Supply a buffer with channels samples per frame.
            let result = unsafe {
                if remaining.is_empty() {
                    let status = (self.drain)(pcm.device);
                    if status == 0 {
                        return Ok(None);
                    }
                    c_long::from(status)
                } else {
                    let frames = remaining.len() / channels;
                    (self.write)(pcm.device, remaining.as_ptr().cast(), frames as c_ulong)
                }
            };
            let wait = match result {
                frames if frames > 0 => {
                    remaining = &remaining[frames as usize * channels..];
                    Duration::ZERO
                }
                0 => Duration::from_millis(10),
                error if error == -c_long::from(libc::EAGAIN) => Duration::from_millis(10),
                error => {
                    // Recover transient underruns and interruptions while writing.
                    if remaining.is_empty()
                        || unsafe { (self.recover)(pcm.device, error as c_int, 1) } < 0
                    {
                        return Err(());
                    }
                    Duration::ZERO
                }
            };
            match receive.recv_timeout(wait) {
                Ok((Cue::Forecast, false)) if cue == Cue::Warning => {}
                Ok(next) => return Ok(Some(next)),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

struct Pcm<'a> {
    alsa: &'a Alsa,
    device: PcmPointer,
}

impl Drop for Pcm<'_> {
    fn drop(&mut self) {
        // Discard any queued frames on interruption before closing the live handle.
        unsafe {
            (self.alsa.drop_frames)(self.device);
            (self.alsa.close)(self.device);
        }
    }
}
