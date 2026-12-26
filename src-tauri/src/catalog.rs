//! The most played games: what kind of game each one is and which anti-cheat protects it.
//! Sources: SteamSpy and Steam charts for play counts, AreWeAntiCheatYet (MIT) for anti-cheat names.
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Serialize)]
pub struct Entry { pub id: u32, pub name: &'static str, pub kind: &'static str, pub guard: &'static str }

static GAMES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    include_str!("../data/games.txt").lines().filter_map(|l| {
        let mut p = l.split('|');
        Some(Entry { id: p.next()?.parse().ok()?, name: p.next()?, kind: p.next()?, guard: p.next()? })
    }).collect()
});
pub fn all() -> &'static [Entry] { &GAMES }

fn plain(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() }
pub fn by_name(name: &str) -> Option<&'static Entry> {
    static NAMES: LazyLock<std::collections::HashMap<String, usize>> =
        LazyLock::new(|| GAMES.iter().enumerate().rev().map(|(i, g)| (plain(g.name), i)).collect());
    NAMES.get(&plain(name)).map(|i| &GAMES[*i])
}
pub fn get(id: u32, name: &str) -> Option<&'static Entry> {
    GAMES.iter().find(|g| g.id == id && id != 0).or_else(|| by_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete() {
        assert_eq!(all().len(), 2000);
        assert!(all().iter().all(|g| !g.name.is_empty() && "csolgmfrv".contains(g.kind)));
        assert_eq!(get(730, "").unwrap().guard, "VAC");
        assert_eq!(by_name("valorant").unwrap().guard, "Riot Vanguard");
        assert!(by_name("Not a game at all").is_none());
    }
}
