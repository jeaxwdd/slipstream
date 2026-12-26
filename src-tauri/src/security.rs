//! Reads the PC's protection settings and which programs talk to the internet. Changes nothing.
use crate::sys;
use serde::Serialize;
use std::{collections::BTreeMap, net::{IpAddr, Ipv4Addr, Ipv6Addr}};
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

#[derive(Serialize)]
pub struct Guard { id: &'static str, good: bool, a: String }

/// Windows packs "switched on" into the second byte of this number.
fn active(state: u32) -> bool { state >> 12 & 0xF == 1 }
/// Entries in the hosts file that send a real site somewhere else. Blocking a site with 0.0.0.0 is harmless.
fn redirects(hosts: &str) -> Vec<String> {
    hosts.lines().filter_map(|l| {
        let mut p = l.split('#').next()?.split_whitespace();
        let ip: IpAddr = p.next()?.parse().ok()?;
        let name = p.next()?;
        (!ip.is_loopback() && !ip.is_unspecified() && name.contains('.') && !name.ends_with(".internal") && !name.ends_with(".local")).then(|| name.into())
    }).collect()
}
pub fn check() -> Vec<Guard> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let num = |path: &str, name: &str| hklm.open_subkey(path).and_then(|k| k.get_value::<u32, _>(name)).ok();
    let mut v = vec![];
    // Reading this can fail on some editions. Then the line is left out instead of raising a false alarm.
    if let Some(out) = sys::output("powershell", &["-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct -ErrorAction Stop | ForEach-Object { \"$($_.productState)|$($_.displayName)\" }"]) {
        let on: Vec<&str> = out.lines().filter_map(|l| l.trim().split_once('|')).filter(|(s, _)| s.parse().is_ok_and(active)).map(|p| p.1).collect();
        v.push(Guard { id: "antivirus", good: !on.is_empty(), a: on.join(", ") });
    }
    const FW: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    v.push(Guard { id: "firewall", good: ["StandardProfile", "PublicProfile"].iter().all(|p| num(&format!(r"{FW}\{p}"), "EnableFirewall") != Some(0)), a: String::new() });
    v.push(Guard { id: "uac", good: num(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", "EnableLUA") != Some(0), a: String::new() });
    v.push(Guard { id: "rdp", good: num(r"SYSTEM\CurrentControlSet\Control\Terminal Server", "fDenyTSConnections") != Some(0), a: String::new() });
    let hosts = std::fs::read(std::path::Path::new(&std::env::var("SystemRoot").unwrap_or_default()).join(r"System32\drivers\etc\hosts")).unwrap_or_default();
    let mut bad = redirects(&String::from_utf8_lossy(&hosts));
    bad.sort();
    bad.dedup();
    v.push(Guard { id: "hosts", good: bad.is_empty(), a: bad.into_iter().take(3).collect::<Vec<_>>().join(", ") });
    v
}

#[derive(Serialize)]
pub struct Talker { name: String, path: String, count: usize, remotes: Vec<String> }
fn outside(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => !(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified()),
        IpAddr::V6(a) => match a.to_ipv4_mapped() { Some(a) => outside(a.into()), None => !(a.is_loopback() || a.is_unspecified() || a.segments()[0] & 0xFE00 == 0xFC00 || a.segments()[0] & 0xFFC0 == 0xFE80) },
    }
}
/// Raw rows of one TCP table, aligned for the structures inside.
fn table(family: u32) -> Vec<u32> {
    let mut len = 0;
    unsafe {
        GetExtendedTcpTable(std::ptr::null_mut(), &mut len, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0);
        for _ in 0..4 {
            len += 4096; // connections may appear between the two calls
            let mut b = vec![0u32; len as usize / 4 + 1];
            if GetExtendedTcpTable(b.as_mut_ptr() as _, &mut len, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) == 0 { return b }
        }
    }
    vec![0]
}
/// Programs with an open connection to an address outside the home network.
pub fn talkers() -> Vec<Talker> {
    const OPEN: u32 = 5;
    let mut rows: Vec<(u32, IpAddr, u16)> = vec![];
    let (b4, b6) = (table(2), table(23));
    unsafe {
        let v4 = std::slice::from_raw_parts(b4.as_ptr().add(1) as *const MIB_TCPROW_OWNER_PID, b4[0] as usize);
        rows.extend(v4.iter().filter(|r| r.dwState == OPEN).map(|r| (r.dwOwningPid, Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()).into(), u16::from_be(r.dwRemotePort as u16))));
        let v6 = std::slice::from_raw_parts(b6.as_ptr().add(1) as *const MIB_TCP6ROW_OWNER_PID, b6[0] as usize);
        rows.extend(v6.iter().filter(|r| r.dwState == OPEN).map(|r| (r.dwOwningPid, Ipv6Addr::from(r.ucRemoteAddr).into(), u16::from_be(r.dwRemotePort as u16))));
    }
    let names: BTreeMap<u32, String> = sys::processes().into_iter().collect();
    let mut by: BTreeMap<String, Talker> = BTreeMap::new();
    for (pid, ip, port) in rows.into_iter().filter(|r| outside(r.1)) {
        let Some(name) = names.get(&pid) else { continue };
        let t = by.entry(name.clone()).or_insert_with(|| Talker { name: name.trim_end_matches(".exe").into(), path: sys::process_path(pid).unwrap_or_default(), count: 0, remotes: vec![] });
        t.count += 1;
        let r = if ip.is_ipv6() { format!("[{ip}]:{port}") } else { format!("{ip}:{port}") };
        if t.remotes.len() < 4 && !t.remotes.contains(&r) { t.remotes.push(r) }
    }
    let mut v: Vec<Talker> = by.into_values().collect();
    v.sort_by_key(|t| std::cmp::Reverse(t.count));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn states_and_hosts() {
        assert!(active(397568) && !active(393472));
        assert_eq!(redirects("# 1.2.3.4 a.com\n127.0.0.1 localhost\n0.0.0.0 ads.com\n6.6.6.6 bank.com # x\n10.0.0.2 host.docker.internal"), ["bank.com"]);
    }
    #[test]
    fn local_addresses_are_skipped() {
        for a in ["127.0.0.1", "192.168.1.5", "10.0.0.1", "::1", "fe80::1", "::ffff:192.168.0.1", "fd00::1"] { assert!(!outside(a.parse().unwrap()), "{a}") }
        assert!(outside("1.1.1.1".parse().unwrap()) && outside("2606:4700::1111".parse().unwrap()));
        talkers();
    }
}
