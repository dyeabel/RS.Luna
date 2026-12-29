//! Kdo se k Luně připojuje. Doma stačí klíč telefonu, z internetu se navíc hlídá, kdo klíče
//! jen zkouší nebo spojení drží naprázdno.

use std::{
    collections::HashMap,
    fmt, io,
    net::{IpAddr, Ipv6Addr},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use axum::{extract::connect_info::Connected, serve::IncomingStream};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf},
    sync::OwnedSemaphorePermit,
    time::Sleep,
};

use super::{Accepted, Phones};

/// Kolik špatných pokusů z jedné adresy se snese a na jak dlouho se pak zablokuje.
const WRONG: u8 = 5;
const BLOCKED: Duration = Duration::from_secs(15 * 60);
/// Do kdy musí spojení z internetu ukázat klíč.
const PATIENCE: Duration = Duration::from_secs(20);
/// Kolik adres se pamatuje.
const REMEMBERED: usize = 10_000;

/// Kolik spojení smí mít jedna adresa najednou. Telefonu jich stačí pár.
const AT_ONCE: usize = 12;
/// Jak často nejvýš se o zablokování píše. Zkoušet to může tisíc počítačů.
const REPORTED: Duration = Duration::from_secs(10 * 60);

/// Brzda pro ty, kdo z internetu zkoušejí klíče nebo zabírají místo.
#[derive(Default)]
pub struct Brake {
    seen: Mutex<HashMap<IpAddr, (u8, Instant)>>,
    open: Mutex<HashMap<IpAddr, usize>>,
    reported: Mutex<Option<Instant>>,
}

/// Jedno z míst, která adresa má. Uvolní se samo.
pub struct Seat(Phones, IpAddr);

impl Seat {
    pub fn take(phones: &Phones, ip: IpAddr) -> Option<Self> {
        let ip = network(ip);
        let mut open = phones.0.brake.open.lock().unwrap();
        let taken = open.entry(ip).or_default();
        if *taken >= AT_ONCE {
            return None;
        }
        *taken += 1;
        Some(Self(phones.clone(), ip))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut open = self.0.0.brake.open.lock().unwrap();
        if let Some(taken) = open.get_mut(&self.1) {
            *taken -= 1;
            if *taken == 0 {
                open.remove(&self.1);
            }
        }
    }
}

/// Kdo má IPv6, má jich miliardy. Počítá se celá jeho síť.
fn network(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 64 << 64).into(),
        ip => ip,
    }
}

impl Brake {
    pub fn is_blocked(&self, ip: IpAddr) -> bool {
        let seen = self.seen.lock().unwrap();
        seen.get(&network(ip))
            .is_some_and(|(wrong, at)| *wrong >= WRONG && at.elapsed() < BLOCKED)
    }

    /// Špatný pokus. O zablokování se napíše do okna.
    pub fn count(&self, ip: IpAddr) {
        if !self.wrong(ip) {
            return;
        }
        let mut reported = self.reported.lock().unwrap();
        if reported.is_none_or(|at| at.elapsed() > REPORTED) {
            *reported = Some(Instant::now());
            crate::note!(
                "z adresy {ip} se někdo z internetu dobýval k telefonu, na čtvrt hodiny je zablokovaná";
                "someone from the internet at {ip} tried to break into the phone connection, the address is blocked for a quarter of an hour"
            );
        }
    }

    /// Vrátí, jestli se tím adresa právě zablokovala.
    fn wrong(&self, ip: IpAddr) -> bool {
        let mut seen = self.seen.lock().unwrap();
        seen.retain(|_, (_, at)| at.elapsed() < BLOCKED);
        if seen.len() >= REMEMBERED {
            seen.clear();
        }
        let (wrong, at) = seen.entry(network(ip)).or_insert((0, Instant::now()));
        *wrong = wrong.saturating_add(1);
        *at = Instant::now();
        *wrong == WRONG
    }

    fn right(&self, ip: IpAddr) {
        self.seen.lock().unwrap().remove(&network(ip));
    }
}

/// Druhá strana spojení.
#[derive(Clone)]
pub struct Visitor(Option<Arc<Away>>);

struct Away {
    ip: IpAddr,
    phones: Phones,
    /// Ukázal platný klíč.
    trusted: AtomicBool,
}

impl fmt::Debug for Visitor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(away) => write!(f, "z internetu {}", away.ip),
            None => write!(f, "z domova"),
        }
    }
}

impl Visitor {
    pub fn home() -> Self {
        Self(None)
    }

    pub fn away(ip: IpAddr, phones: Phones) -> Self {
        Self(Some(Arc::new(Away {
            ip,
            phones,
            trusted: AtomicBool::new(false),
        })))
    }

    pub fn is_away(&self) -> bool {
        self.0.is_some()
    }

    /// Doma se nic nepočítá, tam by se brzda obrátila proti vlastnímu telefonu.
    pub fn showed_key(&self, right: bool) {
        let Some(away) = &self.0 else {
            return;
        };
        let brake = &away.phones.0.brake;
        if !right {
            brake.count(away.ip);
        // Dlouhé spojení posílá požadavků hodně, jednou stačí.
        } else if !away.trusted.swap(true, Ordering::Relaxed) {
            brake.right(away.ip);
        }
    }
}

impl Connected<IncomingStream<'_, Accepted>> for Visitor {
    fn connect_info(stream: IncomingStream<'_, Accepted>) -> Self {
        stream.remote_addr().clone()
    }
}

