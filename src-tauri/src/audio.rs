//! Records what the PC plays and the microphone, each at its own volume, as one steady 48 kHz stereo stream.
//! The wishes in `WANT` are read all the time, so every change is heard at once, even while recording.
use std::{collections::VecDeque, io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{core::{HSTRING, Result}, Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Foundation::E_ACCESSDENIED, Media::Audio::*, System::Com::*}};

const RATE: usize = 48_000;
type Queue = Arc<Mutex<VecDeque<f32>>>;

#[derive(Clone, PartialEq)]
pub struct Want { pub sound: bool, pub mic: bool, /// Percent.
    pub volume: [u32; 2], /// Empty means the microphone Windows uses.
    pub mic_id: String }
static WANT: Mutex<Want> = Mutex::new(Want { sound: true, mic: false, volume: [100, 100], mic_id: String::new() });
pub fn want(w: Want) { *WANT.lock().unwrap() = w }

/// Loudest moment since the last look, for the PC's sound and the microphone, as f32 bits.
static PEAK: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// 0 = the microphone works, 1 = there is none, 2 = Windows does not let programs use it.
static MIC_PROBLEM: AtomicU32 = AtomicU32::new(0);
pub fn levels() -> (f32, f32, u32) {
    let take = |i: usize| f32::from_bits(PEAK[i].swap(0, Relaxed));
    (take(0), take(1), MIC_PROBLEM.load(Relaxed))
}

unsafe fn id_of(d: &IMMDevice) -> Option<String> {
    let p = d.GetId().ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s
}
/// The chosen device while it is plugged in, else the one Windows uses.
unsafe fn device(en: &IMMDeviceEnumerator, flow: EDataFlow, chosen: &str) -> Result<IMMDevice> {
    if !chosen.is_empty() {
        if let Ok(d) = en.GetDevice(&HSTRING::from(chosen)) { if d.GetState() == Ok(DEVICE_STATE_ACTIVE) { return Ok(d) } }
    }
    en.GetDefaultAudioEndpoint(flow, eConsole)
}
/// Every microphone that is plugged in: id and name.
pub fn mics() -> Vec<(String, String)> {
    let list = || unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        Ok((0..all.GetCount()?).filter_map(|i| {
            let d = all.Item(i).ok()?;
            let name = d.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_Device_FriendlyName).ok()?.to_string();
            Some((id_of(&d)?, name))
        }).collect())
    };
    std::thread::spawn(move || { let r: Result<_> = list(); r.unwrap_or_default() }).join().unwrap_or_default()
}
/// Reads one device until it goes away, another one should be used, or `stop` is set.
unsafe fn listen(speakers: bool, chosen: &str, q: &Queue, stop: &AtomicBool) -> Result<()> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let flow = if speakers { eRender } else { eCapture };
    let dev = device(&en, flow, chosen)?;
    let id = id_of(&dev);
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if speakers { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
    let cap: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    if !speakers { MIC_PROBLEM.store(0, Relaxed) }
    let mut checked = Instant::now();
    while !stop.load(Relaxed) {
        while cap.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let n = frames as usize * 2;
            let mut q = q.lock().unwrap();
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { q.extend(std::iter::repeat_n(0., n)) }
            else { q.extend(std::slice::from_raw_parts(data as *const f32, n)) }
            drop(q);
            cap.ReleaseBuffer(frames)?;
        }
        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            if device(&en, flow, chosen).ok().and_then(|d| id_of(&d)) != id { break }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    client.Stop()
}
struct Source { q: Queue, stop: Arc<AtomicBool>, chosen: String }
impl Source {
    fn new(speakers: bool, chosen: String) -> Source {
        let s = Source { q: Queue::default(), stop: Default::default(), chosen };
        let (q, stop, chosen) = (s.q.clone(), s.stop.clone(), s.chosen.clone());
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            while !stop.load(Relaxed) {
                if let Err(e) = listen(speakers, &chosen, &q, &stop) {
                    if !speakers { MIC_PROBLEM.store(if e.code() == E_ACCESSDENIED { 2 } else { 1 }, Relaxed) }
                }
                for _ in 0..5 { if !stop.load(Relaxed) { std::thread::sleep(Duration::from_millis(100)) } }
            }
            CoUninitialize();
        });
        s
    }
}
impl Drop for Source { fn drop(&mut self) { self.stop.store(true, Relaxed) } }

