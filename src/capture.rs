use std::fmt;

use pcap_file::{
    DataLink, PcapError,
    pcapng::{
        PcapNgParser,
        blocks::{Block, interface_description::InterfaceDescriptionOption},
    },
};

pub enum Direction {
    Tx,
    Rx,
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tx => "TX",
            Self::Rx => "RX",
        })
    }
}

pub struct Event {
    pub nanos: u128,
    pub direction: Direction,
    pub bytes: Vec<u8>,
}

pub fn read(recording: &[u8], bus: u16, address: u16) -> Result<Vec<Event>, PcapError> {
    let (mut remaining, mut parser) = PcapNgParser::new(recording)?;
    let mut origin = None;
    let mut events = Vec::new();

    while !remaining.is_empty() {
        let (rest, block) = parser.next_block(remaining)?;
        remaining = rest;
        let packet = match block {
            Block::EnhancedPacket(packet) => packet,
            Block::SectionHeader(_) => return Err(PcapError::InvalidField("Multiple sections")),
            _ => continue,
        };
        let interface = parser
            .packet_interface(&packet)
            .ok_or(PcapError::InvalidField("Missing packet interface"))?;
        if interface.linktype != DataLink::USBPCAP {
            continue;
        }
        let resolution = interface.options.iter().find_map(|option| match option {
            InterfaceDescriptionOption::IfTsResol(value) => Some(*value),
            _ => None,
        });
        // pcap-file exposes the raw timestamp ticks in Duration's nanoseconds.
        let nanos_per_tick = match resolution {
            None | Some(6) => 1_000,
            Some(9) => 1,
            _ => return Err(PcapError::InvalidField("Unsupported timestamp resolution")),
        };
        let timestamp = packet.timestamp.as_nanos() * nanos_per_tick;
        let start = *origin.get_or_insert(timestamp);
        let nanos = timestamp.saturating_sub(start);
        if packet.data.len() < packet.original_len as usize {
            return Err(PcapError::InvalidField("Truncated USBPcap packet"));
        }
        if let Some((direction, bytes)) = uart_data(&packet.data, bus, address)? {
            events.push(Event {
                nanos,
                direction,
                bytes,
            });
        }
    }
    if origin.is_none() {
        return Err(PcapError::InvalidField("No USBPcap packets"));
    }
    Ok(events)
}

fn uart_data(
    packet: &[u8],
    bus: u16,
    address: u16,
) -> Result<Option<(Direction, Vec<u8>)>, PcapError> {
    let truncated = || PcapError::InvalidField("Truncated USBPcap header or payload");
    let header = packet.get(..27).ok_or_else(truncated)?;
    if header[22] != 3
        || header[17..19] != bus.to_le_bytes()
        || header[19..21] != address.to_le_bytes()
    {
        return Ok(None);
    }

    let completion = header[16] & 1 != 0;
    let direction = match (header[21], completion) {
        (0x02, false) => Direction::Tx,
        (0x81, true) if header[10..14] == [0; 4] => Direction::Rx,
        _ => return Ok(None),
    };
    let header_len = u16::from_le_bytes([header[0], header[1]]) as usize;
    let length = u32::from_le_bytes([header[23], header[24], header[25], header[26]]) as usize;
    let payload = packet
        .get(header_len..)
        .filter(|_| header_len >= header.len())
        .and_then(|tail| tail.get(..length))
        .ok_or_else(truncated)?;
    let bytes = match direction {
        Direction::Tx => payload.to_vec(),
        // FT232R prefixes each 64-byte USB IN packet with two status bytes.
        Direction::Rx => payload
            .chunks(64)
            .flat_map(|chunk| chunk.iter().skip(2).copied())
            .collect(),
    };
    Ok((!bytes.is_empty()).then_some((direction, bytes)))
}