/// Spojení, které se z internetu zavře, když do chvíle neukáže klíč.
pub struct Door<S> {
    stream: S,
    limit: Option<(Pin<Box<Sleep>>, Visitor)>,
    over: bool,
    _place: Option<(OwnedSemaphorePermit, Seat)>,
}

impl<S> Door<S> {
    pub fn home(stream: S) -> Self {
        Self {
            stream,
            limit: None,
            over: false,
            _place: None,
        }
    }

    pub fn away(stream: S, visitor: &Visitor, place: (OwnedSemaphorePermit, Seat)) -> Self {
        Self {
            stream,
            limit: Some((Box::pin(tokio::time::sleep(PATIENCE)), visitor.clone())),
            over: false,
            _place: Some(place),
        }
    }

    /// Došla trpělivost?
    fn is_over(&mut self, cx: &mut Context<'_>) -> bool {
        if self.over {
            return true;
        }
        let Some((sleep, visitor)) = &mut self.limit else {
            return false;
        };
        let away = visitor.0.as_ref();
        if away.is_none_or(|a| a.trusted.load(Ordering::Relaxed)) {
            self.limit = None;
            return false;
        }
        if sleep.as_mut().poll(cx).is_pending() {
            return false;
        }
        visitor.showed_key(false);
        // Podruhé už se to nepočítá a uspané hodiny se znovu ptát nesmí.
        self.over = true;
        true
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Door<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.is_over(cx) {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Door<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.is_over(cx) {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// Tailscale před spojení napíše řádek se skutečnou adresou (PROXY protocol, verze 1).
/// Čte se po bajtu, za řádkem už začíná šifrování.
pub async fn source(stream: &mut (impl AsyncRead + Unpin)) -> Option<IpAddr> {
    let mut line = Vec::new();
    while !line.ends_with(b"\r\n") {
        if line.len() >= 107 {
            return None;
        }
        line.push(stream.read_u8().await.ok()?);
    }
    let line = String::from_utf8(line).ok()?;
    let mut words = line.trim_end().split(' ');
    let known = words.next() == Some("PROXY") && matches!(words.next(), Some("TCP4" | "TCP6"));
    known.then(|| words.next()?.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn real_address_is_read() {
        let mut stream = &b"PROXY TCP4 203.0.113.9 100.97.41.120 5000 443\r\n\x16\x03"[..];
        let ip = source(&mut stream).await;
        assert_eq!(ip, Some("203.0.113.9".parse().unwrap()));
        assert_eq!(stream, b"\x16\x03");
        let six = source(&mut &b"PROXY TCP6 2001:db8::5 ::1 5000 443\r\n"[..]).await;
        assert_eq!(six, Some("2001:db8::5".parse().unwrap()));
        for wrong in [
            "\x16\x03\x01",
            "PROXY UNKNOWN\r\n",
            "PROXY TCP4 x y 1 2\r\n",
        ] {
            assert_eq!(source(&mut wrong.as_bytes()).await, None);
        }
        assert_eq!(source(&mut "x".repeat(500).as_bytes()).await, None);
    }

    #[test]
    fn guessing_gets_blocked_and_others_do_not() {
        let brake = Brake::default();
        let [bad, good] = ["203.0.113.9", "203.0.113.10"].map(|ip| ip.parse().unwrap());
        for turn in 1..=WRONG {
            assert!(!brake.is_blocked(bad));
            assert_eq!(brake.wrong(bad), turn == WRONG);
        }
        assert!(brake.is_blocked(bad) && !brake.is_blocked(good));
        // Kdo se jen spletl a pak ukázal správný klíč, začíná od nuly.
        brake.wrong(good);
        brake.right(good);
        assert!((1..WRONG).all(|_| !brake.wrong(good)));
        // U IPv6 nepomůže měnit konec adresy.
        for end in 0..WRONG {
            brake.wrong(format!("2001:db8:1:2::{end}").parse().unwrap());
        }
        assert!(brake.is_blocked("2001:db8:1:2:ffff::1".parse().unwrap()));
        assert!(!brake.is_blocked("2001:db8:1:3::1".parse().unwrap()));
    }

    #[test]
    fn one_address_does_not_take_all_seats() {
        let phones = Phones::default();
        let [greedy, other] = ["203.0.113.9", "203.0.113.10"].map(|ip| ip.parse().unwrap());
        let mut seats: Vec<_> = (0..AT_ONCE)
            .map(|_| Seat::take(&phones, greedy).unwrap())
            .collect();
        assert!(Seat::take(&phones, greedy).is_none() && Seat::take(&phones, other).is_some());
        seats.pop();
        assert!(Seat::take(&phones, greedy).is_some());
        drop(seats);
        assert!(phones.0.brake.open.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn silent_visitor_is_shown_out() {
        let room = Arc::new(tokio::sync::Semaphore::new(1));
        let ip = "203.0.113.9".parse().unwrap();
        for key in [false, true] {
            let phones = Phones::default();
            let visitor = Visitor::away(ip, phones.clone());
            let (_other, stream) = tokio::io::duplex(8);
            let place = Arc::clone(&room).try_acquire_owned().unwrap();
            let place = (place, Seat::take(&phones, ip).unwrap());
            let mut door = Door::away(stream, &visitor, place);
            if key {
                visitor.showed_key(true);
            }
            let read = tokio::time::timeout(PATIENCE * 2, door.read_u8()).await;
            assert_eq!(read.is_ok(), !key);
        }
        // Zavřené spojení uvolní místo.
        assert_eq!(room.available_permits(), 1);
    }
}
