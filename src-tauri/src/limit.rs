//! Finds what holds the frame rate back: samples graphics card, processor and memory for a while during a game.
use crate::{boost, sys};
use serde::Serialize;
use std::{collections::HashMap, ptr::null_mut, sync::Mutex, time::Duration};
use windows_sys::{core::w, Win32::System::Performance::*};

#[derive(Clone, Serialize, Default)]
pub struct Limit { phase: &'static str, left: u32, game: String, gpu: f64, core: f64, cpu: f64, mem: f64, verdict: &'static str }
static STATE: Mutex<Option<Limit>> = Mutex::new(None);
const SECONDS: u32 = 60;

struct Query(PDH_HQUERY);
impl Drop for Query { fn drop(&mut self) { unsafe { PdhCloseQuery(self.0) }; } }

unsafe fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut size, mut n) = (0, 0);
    if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut n, null_mut()) != PDH_MORE_DATA { return vec![] }
    // The names are stored behind the entries. u64 keeps the buffer aligned.
    let mut buf = vec![0u64; size as usize / 8 + 1];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut n, items) != 0 { return vec![] }
    std::slice::from_raw_parts(items, n as usize).iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| {
        let len = (0..).take_while(|k| *i.szName.add(*k) != 0).count();
        (String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len)), i.FmtValue.Anonymous.doubleValue)
    }).collect()
}
/// Video encoding and copying don't slow a game down, so only drawing and computing count. Each program has its own entry per graphics engine. An engine's load is the sum over all programs, the card's load its busiest engine.
fn busiest(list: &[(String, f64)]) -> f64 {
    let mut sum: HashMap<&str, f64> = HashMap::new();
    for (name, v) in list.iter().filter(|l| l.0.ends_with("3D") || l.0.contains("Compute")) { if let Some((_, engine)) = name.split_once("_luid_") { *sum.entry(engine).or_default() += v } }
    sum.into_values().fold(0., f64::max).min(100.)
}
fn verdict(gpu: f64, core: f64, cpu: f64, mem: f64) -> &'static str {
    if mem >= 93. { "mem" } else if gpu >= 92. { "gpu" } else if core >= 88. || cpu >= 85. { "cpu" } else { "cap" }
}

pub fn state() -> Option<Limit> { STATE.lock().unwrap().clone() }
fn set(l: Limit) { *STATE.lock().unwrap() = Some(l) }
/// Waits up to ten minutes for a game, then samples it. Runs in the core, so the window may be closed meanwhile.
pub fn start() {
    if state().is_some_and(|s| s.phase != "done" && s.phase != "failed") { return }
    set(Limit { phase: "wait", ..Default::default() });
    std::thread::spawn(|| {
        for _ in 0..600 {
            if boost::running().is_some() { break }
            std::thread::sleep(Duration::from_secs(1));
        }
        let Some((id, game)) = boost::running() else { return set(Limit { phase: "failed", ..Default::default() }) };
        unsafe {
            let (mut q, mut gpu, mut cpu) = (null_mut(), null_mut(), null_mut());
            if PdhOpenQueryW(null_mut(), 0, &mut q) != 0 { return set(Limit { phase: "failed", ..Default::default() }) }
            let q = Query(q);
            PdhAddEnglishCounterW(q.0, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut gpu);
            PdhAddEnglishCounterW(q.0, w!(r"\Processor(*)\% Processor Time"), 0, &mut cpu);
            PdhCollectQueryData(q.0);
            let (mut sum, mut n) = ([0f64; 4], 0f64);
            for left in (0..SECONDS).rev() {
                std::thread::sleep(Duration::from_secs(1));
                if boost::running().is_none_or(|r| r.0 != id) { break }
                if PdhCollectQueryData(q.0) != 0 { continue }
                let cores = values(cpu);
                let (used, total) = sys::memory();
                let now = [busiest(&values(gpu)), cores.iter().filter(|c| c.0 != "_Total").map(|c| c.1).fold(0., f64::max), cores.iter().find(|c| c.0 == "_Total").map_or(0., |c| c.1), used as f64 / total as f64 * 100.];
                n += 1.;
                for (s, v) in sum.iter_mut().zip(now) { *s += v }
                let [gpu, core, cpu, mem] = sum.map(|s| s / n);
                set(Limit { phase: "run", left, game: game.clone(), gpu, core, cpu, mem, verdict: "" });
            }
            if n < 10. { return set(Limit { phase: "failed", ..Default::default() }) }
            let [gpu, core, cpu, mem] = sum.map(|s| s / n);
            set(Limit { phase: "done", left: 0, game, gpu, core, cpu, mem, verdict: verdict(gpu, core, cpu, mem) });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adds_programs_per_engine() {
        let l = [("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 40.), ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 30.), ("pid_1_luid_0x0_0x1_phys_0_eng_1_engtype_VideoEncode", 90.)].map(|(n, v)| (n.to_string(), v));
        assert_eq!(busiest(&l), 70.);
        assert_eq!([verdict(97., 60., 40., 60.), verdict(60., 95., 50., 60.), verdict(50., 40., 20., 60.), verdict(97., 99., 99., 96.)], ["gpu", "cpu", "cap", "mem"]);
    }
}
