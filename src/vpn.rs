//! Vlastní šifrovaná síť, přes kterou se telefon dostane k počítači i mimo domov. Luna ji
//! nezřizuje, jen pozná, že běží, a řekne telefonu, na jaké adrese v ní počítač je.

use std::{
    net::Ipv4Addr,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Sítě, které si uživatel zakládá sám. Firemní VPN sem nepatří, v ní jsou i cizí zařízení.
const OWN: [&str; 4] = ["tailscale", "wireguard", "zerotier", "netbird"];

/// Síťová karta: jak se jmenuje a jakou má adresu.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub name: String,
    pub address: Ipv4Addr,
}

/// Rozsah, ze kterého Tailscale a podobné sítě dávají adresy. Na internetu nevede nikam.
pub fn is_shared(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && (64..128).contains(&second)
}

fn own(cards: Vec<Card>) -> Option<Card> {
    cards.into_iter().find(|card| {
        let name = card.name.to_lowercase();
        (card.address.is_private() || is_shared(card.address))
            && OWN.iter().any(|n| name.contains(n))
    })
}

/// Karta vlastní sítě, když zrovna běží.
pub fn find() -> Option<Card> {
    #[cfg(windows)]
    return own(win::cards());
    #[cfg(not(windows))]
    return own(Vec::new());
}

/// Totéž pro okno, které se překresluje pořád dokola.
pub fn seen() -> Option<Card> {
    static LAST: Mutex<Option<(Instant, Option<Card>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last
        .as_ref()
        .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(5))
    {
        *last = Some((Instant::now(), find()));
    }
    last.as_ref().and_then(|(_, card)| card.clone())
}

#[cfg(windows)]
mod win {
    use std::{net::Ipv4Addr, ptr::null_mut};

    use windows_sys::Win32::{
        Foundation::ERROR_BUFFER_OVERFLOW,
        NetworkManagement::{
            IpHelper::{
                GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
                GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };

    use super::Card;

    /// Připojené síťové karty s adresou IPv4.
    pub fn cards() -> Vec<Card> {
        let skip = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 32 * 1024u32;
        let mut found = Vec::new();
        for _ in 0..3 {
            // Seznam obsahuje ukazatele, proto osm bajtů na položku.
            let mut buffer = vec![0u64; size.div_ceil(8) as usize];
            let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            // SAFETY: `size` je velikost paměti, na kterou `first` ukazuje.
            let code = unsafe {
                GetAdaptersAddresses(u32::from(AF_INET), skip, null_mut(), first, &mut size)
            };
            if code == ERROR_BUFFER_OVERFLOW {
                continue;
            }
            if code != 0 {
                break;
            }
            // SAFETY: seznam vyplnil systém, leží celý v `buffer` a končí nulovým ukazatelem.
            unsafe {
                let mut at = first.cast_const();
                while let Some(card) = at.as_ref() {
                    at = card.Next;
                    let address = card.FirstUnicastAddress.as_ref();
                    let socket = address.map(|a| a.Address.lpSockaddr);
                    let socket = socket.filter(|s| !s.is_null() && (**s).sa_family == AF_INET);
                    if let Some(socket) = socket
                        && card.OperStatus == IfOperStatusUp
                    {
                        let raw = (*socket.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
                        found.push(Card {
                            name: format!("{} {}", text(card.FriendlyName), text(card.Description)),
                            address: Ipv4Addr::from(raw.to_ne_bytes()),
                        });
                    }
                }
            }
            break;
        }
        found
    }

    /// # Safety
    /// `from` musí být nulový, nebo ukazovat na text ukončený nulou.
    unsafe fn text(from: *const u16) -> String {
        if from.is_null() {
            return String::new();
        }
        // SAFETY: čte se jen po ukončovací nulu.
        unsafe {
            let length = (0..).take_while(|i| *from.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(from, length))
        }
    }

    #[cfg(test)]
    #[test]
    fn cards_of_this_computer_are_read() {
        for card in cards() {
            assert!(!card.name.trim().is_empty() && !card.address.is_unspecified());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_network_counts() {
        let card = |name: &str, address: &str| Card {
            name: name.into(),
            address: address.parse().unwrap(),
        };
        let lan = card("Ethernet Realtek", "192.168.1.5");
        let company = card("Firma Cisco AnyConnect", "10.20.0.4");
        let proxy = card("Zscaler", "100.64.0.1");
        let own_one = card("Tailscale Tailscale Tunnel", "100.101.7.8");
        let all = vec![lan.clone(), company.clone(), proxy.clone(), own_one.clone()];
        assert_eq!(own(all), Some(own_one));
        assert_eq!(own(vec![lan, company, proxy]), None);
        let wire = card("domov WireGuard Tunnel", "10.8.0.2");
        assert_eq!(own(vec![wire.clone()]), Some(wire));
        assert_eq!(own(vec![card("wireguard", "8.8.8.8")]), None);
        assert!(!is_shared("100.128.0.1".parse().unwrap()));
        assert!(!is_shared("100.63.0.1".parse().unwrap()));
    }
}