/// Adds `from` to `mix` at `gain` and returns the loudest sample added.
fn add(mix: &mut [f32], from: impl Iterator<Item = f32>, gain: f32) -> f32 {
    mix.iter_mut().zip(from).fold(0., |top, (m, s)| { *m += s * gain; top.max((s * gain).abs()) })
}
/// Leaves normal sound as it is and bends only the loudest part, so a raised volume does not crackle.
fn soften(s: f32) -> f32 {
    const KNEE: f32 = 0.85;
    if s.abs() <= KNEE { s } else { s.signum() * (KNEE + (1. - KNEE) * ((s.abs() - KNEE) / (1. - KNEE)).tanh()) }
}

/// Writes sound to `out` at exactly real-time speed, filling silence when nothing plays. Ends when `stop` is set.
/// `both` listens to both sources whatever is switched on, for trying them out.
pub fn stream(both: bool, stop: Arc<AtomicBool>, mut out: impl Write + Send + 'static) {
    std::thread::spawn(move || {
        const LAG: Duration = Duration::from_millis(60); // devices hand over sound a little late
        let mut sources: [Option<Source>; 2] = [None, None];
        let arrange = |sources: &mut [Option<Source>; 2]| {
            let w = WANT.lock().unwrap().clone();
            for (i, on, chosen) in [(0, w.sound, String::new()), (1, w.mic, w.mic_id)] {
                if !(on || both) { sources[i] = None }
                else if sources[i].as_ref().is_none_or(|s| s.chosen != chosen) { sources[i] = Some(Source::new(i == 0, chosen)) }
            }
            w.volume
        };
        arrange(&mut sources);
        // The first picture comes about this long after the start (measured with flashes and beeps).
        std::thread::sleep(Duration::from_millis(90));
        for s in sources.iter().flatten() { s.q.lock().unwrap().clear() }
        let (start, mut written) = (Instant::now(), 0usize);
        while !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            let volume = arrange(&mut sources);
            let due = (start.elapsed().saturating_sub(LAG).as_secs_f64() * RATE as f64) as usize;
            let n = due.saturating_sub(written) * 2;
            let mut mix = vec![0f32; n];
            for (i, s) in sources.iter().enumerate().filter_map(|(i, s)| Some((i, s.as_ref()?))) {
                let mut q = s.q.lock().unwrap();
                let extra = q.len().saturating_sub(n + RATE / 10 * 2); // more than 100 ms waiting means the clocks drifted
                q.drain(..extra - extra % 2);
                let have = q.len().min(n);
                let top = add(&mut mix, q.drain(..have), volume[i] as f32 / 100.);
                PEAK[i].fetch_max(top.to_bits(), Relaxed); // bits of positive floats sort like the floats
            }
            written = due;
            let bytes: Vec<u8> = mix.iter().flat_map(|s| soften(*s).to_le_bytes()).collect();
            if out.write_all(&bytes).is_err() { break }
        }
    });
}
/// Shows live levels without recording anything. Each call restarts the 20 seconds; `false` ends at once.
pub fn try_out(on: bool) {
    static RUN: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    let mut run = RUN.lock().unwrap();
    if let Some(old) = run.take() { old.store(true, Relaxed) }
    if !on { return }
    MIC_PROBLEM.store(0, Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    stream(true, stop.clone(), std::io::sink());
    *run = Some(stop.clone());
    // Never leaves the microphone open, even if the window is gone.
    std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(20)); stop.store(true, Relaxed) });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volumes_mix_and_never_overflow() {
        let mut mix = vec![0.; 3];
        assert_eq!(add(&mut mix, [0.5, -0.5].into_iter(), 0.5), 0.25);
        assert_eq!(add(&mut mix, [0.2, 0.2, 0.2].into_iter(), 2.), 0.4);
        assert!(mix.iter().zip([0.65, 0.15, 0.4]).all(|(a, b)| (a - b).abs() < 1e-6));
        assert_eq!(add(&mut mix, [1.].into_iter(), 0.), 0.);
        assert_eq!(soften(-0.8), -0.8);
        assert!(soften(4.) <= 1. && soften(-4.) >= -1. && soften(1.2) > soften(0.9));
    }
}
