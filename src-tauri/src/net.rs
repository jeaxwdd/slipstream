//! Measures the internet connection step by step and says where it goes wrong. Also switches the DNS server, with undo.
use crate::{store, sys};
use serde::{Deserialize, Serialize};
use std::{net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use winreg::{enums::*, RegKey};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Link { index: u32, guid: String, gateway: String, name: String, medium: u32, bps: u64, dns: Vec<String>, tuning: String }
#[derive(Serialize)]
pub struct Ping { avg: f32, jitter: f32, loss: f32 }
#[derive(Serialize)]
pub struct Dns { id: &'static str, ms: Option<f32> }
#[derive(Serialize)]
pub struct Report { name: String, wifi: bool, signal: Option<u32>, mbit: u64, home: Option<Ping>, out: Option<Ping>, dns: Vec<Dns>, current: String, tuned: bool, proxy: String, changed: bool }

const SERVERS: [(&str, &str, &str, &str); 3] = [
    ("cloudflare", "1.1.1.1", "1.0.0.1", "2606:4700:4700::1111,2606:4700:4700::1001"),
    ("google", "8.8.8.8", "8.8.4.4", "2001:4860:4860::8888,2001:4860:4860::8844"),
    ("quad9", "9.9.9.9", "149.112.112.112", "2620:fe::fe,2620:fe::9"),
];

/// The adapter that carries the internet connection.
fn link() -> Option<Link> {
    let out = sys::output("powershell", &["-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $r=Get-NetRoute -DestinationPrefix 0.0.0.0/0 -ErrorAction Stop | Sort-Object {$_.RouteMetric+$_.InterfaceMetric} | Select-Object -First 1; $a=Get-NetAdapter -InterfaceIndex $r.InterfaceIndex; @{index=$r.InterfaceIndex; guid=$a.InterfaceGuid; gateway=$r.NextHop; name=$a.InterfaceDescription; medium=[int]$a.NdisPhysicalMedium; bps=[uint64]$a.ReceiveLinkSpeed; dns=@((Get-DnsClientServerAddress -InterfaceIndex $r.InterfaceIndex).ServerAddresses); tuning=[string](Get-NetTCPSetting -SettingName Internet).AutoTuningLevelLocal} | ConvertTo-Json -Compress"])?;
    serde_json::from_str(out.trim()).ok()
}
fn ping(ip: [u8; 4], n: usize) -> Ping {
    let got: Vec<Option<u32>> = (0..n).map(|_| { std::thread::sleep(Duration::from_millis(60)); sys::ping(ip) }).collect();
    summary(&got)
}
fn summary(got: &[Option<u32>]) -> Ping {
    let ok: Vec<f32> = got.iter().flatten().map(|v| *v as f32).collect();
    Ping {
        avg: ok.iter().sum::<f32>() / ok.len().max(1) as f32,
        jitter: ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / ok.len().saturating_sub(1).max(1) as f32,
        loss: 1. - ok.len() as f32 / got.len().max(1) as f32,
    }
}

/// A question for the address of `name`, as DNS sends it.
fn question(id: u16, name: &str) -> Vec<u8> {
    let mut q = id.to_be_bytes().to_vec();
    q.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for part in name.split('.') { q.push(part.len() as u8); q.extend(part.bytes()); }
    q.extend([0, 0, 1, 0, 1]);
    q
}
fn ask(server: IpAddr, id: u16, name: &str) -> Option<f32> {
    let s = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(900))).ok()?;
    s.connect(SocketAddr::new(server, 53)).ok()?;
    let start = Instant::now();
    s.send(&question(id, name)).ok()?;
    let mut b = [0u8; 1500];
    let n = s.recv(&mut b).ok()?;
    (n > 12 && b[..2] == id.to_be_bytes() && b[2] & 0x80 != 0 && b[3] & 0xF == 0).then(|| start.elapsed().as_secs_f32() * 1000.)
}
/// Middle answer time of a server, or None if it doesn't answer reliably.
fn dns_time(server: IpAddr) -> Option<f32> {
    let names = ["store.steampowered.com", "www.google.com", "www.youtube.com", "discord.com", "www.microsoft.com", "www.epicgames.com"];
    let mut v: Vec<f32> = names.iter().enumerate().filter_map(|(i, n)| ask(server, 7000 + i as u16, n)).collect();
    if v.len() < 4 { return None }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}
