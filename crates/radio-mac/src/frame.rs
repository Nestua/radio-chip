//! What a receiver reads of a MAC frame first (IEEE 802.11-2020 §9.2, §9.3): whether the frame
//! check sequence holds, and the header's type and addresses.

/// CRC-32 of IEEE 802.3, G(x) = x³² + x²⁶ + x²³ + x²² + x¹⁶ + x¹² + x¹¹ + x¹⁰ + x⁸ + x⁷ + x⁵ +
/// x⁴ + x² + x + 1, preset to ones and complemented (§9.2.4.8). Octets go in low bit first,
/// as they are transmitted, so the register is kept reflected.
pub fn crc32(octets: &[u8]) -> u32 {
    !octets.iter().fold(u32::MAX, |crc, &o| {
        (0..8).fold(crc ^ u32::from(o), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// The FCS field that follows `octets`, in transmission order.
pub fn fcs(octets: &[u8]) -> [u8; 4] {
    crc32(octets).to_le_bytes()
}

/// The frame without its FCS when the FCS holds; `None` when it does not or there is none.
pub fn check(psdu: &[u8]) -> Option<&[u8]> {
    let (body, tail) = psdu.split_last_chunk::<4>()?;
    (fcs(body) == *tail).then_some(body)
}

/// The fields at the start of a frame that every type has or that name the stations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Type, 0…3: management, control, data, extension (Table 9-1).
    pub kind: u8,
    /// Subtype, 0…15.
    pub subtype: u8,
    /// The Retry bit: a retransmission.
    pub retry: bool,
    /// The Protected Frame bit: the body is encrypted.
    pub protected: bool,
    /// The Duration/ID field as it stands.
    pub duration: u16,
    /// Receiver address (Address 1).
    pub ra: [u8; 6],
    /// Transmitter address (Address 2); `None` in a CTS and an Ack, which have none.
    pub ta: Option<[u8; 6]>,
}

impl Header {
    /// Reads a frame's header; `None` for a protocol version other than 0 or a frame too short
    /// for its addresses.
    pub fn parse(frame: &[u8]) -> Option<Self> {
        let (&[fc0, fc1, d0, d1], rest) = frame.split_first_chunk::<4>()?;
        if fc0 & 3 != 0 {
            return None;
        }
        let (kind, subtype) = ((fc0 >> 2) & 3, fc0 >> 4);
        let (&ra, rest) = rest.split_first_chunk::<6>()?;
        // §9.3.1.3 and §9.3.1.4: the CTS and the Ack stop at the receiver address.
        let ta = if kind == 1 && matches!(subtype, 12 | 13) {
            None
        } else {
            Some(*rest.first_chunk::<6>()?)
        };
        Some(Self {
            kind,
            subtype,
            retry: fc1 & 0x08 != 0,
            protected: fc1 & 0x40 != 0,
            duration: u16::from_le_bytes([d0, d1]),
            ra,
            ta,
        })
    }

    /// The name of the type and subtype (Table 9-1) for the common ones, else of the type.
    pub fn name(&self) -> &'static str {
        match (self.kind, self.subtype) {
            (0, 0) => "association request",
            (0, 1) => "association response",
            (0, 4) => "probe request",
            (0, 5) => "probe response",
            (0, 8) => "beacon",
            (0, 10) => "disassociation",
            (0, 11) => "authentication",
            (0, 12) => "deauthentication",
            (0, 13) => "action",
            (0, _) => "management",
            (1, 8) => "block ack request",
            (1, 9) => "block ack",
            (1, 11) => "RTS",
            (1, 12) => "CTS",
            (1, 13) => "ack",
            (1, _) => "control",
            (2, 0) => "data",
            (2, 4) => "null",
            (2, 8) => "QoS data",
            (2, 12) => "QoS null",
            (2, _) => "data (other)",
            _ => "extension",
        }
    }
}
