//! Reads Windows' own logs for crashes and hardware errors of the last two weeks.
use crate::sys;
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
pub struct Problem { kind: &'static str, name: String, count: u32, last: String }

impl Problem { pub fn is(&self, kind: &str) -> bool { self.kind == kind } }

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> { let s = s.split_once(a)?.1; Some(s.split_once(b)?.0) }
/// Newest first, so the first entry of each kind carries its last date.
fn parse(xml: &str) -> Vec<Problem> {
    let mut out: Vec<Problem> = vec![];
    for e in xml.split("<Event ").skip(1) {
        let (Some(from), Some(id), Some(time)) = (between(e, "Provider Name='", "'"), between(e, "<EventID", "<").and_then(|s| s.split_once('>')).map(|s| s.1), between(e, "SystemTime='", "'")) else { continue };
        let kind = match (from, id) {
            ("Application Error", "1000") => "crash", ("Application Hang", "1002") => "hang", ("Display", "4101") => "driver",
            ("Microsoft-Windows-Kernel-Power", "41") => "power", ("Microsoft-Windows-WHEA-Logger", _) => "hardware",
            ("disk", "7" | "11" | "51" | "153") | ("Ntfs" | "Microsoft-Windows-Ntfs", "55") => "disk", _ => continue,
        };
        let name = if ["crash", "hang"].contains(&kind) { e.split("<Data").nth(1).and_then(|d| between(d, ">", "<")).unwrap_or("?") } else { "" };
        match out.iter_mut().find(|p| p.kind == kind && p.name == name) {
            Some(p) => p.count += 1,
            None => out.push(Problem { kind, name: name.into(), count: 1, last: time.into() }),
        }
    }
    let order = ["hardware", "disk", "power", "driver", "crash", "hang"];
    out.sort_by_key(|p| (order.iter().position(|k| *k == p.kind), std::cmp::Reverse(p.count)));
    out
}
/// None when the logs could not be read, which is not the same as "no errors".
pub fn scan() -> Option<Vec<Problem>> {
    const RECENT: &str = "TimeCreated[timediff(@SystemTime) <= 1209600000]";
    let ask = |log: &str, what: &str| sys::output("wevtutil", &["qe", log, &format!("/q:*[System[({what}) and {RECENT}]]"), "/f:xml", "/rd:true", "/c:500"]);
    let mut xml = ask("System", "Provider[@Name='Display' or @Name='Microsoft-Windows-Kernel-Power' or @Name='Microsoft-Windows-WHEA-Logger' or @Name='disk' or @Name='Ntfs' or @Name='Microsoft-Windows-Ntfs'] and (Level=1 or Level=2 or Level=3)")?;
    xml += &ask("Application", "EventID=1000 or EventID=1002")?;
    Some(parse(&xml))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_events() {
        let app = |n| format!("<Event xmlns='x'><System><Provider Name='Application Error'/><EventID Qualifiers='0'>1000</EventID><TimeCreated SystemTime='2026-01-02T00:00:00Z'/></System><EventData><Data Name='AppName'>{n}</Data><Data>1.0</Data></EventData></Event>");
        let xml = app("a.exe") + &app("b.exe") + &app("a.exe") + "<Event xmlns='x'><System><Provider Name='Display'/><EventID>4101</EventID><TimeCreated SystemTime='z'/></System></Event><Event xmlns='x'><Provider Name='Other'/><EventID>1000</EventID><TimeCreated SystemTime='z'/></Event>";
        let p = parse(&xml);
        assert_eq!(p.iter().map(|p| (p.kind, p.name.as_str(), p.count)).collect::<Vec<_>>(), [("driver", "", 1), ("crash", "a.exe", 2), ("crash", "b.exe", 1)]);
    }
    #[test]
    fn reads_this_pc() { assert!(scan().is_some()) }
}
