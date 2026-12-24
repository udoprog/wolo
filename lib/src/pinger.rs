use core::ffi::{c_int, c_void};
use core::fmt;
use core::mem::{size_of, zeroed};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use core::ptr;
use core::sync::atomic::AtomicU16;

use std::io;
use std::net::{SocketAddr, SocketAddrV4, SocketAddrV6};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::Ordering;

use tokio::io::unix::AsyncFd;
use tokio::io::{Interest, Ready};

use crate::Buffer;
use crate::error::{Error, ErrorKind};
use crate::icmp;

/// How many times a call is repeated after failing with an error which might
/// have been left on the socket by an earlier ping.
const MAX_RETRIES: usize = 3;

macro_rules! rt {
    ($e:expr) => {{
        let n = $e;

        if n != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }};
}

/// The response to a ping.
#[derive(Debug)]
#[non_exhaustive]
pub struct Response {
    pub outcome: Outcome,
    pub code: u8,
    pub source: IpAddr,
    pub dest: IpAddr,
    pub identifier: u16,
    pub sequence: u16,
    pub checksum: u16,
    pub expected_checksum: u16,
}

struct ErrorPayload {
    outcome: Option<Outcome>,
    code: u8,
}

/// The queues of a socket that messages are received from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Queue {
    /// ICMP errors sent in reply to a ping.
    Error,
    /// Replies to a ping.
    Normal,
}

impl Queue {
    fn flags(self) -> c_int {
        match self {
            Queue::Error => libc::MSG_ERRQUEUE,
            Queue::Normal => 0,
        }
    }

