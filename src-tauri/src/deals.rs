//! Free and discounted PC games from the stores' own public lists. Loaded only when the page is opened.
//! Nothing but the country is sent. Windows' own curl does the download, so no network library is needed.
use crate::sys;
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashSet, sync::Mutex, time::{Duration, Instant}};

#[derive(Clone, Serialize, Default)]
pub struct Deal { store: &'static str, name: String, image: String, url: String, price: String, old: String, currency: String, cut: u32, near: Option<f64>, until: String, from: String, free: bool }
#[derive(Clone, Serialize)]
pub struct Page { deals: Vec<Deal>, failed: Vec<&'static str>, time: u64, currency: &'static str, lang: String }
static CACHE: Mutex<Option<(Instant, Page)>> = Mutex::new(None);

fn curl(url: &str, more: &[&str]) -> Option<Value> {
    let exe = format!(r"{}\System32\curl.exe", std::env::var("SystemRoot").ok()?);
    let mut args = vec!["-sS", "--fail", "--compressed", "--proto", "=https", "--max-time", "15", "--max-filesize", "6000000", "-A", "PcGameDeals/1.0"];
    args.extend(more);
    args.push(url);
    serde_json::from_str(&sys::output(&exe, &args)?).ok()
}
/// Country and currency for each language, the default first. Windows' own region decides between them.
const REGIONS: &[(&str, &[(&str, &str)])] = &[
    ("en", &[("US", "USD"), ("GB", "GBP"), ("CA", "CAD"), ("AU", "AUD"), ("NZ", "NZD"), ("IE", "EUR"), ("IN", "INR"), ("ZA", "ZAR")]),
    ("tr", &[("TR", "TRY")]), ("de", &[("DE", "EUR"), ("AT", "EUR"), ("CH", "CHF")]), ("fr", &[("FR", "EUR"), ("BE", "EUR"), ("CA", "CAD"), ("CH", "CHF")]),
    ("es", &[("ES", "EUR"), ("MX", "MXN"), ("CO", "COP"), ("CL", "CLP"), ("PE", "PEN"), ("AR", "ARS")]), ("pt", &[("BR", "BRL"), ("PT", "EUR")]), ("it", &[("IT", "EUR"), ("CH", "CHF")]), ("nl", &[("NL", "EUR"), ("BE", "EUR")]),
    ("zh-CN", &[("CN", "CNY")]), ("zh-TW", &[("TW", "TWD"), ("HK", "HKD")]), ("ja", &[("JP", "JPY")]), ("ko", &[("KR", "KRW")]), ("ru", &[("RU", "RUB"), ("KZ", "KZT")]), ("uk", &[("UA", "UAH")]), ("pl", &[("PL", "PLN")]), ("ro", &[("RO", "RON")]),
    ("ar", &[("SA", "SAR"), ("AE", "AED"), ("EG", "EGP"), ("KW", "KWD"), ("QA", "QAR")]), ("ur", &[("PK", "PKR")]), ("fa", &[("IR", "IRR")]), ("bn", &[("BD", "BDT"), ("IN", "INR")]), ("id", &[("ID", "IDR")]), ("jv", &[("ID", "IDR")]), ("vi", &[("VN", "VND")]), ("fil", &[("PH", "PHP")]),
    ("th", &[("TH", "THB")]), ("ms", &[("MY", "MYR"), ("SG", "SGD")]), ("my", &[("MM", "MMK")]), ("ha", &[("NG", "NGN")]), ("sw", &[("KE", "KES"), ("TZ", "TZS")]), ("am", &[("ET", "ETB")]), ("uz", &[("UZ", "UZS")]), ("az", &[("AZ", "AZN")]),
];
fn region(lang: &str, windows: &str) -> (&'static str, &'static str) {
    // Hindi, Marathi, Telugu and the other languages not listed belong to India.
    let list = REGIONS.iter().find(|r| r.0 == lang).map_or(&[("IN", "INR")][..], |r| r.1);
    *list.iter().find(|r| r.0 == windows).unwrap_or(&list[0])
}
/// A price in dollars, if the text is one. Other dollars have a prefix, such as "CDN$" or "A$".
fn dollars(t: &str) -> Option<f64> { t.strip_prefix('$')?.trim_end_matches(" USD").replace(',', "").parse().ok() }
fn country() -> String {
    let mut b = [0u16; 8];
    let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultGeoName(b.as_mut_ptr(), 8) };
    let s = String::from_utf16_lossy(&b[..(n - 1).max(0) as usize]);
    if s.len() == 2 && s.bytes().all(|c| c.is_ascii_uppercase()) { s } else { "US".into() }
}
fn s(v: &Value) -> String { v.as_str().unwrap_or_default().trim().to_string() }
/// Text between two marks.
fn between<'a>(t: &'a str, a: &str, b: &str) -> Option<&'a str> { let t = &t[t.find(a)? + a.len()..]; Some(&t[..t.find(b)?]) }
fn plain(t: &str) -> String { t.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&trade;", "™").replace("&reg;", "®").replace("&lt;", "<").replace("&gt;", ">").trim().into() }

fn steam(html: &str) -> Vec<Deal> {
    html.split("class=\"search_result_row").zip(html.split("class=\"search_result_row").skip(1)).filter_map(|(before, row)| {
        let url = before.rsplit("<a href=\"").next()?.split(['"', '?']).next()?;
        let cut = between(row, "data-discount=\"", "\"")?.parse().ok().filter(|c| *c > 0)?;
        Some(Deal { store: "steam", name: plain(between(row, "<span class=\"title\">", "</span>")?), url: url.into(), cut,
            image: between(row, "<img src=\"", "\"")?.replace("capsule_231x87.jpg", "capsule_231x87_2x.jpg"),
            price: plain(between(row, "discount_final_price\">", "</div>")?), old: plain(between(row, "discount_original_price\">", "</div>")?), free: cut == 100, ..Default::default() })
    }).collect()
}
fn epic(v: &Value) -> Vec<Deal> {
    let offers = |x: &Value, k: &str| -> Option<(String, String)> {
        x["promotions"][k].as_array()?.iter().flat_map(|p| p["promotionalOffers"].as_array().cloned().unwrap_or_default())
            .find(|o| o["discountSetting"]["discountPercentage"] == 0).map(|o| (s(&o["startDate"]), s(&o["endDate"])))
    };
    v["data"]["Catalog"]["searchStore"]["elements"].as_array().into_iter().flatten().filter_map(|x| {
        let now = offers(x, "promotionalOffers").filter(|_| x["price"]["totalPrice"]["discountPrice"] == 0);
        let (from, until) = match &now { Some((_, end)) => (String::new(), end.clone()), None => offers(x, "upcomingPromotionalOffers")? };
        let slug = [&x["offerMappings"][0]["pageSlug"], &x["catalogNs"]["mappings"][0]["pageSlug"], &x["productSlug"]].into_iter().map(s).find(|t| !t.is_empty() && t != "[]");
        let img = |k: &str| x["keyImages"].as_array()?.iter().find(|i| i["type"] == k).map(|i| s(&i["url"]));
        Some(Deal { store: "epic", name: s(&x["title"]), image: img("OfferImageWide").or_else(|| img("DieselStoreFrontWide"))? + "?w=640&resize=1&quality=medium",
            url: slug.map_or("https://store.epicgames.com/free-games".into(), |t| format!("https://store.epicgames.com/p/{}", t.trim_end_matches("/home"))), until, from, cut: 100, free: true, ..Default::default() })
    }).collect()
}
fn gog(v: &Value) -> Vec<Deal> {
    v["products"].as_array().into_iter().flatten().filter_map(|x| {
        let cut = s(&x["price"]["discount"]).trim_matches(['-', '%']).parse().ok()?;
        let image = s(&x["coverHorizontal"]);
        Some(Deal { store: "gog", name: s(&x["title"]), image: format!("{}_product_card_v2_mobile_slider_639.jpg", image.rsplit_once('.')?.0), url: s(&x["storeLink"]),
            price: s(&x["price"]["finalMoney"]["amount"]), old: s(&x["price"]["baseMoney"]["amount"]), currency: s(&x["price"]["finalMoney"]["currency"]), cut, free: cut == 100, ..Default::default() })
    }).collect()
}
fn xbox(v: &Value) -> Vec<Deal> {
    v["productSummaries"].as_array().into_iter().flatten().filter_map(|x| {
        let p = x["specificPrices"]["purchaseable"].as_array()?.iter().find(|p| p["discountPercentage"].as_f64() >= Some(1.) && p["eligibilityInfo"]["eligibility"] == "None")?;
        let cut = p["discountPercentage"].as_f64()?.round() as u32;
        let until = { let t = s(&p["endDateUtc"]); let d: Vec<&str> = t.split(['/', ' ']).collect(); if d.len() == 4 && d[2] < "2100" { format!("{}-{}-{}T{}Z", d[2], d[0], d[1], d[3]) } else { String::new() } };
        let image = [&x["images"]["superHeroArt"]["url"], &x["images"]["boxArt"]["url"]].into_iter().map(s).find(|u| !u.is_empty())?;
        Some(Deal { store: "xbox", name: s(&x["title"]), image: image + "?w=640&h=300&mode=crop&q=80", url: format!("https://www.xbox.com/games/store/g/{}", s(&x["productId"])),
            price: p["listPrice"].to_string(), old: p["msrp"].to_string(), currency: s(&p["currency"]), cut, until, free: cut == 100, ..Default::default() })
    }).collect()
}
const SHARK: [(&str, &str); 6] = [("25", "epic"), ("3", "gmg"), ("13", "ubisoft"), ("15", "fanatical"), ("27", "gamesplanet"), ("30", "indiegala")];
/// The same game is often on sale in several shops. Only the cheapest offer is kept.
fn shark(v: &Value) -> Vec<Deal> {
    let mut list: Vec<Deal> = v.as_array().into_iter().flatten().filter_map(|x| {
        let cut = s(&x["savings"]).parse::<f64>().ok()? as u32;
        if cut >= 100 { return None } // free games come from the lists that also know the end date
        let id = s(&x["steamAppID"]);
        let thumb = s(&x["thumb"]);
        // Newer Steam pictures sit in a folder of their own, older ones directly in the game's folder.
        let image = if thumb.contains("steamstatic") && thumb.split('/').count() > 8 { thumb.replace("capsule_231x87.jpg", "capsule_231x87_2x.jpg") }
            else if !id.is_empty() && id != "0" { format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg") } else { thumb };
        Some(Deal { store: SHARK.iter().find(|k| x["storeID"] == k.0)?.1, name: s(&x["title"]), image, url: format!("https://www.cheapshark.com/redirect?dealID={}", s(&x["dealID"])),
            price: s(&x["salePrice"]), old: s(&x["normalPrice"]), currency: "USD".into(), cut, ..Default::default() })
    }).collect();
    let price = |d: &Deal| d.price.parse::<f64>().unwrap_or(f64::MAX);
    let best: Vec<bool> = list.iter().enumerate().map(|(i, d)| !list.iter().enumerate().any(|(j, o)| key(o) == key(d) && (price(o), j) < (price(d), i))).collect();
    let mut keep = best.into_iter();
    list.retain(|_| keep.next() == Some(true));
    list
}
fn giveaways(v: &Value) -> Vec<Deal> {
    v.as_array().into_iter().flatten().map(|x| {
        let (p, t) = (s(&x["platforms"]), s(&x["title"]));
        let end = s(&x["end_date"]);
        Deal { store: ["Steam", "Epic", "GOG", "Itch"].iter().zip(["steam", "epic", "gog", "itch"]).find(|(k, _)| p.contains(**k)).map_or(if t.contains("IndieGala") { "indiegala" } else { "other" }, |k| k.1),
            name: t.rsplit_once(" (").map_or(t.trim_end_matches(" Giveaway"), |x| x.0).into(), image: s(&x["image"]), url: s(&x["open_giveaway_url"]),
            old: s(&x["worth"]).replace("N/A", ""), until: if end.len() == 19 { end.replace(' ', "T") + "Z" } else { String::new() }, cut: 100, free: true, ..Default::default() }
    }).collect()
}
fn key(d: &Deal) -> String { d.name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() }

const XBOX_WISHED: &str = "eyJQbGF5V2l0aCI6IHsiaWQiOiAiUGxheVdpdGgiLCAiY2hvaWNlcyI6IFt7ImlkIjogIlBDIn1dfSwgIm9yZGVyYnkiOiB7ImlkIjogIm9yZGVyYnkiLCAiY2hvaWNlcyI6IFt7ImlkIjogIldpc2hsaXN0Q291bnRUb3RhbCBkZXNjIn1dfX0=";
const XBOX_CUT: &str = "eyJQbGF5V2l0aCI6IHsiaWQiOiAiUGxheVdpdGgiLCAiY2hvaWNlcyI6IFt7ImlkIjogIlBDIn1dfSwgIm9yZGVyYnkiOiB7ImlkIjogIm9yZGVyYnkiLCAiY2hvaWNlcyI6IFt7ImlkIjogIkRpc2NvdW50UGVyY2VudGFnZSBkZXNjIn1dfX0=";
/// None when nothing could be reached.
pub fn load(lang: &str, fresh: bool) -> Option<Page> {
    if let Some(c) = CACHE.lock().unwrap().as_ref().filter(|c| !fresh && c.1.lang == lang && c.0.elapsed() < Duration::from_secs(590)) { return Some(c.1.clone()) }
    let (cc, money) = region(lang, &country());
    let full = lang;
    let lang: String = lang.split('-').next().unwrap_or("en").chars().filter(char::is_ascii_alphabetic).take(3).collect();
    // PC games: by relevance, by wishlists and by discount. The store's own "on sale" filter has no effect.
    let ms = |filter: &str| {
        let body = format!(r#"{{"Filters":"{filter}","ReturnFilters":false,"ChannelKeyToBeUsedInResponse":"BROWSE"}}"#);
        let head = ["-H", "Content-Type: application/json", "-H", "x-ms-api-version: 1.1", "-H", "MS-CV: abcdefghijklmnop.1", "--data", &body];
        [format!("{lang}-{cc}"), format!("en-{cc}"), "en-US".into()].iter().find_map(|l| curl(&format!("https://emerald.xboxservices.com/xboxcomfd/browse?locale={l}"), &head)).map(|v| xbox(&v))
    };
    let stores: String = SHARK.map(|x| x.0).join(",");
    let jobs: [(&'static str, Box<dyn Fn() -> Option<Vec<Deal>> + Sync + '_>); 8] = [
        ("epic", Box::new(|| curl(&format!("https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale={lang}&country={cc}&allowCountries={cc}"), &[]).map(|v| epic(&v)))),
        ("other", Box::new(|| curl("https://www.gamerpower.com/api/giveaways?platform=pc&type=game&sort-by=popularity", &[]).map(|v| giveaways(&v)))),
        ("steam", Box::new(|| curl(&format!("https://store.steampowered.com/search/results/?specials=1&filter=topsellers&start=0&count=60&cc={cc}&infinite=1"), &[]).map(|v| steam(v["results_html"].as_str().unwrap_or_default())))),
        ("gog", Box::new(|| curl(&format!("https://catalog.gog.com/v1/catalog?limit=48&order=desc:trending&discounted=eq:true&productType=in:game&page=1&countryCode={cc}&locale=en-US&currencyCode={money}"), &[]).map(|v| gog(&v)))),
        ("xbox", Box::new(|| ms("eyJQbGF5V2l0aCI6eyJpZCI6IlBsYXlXaXRoIiwiY2hvaWNlcyI6W3siaWQiOiJQQyJ9XX19"))),
        ("xbox", Box::new(|| ms(XBOX_WISHED))),
        ("xbox", Box::new(|| ms(XBOX_CUT))),
        ("other", Box::new(|| curl(&format!("https://www.cheapshark.com/api/1.0/deals?storeID={stores}&sortBy=DealRating&onSale=1&pageSize=60"), &[]).map(|v| shark(&v)))),
    ];
    let rate = std::thread::spawn(move || if money == "USD" { None } else { curl("https://open.er-api.com/v6/latest/USD", &[])?["rates"][money].as_f64() });
    let got: Vec<(&'static str, Option<Vec<Deal>>)> = std::thread::scope(|t| {
        let run: Vec<_> = jobs.iter().map(|(k, f)| (*k, t.spawn(f))).collect();
        run.into_iter().map(|(k, j)| (k, j.join().ok().flatten())).collect()
    });
    let mut failed: Vec<&'static str> = got.iter().filter(|g| g.1.as_ref().is_none_or(|v| v.is_empty())).map(|g| g.0).collect();
    failed.dedup();
    let mut seen = HashSet::new();
    let mut deals: Vec<Deal> = got.into_iter().flat_map(|g| g.1.unwrap_or_default())
        .filter(|d| d.url.starts_with("https://") && d.image.starts_with("https://") && !d.name.is_empty() && seen.insert((d.free, if d.free { "" } else { d.store }, key(d)))).collect();
    if deals.is_empty() { return None }
    // Shops that sell in dollars here: the amount in the user's own currency is added as an estimate.
    if let Some(rate) = rate.join().ok().flatten() {
        for d in deals.iter_mut().filter(|d| !d.free) {
            let usd = if d.currency == "USD" { d.price.parse().ok() } else if d.currency.is_empty() { dollars(&d.price) } else { None };
            d.near = usd.map(|v| v * rate);
        }
    }
    let page = Page { deals, failed, time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64), currency: money, lang: full.into() };
    *CACHE.lock().unwrap() = Some((Instant::now(), page.clone()));
    Some(page)
}
/// Opens only addresses that came from the lists above.
pub fn open(url: &str) -> bool {
    CACHE.lock().unwrap().as_ref().is_some_and(|c| c.1.deals.iter().any(|d| d.url == url)) && sys::shell(url, "", None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_and_dollars() {
        assert_eq!([region("tr", "DE"), region("de", "AT"), region("en", "TR"), region("hi", "US")], [("TR", "TRY"), ("AT", "EUR"), ("US", "USD"), ("IN", "INR")]);
        assert_eq!([dollars("$1,027.99"), dollars("$5 USD"), dollars("CDN$ 5"), dollars("27,99€")], [Some(1027.99), Some(5.), None, None]);
    }
    #[test]
    fn reads_each_store() {
        let d = &steam(r#"<a href="https://store.steampowered.com/app/1/X/?snr=1" class="search_result_row ds"><img src="https://a/capsule_231x87.jpg?t=1"><span class="title">Tom &amp; X</span><div class="b" data-discount="60"><div class="discount_original_price">$10</div><div class="discount_final_price">$4</div></div></a>
            <a href="https://store.steampowered.com/app/2/Y/" class="search_result_row ds"><img src="https://a/b.jpg"><span class="title">Y</span><div data-discount="0"></div></a>"#)[..];
        assert_eq!((d.len(), d[0].name.as_str(), d[0].url.as_str(), d[0].cut, d[0].price.as_str(), d[0].old.as_str()), (1, "Tom & X", "https://store.steampowered.com/app/1/X/", 60, "$4", "$10"));
        let e = epic(&serde_json::json!({"data":{"Catalog":{"searchStore":{"elements":[
            {"title":"A","productSlug":"a/home","keyImages":[{"type":"OfferImageWide","url":"https://i/a"}],"price":{"totalPrice":{"discountPrice":0}},"promotions":{"promotionalOffers":[{"promotionalOffers":[{"startDate":"1","endDate":"2","discountSetting":{"discountPercentage":0}}]}],"upcomingPromotionalOffers":[]}},
            {"title":"Only cheaper","keyImages":[],"price":{"totalPrice":{"discountPrice":500}},"promotions":{"promotionalOffers":[{"promotionalOffers":[{"startDate":"1","endDate":"2","discountSetting":{"discountPercentage":50}}]}],"upcomingPromotionalOffers":[]}},
            {"title":"None","promotions":null}]}}}}));
        assert_eq!((e.len(), e[0].url.as_str(), e[0].until.as_str(), e[0].from.as_str()), (1, "https://store.epicgames.com/p/a", "2", ""));
        let x = xbox(&serde_json::json!({"productSummaries":[{"title":"M","productId":"9","images":{"boxArt":{"url":"https://i/m"}},"specificPrices":{"purchaseable":[{"discountPercentage":25.0001,"listPrice":7.5,"msrp":10.0,"currency":"TRY","endDateUtc":"01/07/2027 09:59:59","eligibilityInfo":{"eligibility":"None"}}]}},{"title":"F","specificPrices":{"purchaseable":[{"discountPercentage":0.0}]}}]}));
        assert_eq!((x.len(), x[0].cut, x[0].until.as_str(), x[0].price.as_str()), (1, 25, "2027-01-07T09:59:59Z", "7.5"));
        let offer = |store: &str, price: &str| serde_json::json!({"storeID":store,"title":"Z","savings":"50.1","salePrice":price,"normalPrice":"9","dealID":"d","steamAppID":"7","thumb":"https://t"});
        let c = shark(&serde_json::json!([offer("3", "4.00"), offer("25", "3.50"), offer("15", "3.50")]));
        assert_eq!((c.len(), c[0].store), (1, "epic"));
        assert_eq!(giveaways(&serde_json::json!([{"title":"Memoria (GOG) Giveaway","platforms":"PC, GOG","worth":"$19.99","end_date":"2026-12-28 23:59:00","image":"i","open_giveaway_url":"u"}]))[0].name, "Memoria");
    }
}