pub fn proxy() -> String {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    k.ok().filter(|k| k.get_value::<u32, _>("ProxyEnable").is_ok_and(|v| v == 1)).and_then(|k| k.get_value("ProxyServer").ok()).unwrap_or_default()
}
/// None when there is no connection at all.
pub fn scan() -> Option<Report> {
    let l = link()?;
    let wifi = l.medium == 9;
    let signal = if wifi { sys::output("netsh", &["wlan", "show", "interfaces"]).and_then(|o| o.split_whitespace().find_map(|w| w.strip_suffix('%')?.parse().ok())) } else { None };
    let gateway: Option<Ipv4Addr> = l.gateway.parse().ok().filter(|g: &Ipv4Addr| !g.is_unspecified());
    let own: Option<IpAddr> = l.dns.iter().find_map(|d| d.parse::<Ipv4Addr>().ok()).map(Into::into);
    std::thread::scope(|s| {
        // The router is measured by itself. Testing it while other tests run would blame it for their traffic.
        let home = gateway.map(|g| ping(g.octets(), 15)).filter(|p| p.loss < 1.); // many routers never answer, which is not a fault
        let out = ping([1, 1, 1, 1], 15);
        let out = if out.loss == 1. { ping([8, 8, 8, 8], 10) } else { out };
        let mut jobs = vec![("current", s.spawn(move || own.and_then(dns_time)))];
        for (id, a, ..) in SERVERS {
            if own.is_some_and(|o| o.to_string() == a) { continue }
            jobs.push((id, s.spawn(move || dns_time(a.parse().unwrap()))));
        }
        let dns = jobs.into_iter().map(|(id, j)| Dns { id, ms: j.join().ok().flatten() }).collect();
        Some(Report { name: l.name, wifi, signal, mbit: l.bps / 1_000_000, home, out: Some(out).filter(|p| p.loss < 1.), dns,
            current: l.dns.first().cloned().unwrap_or_default(), tuned: l.tuning.is_empty() || l.tuning == "Normal", proxy: proxy(), changed: store::lock().dns.is_some() })
    })
}

/// Servers typed in by hand earlier. Empty when the router hands them out.
fn typed(guid: &str) -> String {
    let one = |v: &str| RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{v}\Parameters\Interfaces\{guid}"))
        .and_then(|k| k.get_value::<String, _>("NameServer")).unwrap_or_default().replace(' ', ",");
    [one("Tcpip"), one("Tcpip6")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(",")
}
/// Switches to a known server, or back to the saved state with "back".
pub fn dns_set(id: &str) -> bool {
    if id == "back" {
        let Some((guid, old)) = store::lock().dns.clone() else { return true };
        let old = if old.is_empty() { "-".into() } else { old };
        if sys::run_elevated(&format!("--elevated dns {guid} {old}")) != Some(0) { return false }
        let mut s = store::lock();
        s.dns = None;
        s.save();
        return true;
    }
    let (Some(l), Some(v)) = (link(), SERVERS.iter().find(|s| s.0 == id)) else { return false };
    let six = l.dns.iter().any(|d| d.contains(':'));
    let old = typed(&l.guid);
    let list = format!("{},{}{}{}", v.1, v.2, if six { "," } else { "" }, if six { v.3 } else { "" });
    if sys::run_elevated(&format!("--elevated dns {} {list}", l.guid)) != Some(0) { return false }
    let mut s = store::lock();
    if s.dns.as_ref().is_none_or(|d| d.0 != l.guid) { s.dns = Some((l.guid, old)) }
    s.save();
    true
}
/// Runs in the administrator copy. Accepts only an adapter id and plain addresses.
pub fn dns_write(guid: &str, list: &str) -> bool {
    let hex = guid.trim_start_matches('{').trim_end_matches('}');
    if hex.len() != 36 || !hex.chars().all(|c| c.is_ascii_hexdigit() || c == '-') { return false }
    let ips: Vec<IpAddr> = if list == "-" { vec![] } else {
        let Ok(v) = list.split(',').map(str::parse).collect() else { return false };
        v
    };
    let set = if ips.is_empty() { String::new() } else { format!("; Set-DnsClientServerAddress -InterfaceIndex $i -ServerAddresses {}", ips.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(",")) };
    sys::quiet("powershell", &["-NoProfile", "-Command", &format!("$ErrorActionPreference='Stop'; $i=(Get-NetAdapter -IncludeHidden | Where-Object InterfaceGuid -eq '{{{hex}}}').InterfaceIndex; if (!$i) {{ exit 1 }}; Set-DnsClientServerAddress -InterfaceIndex $i -ResetServerAddresses{set}; Clear-DnsClientCache")])
}

/// How many seconds the PC's clock is off, asked from Microsoft's time server.
pub fn clock_error() -> Option<f64> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    s.connect("time.windows.com:123").ok()?;
    let mut b = [0u8; 48];
    b[0] = 0x1B;
    s.send(&b).ok()?;
    if s.recv(&mut b).ok()? < 48 { return None }
    let real = u32::from_be_bytes(b[40..44].try_into().unwrap()) as f64 - 2_208_988_800.; // seconds from 1900 to 1970
    (real > 0.).then(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() - real)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets_and_numbers() {
        assert_eq!(question(1, "a.bc"), [0, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, b'a', 2, b'b', b'c', 0, 0, 1, 0, 1]);
        let p = summary(&[Some(10), None, Some(20), Some(10)]);
        assert!((p.avg - 13.33).abs() < 0.1 && p.jitter == 10. && p.loss == 0.25);
        assert!(summary(&[None]).loss == 1.);
    }
    #[test]
    fn dns_write_rejects_anything_odd() {
        let good = "{D1F9558D-F9B9-45A5-AF43-82F1DDB0D68F}";
        assert!(!dns_write("x", "1.1.1.1") && !dns_write(good, "1.1.1.1';calc") && !dns_write(good, "") && !dns_write("{D1F9558D-F9B9-45A5-AF43-82F1DDB0D68'}", "1.1.1.1"));
    }
}