    fn ready(self) -> Ready {
        match self {
            Queue::Error => Ready::ERROR | Ready::PRIORITY,
            Queue::Normal => Ready::READABLE,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Outcome {
    /// The type of an ICMPv4 message.
    V4(icmp::v4::Type),
    /// The type of an ICMPv6 message.
    V6(icmp::v6::Type),
}

impl Outcome {
    /// Returns true if the outcome is an echo reply.
    pub fn is_echo_reply(&self) -> bool {
        match self {
            Outcome::V4(ty) => *ty == icmp::v4::Type::ECHO_REPLY,
            Outcome::V6(ty) => *ty == icmp::v6::Type::ECHO_REPLY,
        }
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::V4(ty) => ty.fmt(f),
            Outcome::V6(ty) => ty.fmt(f),
        }
    }
}

/// A helper structure for sending and handling pings.
pub struct Pinger {
    socket: AsyncFd<OwnedFd>,
    seq: AtomicU16,
}

impl Pinger {
    /// Construct a ICMPv4 pinger.
    pub fn v4() -> Result<Self, Error> {
        Self::_inner(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
    }

    /// Construct a ICMPv6 pinger.
    pub fn v6() -> Result<Self, Error> {
        Self::_inner(SocketAddr::V6(SocketAddrV6::new(
            Ipv6Addr::UNSPECIFIED,
            0,
            0,
            0,
        )))
    }

    fn _inner(addr: SocketAddr) -> Result<Self, Error> {
        let (domain, protocol, level, recv_err, packet_info) = match addr {
            SocketAddr::V4(..) => (
                libc::AF_INET,
                libc::IPPROTO_ICMP,
                libc::SOL_IP,
                libc::IP_RECVERR,
                libc::IP_PKTINFO,
            ),
            SocketAddr::V6(..) => (
                libc::AF_INET6,
                libc::IPPROTO_ICMPV6,
                libc::SOL_IPV6,
                libc::IPV6_RECVERR,
                libc::IPV6_RECVPKTINFO,
            ),
        };

        let socket = unsafe {
            let fd = libc::socket(domain, libc::SOCK_DGRAM, protocol);

            if fd < 0 {
                return Err(Error::new(ErrorKind::Socket(io::Error::last_os_error())));
            }

            OwnedFd::from_raw_fd(fd)
        };

        unsafe {
            let (addr, addr_len) = to_sockaddr(addr);

            rt!(libc::bind(
                socket.as_raw_fd(),
                &addr as *const _ as *const libc::sockaddr,
                addr_len,
            ))
            .map_err(ErrorKind::Bind)?;
        }

        set_nonblocking(&socket).map_err(ErrorKind::SetNonblocking)?;
        set_recv_err(&socket, level, recv_err).map_err(ErrorKind::SetRecvErr)?;
        set_packet_info(&socket, level, packet_info).map_err(ErrorKind::SetPacketInfo)?;

        // SAFETY: `OwnedFd` keeps the descriptor open until the `AsyncFd` is dropped.
        let socket =
            unsafe { AsyncFd::register(socket) }.map_err(|e| ErrorKind::AsyncFd(e.into()))?;

        Ok(Self {
            socket,
            seq: AtomicU16::new(0),
        })
    }

    /// Send a ping, failing if there is no room for it in the send buffer.
    ///
    /// To receive the response, call [`recv`](Self::recv).
    pub fn ping(&self, buf: &mut Buffer, dest: IpAddr, data: &[u8]) -> Result<u16, Error> {
        match dest {
            IpAddr::V4(..) => self.ping_v4(buf, dest, data),
            IpAddr::V6(..) => self.ping_v6(buf, dest, data),
        }
    }

    fn next_seq(&self) -> u16 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }

    fn ping_v4(&self, buf: &mut Buffer, dest: IpAddr, data: &[u8]) -> Result<u16, Error> {
        let sequence = self.next_seq();

        // NOTE: Checksum is calculated by the kernel for ICMPv4
        let mut header = icmp::v4::Header::ZEROED;
        header.ty = icmp::v4::Type::ECHO_REQUEST;
        header.set_sequence(sequence);

        buf.clear();
        buf.extend_from_slice(header.as_bytes());
        buf.extend_from_slice(data);

        self.send_to(buf.as_bytes(), dest)?;
        Ok(sequence)
    }

    fn ping_v6(&self, buf: &mut Buffer, dest: IpAddr, data: &[u8]) -> Result<u16, Error> {
        let sequence = self.next_seq();

        // NOTE: Checksum is calculated by the kernel for ICMPv6
        let mut header = icmp::v6::Header::ZEROED;
        header.ty = icmp::v6::Type::ECHO_REQUEST;
        header.set_sequence(sequence);

        buf.clear();
        buf.extend_from_slice(header.as_bytes());
        buf.extend_from_slice(data);

        self.send_to(buf.as_bytes(), dest)?;
        Ok(sequence)
    }

    /// This does not wait for room in the send buffer, which pings to hosts that
    /// are down can fill for seconds. Neither would tokio, once an ICMP error has
    /// been received: it then considers the socket closed for writing, which it
    /// treats as always being ready.
    fn send_to(&self, buf: &[u8], dest: IpAddr) -> Result<usize, Error> {
        let (addr, addr_len) = to_sockaddr(SocketAddr::new(dest, 0));

        let n = retry_pending(|| {
            // SAFETY: Both pointers are valid for the lengths they are passed with.
            let n = unsafe {
                libc::sendto(
                    self.socket.as_raw_fd(),
                    buf.as_ptr().cast::<c_void>(),
                    buf.len(),
                    0,
                    (&raw const addr).cast::<libc::sockaddr>(),
                    addr_len,
                )
            };

            if n < 0 {
                return Err(io::Error::last_os_error());
            }

            Ok(n as usize)
        });

        Ok(n.map_err(ErrorKind::SendTo)?)
    }

    unsafe fn recv_from(
        fd: RawFd,
        buf: &mut Buffer,
        error: &mut ErrorPayload,
        dest: &mut Option<IpAddr>,
        flags: c_int,
    ) -> io::Result<SocketAddr> {
        unsafe {
            let mut msghdr = zeroed::<libc::msghdr>();

            let uninit = buf.as_uninit_mut();

            let mut iov = libc::iovec {
                iov_base: uninit.as_mut_ptr().cast(),
                iov_len: uninit.len(),
            };

            msghdr.msg_iov = &mut iov;
            msghdr.msg_iovlen = 1;

            let mut control = Buffer::new();

            let uninit = control.as_uninit_mut();
            msghdr.msg_control = uninit.as_mut_ptr().cast();
            msghdr.msg_controllen = uninit.len();

            let mut sock_addr = zeroed::<libc::sockaddr_storage>();
            msghdr.msg_name = (&mut sock_addr as *mut libc::sockaddr_storage).cast();
            msghdr.msg_namelen = size_of::<libc::sockaddr_storage>() as libc::socklen_t;

            let n = libc::recvmsg(fd, &mut msghdr, flags);

            if n < 0 {
                let err = io::Error::last_os_error();
                return Err(err);
            }

            let mut cur = libc::CMSG_FIRSTHDR(&msghdr);

            while let Some(cmsg) = cur.as_mut() {
                match (cmsg.cmsg_level, cmsg.cmsg_type) {
                    (libc::SOL_IP, libc::IP_RECVERR) => {
                        let data = &*libc::CMSG_DATA(cmsg)
                            .cast_const()
                            .cast::<libc::sock_extended_err>();
                        let ty = icmp::v4::Type::new(data.ee_type as u8);
                        error.outcome = Some(Outcome::V4(ty));
                        error.code = data.ee_code;
                    }
                    (libc::SOL_IPV6, libc::IPV6_RECVERR) => {
                        let data = &*libc::CMSG_DATA(cmsg)
                            .cast_const()
                            .cast::<libc::sock_extended_err>();
                        let ty = icmp::v6::Type::new(data.ee_type as u8);
                        error.outcome = Some(Outcome::V6(ty));
                        error.code = data.ee_code;
                    }
                    (libc::SOL_IP, libc::IP_PKTINFO) => {
                        let data = &*libc::CMSG_DATA(cmsg)
                            .cast_const()
                            .cast::<libc::in_pktinfo>();

                        dest.replace(IpAddr::V4(Ipv4Addr::from_bits(
                            data.ipi_addr.s_addr.to_be(),
                        )));
                    }
                    (libc::SOL_IPV6, libc::IPV6_PKTINFO) => {
                        let data = &*libc::CMSG_DATA(cmsg)
                            .cast_const()
                            .cast::<libc::in6_pktinfo>();

                        dest.replace(IpAddr::V6(Ipv6Addr::from_octets(data.ipi6_addr.s6_addr)));
                    }
                    (level, ty) => {
                        tracing::debug!(level, ty, "Unhandled control message");
                    }
                }

                cur = libc::CMSG_NXTHDR(&msghdr, cmsg);
            }

            // The kernel has written `n` bytes to the start of `uninit`.
            buf.advance(n as usize);
            from_sockaddr(&sock_addr)
        }
    }

    /// Receive the response to a ping, or an ICMP error sent in reply to one.
    ///
    /// The remaining bytes of `buf` are the payload the ping was sent with.
    pub async fn recv(&self, buf: &mut Buffer) -> Result<Response, Error> {
        const INTEREST: Interest = Interest::READABLE
            .add(Interest::ERROR)
            .add(Interest::PRIORITY);

        buf.clear();

        let mut error = ErrorPayload {
            outcome: None,
            code: 0,
        };

        let mut dest = None;

        let (queue, source) = loop {
            let mut ready = self
                .socket
                .ready(INTEREST)
                .await
                .map_err(ErrorKind::RecvFromReady)?;

            let fd = ready.get_ref().as_raw_fd();

            let received = receive_next(
                |queue| unsafe { Self::recv_from(fd, buf, &mut error, &mut dest, queue.flags()) },
                |queue| ready.clear_ready_matching(queue.ready()),
            );

            if let Some(received) = received.map_err(ErrorKind::RecvFrom)? {
                break received;
            }
        };

        let Some(dest) = dest else {
            return Err(Error::new(ErrorKind::RecvMissingDestinationAddress));
        };

        if queue == Queue::Normal {
            let checksum = match (&dest, &source) {
                (IpAddr::V6(dest), SocketAddr::V6(addr)) => {
                    icmp::v6::checksum(dest, addr.ip(), buf.as_bytes())
                }
                _ => icmp::v4::checksum(buf.as_bytes()),
            };

            Self::decode_response(buf, source.ip(), dest, checksum)
        } else {
            let Some(outcome) = error.outcome else {
                return Err(Error::new(ErrorKind::RecvErrorMissingOutcome));
            };

            Self::decode_error(buf, source.ip(), dest, outcome, error.code)
        }
    }

    /// Decode the ping that an ICMP error was sent in reply to.
    fn decode_error(
        buf: &mut Buffer,
        source: IpAddr,
        dest: IpAddr,
        outcome: Outcome,
        code: u8,
    ) -> Result<Response, Error> {
        let ping = Self::decode_response(buf, source, dest, 0)?;

        Ok(Response {
            outcome,
            code,
            checksum: 0,
            ..ping
        })
    }

    fn decode_response(
        buf: &mut Buffer,
        source: IpAddr,
        dest: IpAddr,
        expected_checksum: u16,
    ) -> Result<Response, Error> {
        let outcome;
        let code;
        let checksum;
        let identifier;
        let sequence;

        match source {
            IpAddr::V4(..) => {
                let header = buf.read::<icmp::v4::Header>()?;

                outcome = Outcome::V4(header.ty);
                code = header.code;
                checksum = header.checksum();
                identifier = header.identifier();
                sequence = header.sequence();
            }
            IpAddr::V6(..) => {
                let header = buf.read::<icmp::v6::Header>()?;
                outcome = Outcome::V6(header.ty);
                code = header.code;
                checksum = header.checksum();
                identifier = header.identifier();
                sequence = header.sequence();
            }
        }

        Ok(Response {
            outcome,
            code,
            source,
            dest,
            identifier,
            sequence,
            checksum,
            expected_checksum,
        })
    }
}

/// Repeat `send` while it fails with what might be a pending error.
///
/// An ICMP error sent in reply to one ping fails the next call on the socket,
/// whichever host that is for, and is cleared by it. The error number does not
/// tell it apart from a failure of the call itself, but only the latter repeats.
fn retry_pending<T>(mut send: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut retries = 0;

    loop {
        match send() {
            Err(e) if e.kind() != io::ErrorKind::WouldBlock && retries < MAX_RETRIES => {
                retries += 1;
            }
            result => return result,
        }
    }
}

/// Receive one message, preferring the error queue.
///
/// Calls `drained` for each queue that is found to be empty, and returns `None`
/// once both are.
fn receive_next<T>(
    mut receive: impl FnMut(Queue) -> io::Result<T>,
    mut drained: impl FnMut(Queue),
) -> io::Result<Option<(Queue, T)>> {
    let mut retries = 0;

    loop {
        match receive(Queue::Error) {
            Ok(value) => return Ok(Some((Queue::Error, value))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => drained(Queue::Error),
            Err(e) => return Err(e),
        }

        match receive(Queue::Normal) {
            Ok(value) => return Ok(Some((Queue::Normal, value))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                drained(Queue::Normal);
                return Ok(None);
            }
            // A pending error, whose message has reached the error queue since
            // that was read.
            Err(e) if e.raw_os_error().is_some() && retries < MAX_RETRIES => {
                retries += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn to_sockaddr(addr: SocketAddr) -> (libc::sockaddr_storage, libc::socklen_t) {
    const {
        assert!(size_of::<libc::sockaddr_storage>() >= size_of::<libc::sockaddr_in>());
        assert!(size_of::<libc::sockaddr_storage>() >= size_of::<libc::sockaddr_in6>());
    }

    // SAFETY: All zeroes is a valid `sockaddr_storage`, which is large enough and
    // aligned for the address of any family.
    unsafe {
        let mut storage = zeroed::<libc::sockaddr_storage>();
        let ptr = &raw mut storage;

        let addr_len = match addr {
            SocketAddr::V4(a) => {
                ptr.cast::<libc::sockaddr_in>().write(libc::sockaddr_in {
                    sin_family: libc::AF_INET as libc::sa_family_t,
                    sin_port: a.port().to_be(),
                    sin_addr: libc::in_addr {
                        s_addr: a.ip().to_bits().to_be(),
                    },
                    sin_zero: [0; 8],
                });

                size_of::<libc::sockaddr_in>()
            }
            SocketAddr::V6(a) => {
                ptr.cast::<libc::sockaddr_in6>().write(libc::sockaddr_in6 {
                    sin6_family: libc::AF_INET6 as libc::sa_family_t,
                    sin6_port: a.port().to_be(),
                    sin6_flowinfo: 0,
                    sin6_addr: libc::in6_addr {
                        s6_addr: a.ip().octets(),
                    },
                    sin6_scope_id: a.scope_id(),
                });

                size_of::<libc::sockaddr_in6>()
            }
        };

        (storage, addr_len as libc::socklen_t)
    }
}

unsafe fn from_sockaddr(addr: *const libc::sockaddr_storage) -> io::Result<SocketAddr> {
    // SAFETY: We are assuming the storage is initialized.
    unsafe {
        let family = ptr::addr_of!((*addr.cast::<libc::sockaddr>()).sa_family).read();

        match family as c_int {
            libc::AF_INET => {
                let addr_in = &*(addr as *const libc::sockaddr).cast::<libc::sockaddr_in>();

                let ip = Ipv4Addr::from(u32::from_be(addr_in.sin_addr.s_addr));
                let port = u16::from_be(addr_in.sin_port);

                Ok(SocketAddr::V4(SocketAddrV4::new(ip, port)))
            }
            libc::AF_INET6 => {
                let addr = &*(addr as *const libc::sockaddr).cast::<libc::sockaddr_in6>();

                let ip = Ipv6Addr::from(addr.sin6_addr.s6_addr);
                let port = u16::from_be(addr.sin6_port);

                Ok(SocketAddr::V6(SocketAddrV6::new(
                    ip,
                    port,
                    addr.sin6_flowinfo,
                    addr.sin6_scope_id,
                )))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported address family",
            )),
        }
    }
}

fn set_nonblocking(socket: &OwnedFd) -> io::Result<()> {
    unsafe {
        let flags = libc::fcntl(socket.as_raw_fd(), libc::F_GETFL, 0);

        if flags < 0 {
            return Err(io::Error::last_os_error());
        }

        rt!(libc::fcntl(
            socket.as_raw_fd(),
            libc::F_SETFL,
            flags | libc::O_NONBLOCK
        ))
    }
}

fn set_recv_err(socket: &OwnedFd, level: c_int, recv_err: i32) -> io::Result<()> {
    unsafe {
        let on: c_int = 1;

        rt!(libc::setsockopt(
            socket.as_raw_fd(),
            level,
            recv_err,
            (&on as *const c_int).cast(),
            size_of::<c_int>() as libc::socklen_t,
        ))
    }
}

fn set_packet_info(socket: &OwnedFd, level: c_int, packet_info: c_int) -> io::Result<()> {
    unsafe {
        let on: c_int = 1;

        rt!(libc::setsockopt(
            socket.as_raw_fd(),
            level,
            packet_info,
            (&on as *const c_int).cast(),
            size_of::<c_int>() as libc::socklen_t,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::VecDeque;

    fn errno(code: c_int) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    #[test]
    fn socket_addresses_are_fully_initialized() {
        for addr in ["10.0.0.1:0", "[fd00::1%2]:7"] {
            let addr = addr.parse::<SocketAddr>().unwrap();
            let (storage, _) = to_sockaddr(addr);

            // SAFETY: The storage is initialized, which Miri checks here.
            let bytes = unsafe {
                (&raw const storage)
                    .cast::<[u8; size_of::<libc::sockaddr_storage>()]>()
                    .read()
            };

            assert!(bytes.iter().any(|&b| b != 0));
            assert_eq!(unsafe { from_sockaddr(&storage) }.unwrap(), addr);
        }
    }

    #[test]
    fn error_has_the_sequence_of_its_ping() {
        let mut header = icmp::v4::Header::ZEROED;
        header.ty = icmp::v4::Type::ECHO_REQUEST;
        header.set_checksum(0x1234);
        header.set_sequence(7);

        let mut buf = Buffer::new();
        buf.extend_from_slice(header.as_bytes());
        buf.extend_from_slice(&[1, 2]);

        let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let outcome = Outcome::V4(icmp::v4::Type::UNREACHABLE);
        let response = Pinger::decode_error(&mut buf, ip, ip, outcome, 1).unwrap();

        assert_eq!(response.sequence, 7);
        assert_eq!(response.code, 1);
        assert_eq!(response.checksum, 0);
        assert!(matches!(
            response.outcome,
            Outcome::V4(icmp::v4::Type::UNREACHABLE)
        ));
        assert_eq!(buf.as_bytes(), [1, 2]);
    }

    #[test]
    fn send_again_after_pending_errors() {
        let mut results = VecDeque::from([
            Err(errno(libc::EHOSTUNREACH)),
            Err(errno(libc::ENETUNREACH)),
            Ok(16),
        ]);

        let result = retry_pending(|| results.pop_front().unwrap());
        assert_eq!(result.unwrap(), 16);
        assert!(results.is_empty());
    }

    #[test]
    fn send_reports_repeated_error() {
        let mut calls = 0;

        let result = retry_pending(|| {
            calls += 1;
            Err::<(), _>(errno(libc::ENETUNREACH))
        });

        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::ENETUNREACH));
        assert_eq!(calls, 1 + MAX_RETRIES);
    }

    #[test]
    fn send_does_not_retry_when_blocked() {
        let mut calls = 0;

        let result = retry_pending(|| {
            calls += 1;
            Err::<(), _>(errno(libc::EAGAIN))
        });

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert_eq!(calls, 1);
    }

    /// Receive from the given results, returning what was received and which
    /// queues were drained.
    fn receive(
        results: impl IntoIterator<Item = (Queue, io::Result<u32>)>,
    ) -> (io::Result<Option<(Queue, u32)>>, Vec<Queue>) {
        let mut results = results.into_iter();
        let mut drained = Vec::new();

        let result = receive_next(
            |queue| {
                let (expected, result) = results.next().unwrap();
                assert_eq!(queue, expected);
                result
            },
            |queue| drained.push(queue),
        );

        assert!(results.next().is_none());
        (result, drained)
    }

    #[test]
    fn receive_error_before_reply() {
        let (result, drained) = receive([(Queue::Error, Ok(1))]);
        assert_eq!(result.unwrap(), Some((Queue::Error, 1)));
        assert_eq!(drained, []);
    }

    #[test]
    fn receive_reply_keeps_queue_ready() {
        let (result, drained) = receive([
            (Queue::Error, Err(errno(libc::EAGAIN))),
            (Queue::Normal, Ok(1)),
        ]);

        assert_eq!(result.unwrap(), Some((Queue::Normal, 1)));
        assert_eq!(drained, [Queue::Error]);
    }

    #[test]
    fn receive_nothing_drains_both_queues() {
        let (result, drained) = receive([
            (Queue::Error, Err(errno(libc::EAGAIN))),
            (Queue::Normal, Err(errno(libc::EAGAIN))),
        ]);

        assert_eq!(result.unwrap(), None);
        assert_eq!(drained, [Queue::Error, Queue::Normal]);
    }

    #[test]
    fn receive_pending_error_reads_error_queue_again() {
        let (result, drained) = receive([
            (Queue::Error, Err(errno(libc::EAGAIN))),
            (Queue::Normal, Err(errno(libc::EHOSTUNREACH))),
            (Queue::Error, Ok(1)),
        ]);

        assert_eq!(result.unwrap(), Some((Queue::Error, 1)));
        assert_eq!(drained, [Queue::Error]);
    }

    #[test]
    fn receive_reports_repeated_error() {
        let (result, _) = receive((0..=MAX_RETRIES).flat_map(|_| {
            [
                (Queue::Error, Err(errno(libc::EAGAIN))),
                (Queue::Normal, Err(errno(libc::ENOMEM))),
            ]
        }));

        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::ENOMEM));
    }
}
