use std::{fmt, io};

use pcap_file::{
    DataLink, PcapError,
    pcap::PcapReader,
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
    #[cfg(windows)]
    pub capture_unix_us: u128,
    pub nanos: u128,
    pub direction: Direction,
    pub bytes: Vec<u8>,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.3} ms {}",
            self.nanos as f64 / 1_000_000.0,
            self.direction
        )?;
        for byte in &self.bytes {
            write!(f, " {byte:02X}")?;
        }
        Ok(())
    }
}

struct Decoder {
    bus: Option<u16>,
    address: u16,
    origin: Option<u128>,
}

impl Decoder {
    fn new(bus: Option<u16>, address: u16) -> Self {
        Self {
            bus,
            address,
            origin: None,
        }
    }

    fn decode(
        &mut self,
        packet: &[u8],
        original_len: u32,
        timestamp: u128,
    ) -> Result<Option<Event>, PcapError> {
        let start = *self.origin.get_or_insert(timestamp);
        if packet.len() < original_len as usize {
            return Err(PcapError::InvalidField("Truncated USBPcap packet"));
        }
        Ok(
            uart_data(packet, self.bus, self.address)?.map(|(direction, bytes)| Event {
                #[cfg(windows)]
                capture_unix_us: timestamp / 1_000,
                nanos: timestamp.saturating_sub(start),
                direction,
                bytes,
            }),
        )
    }
}

pub fn read(recording: &[u8], bus: u16, address: u16) -> Result<Vec<Event>, PcapError> {
    let (mut remaining, mut parser) = PcapNgParser::new(recording)?;
    let mut decoder = Decoder::new(Some(bus), address);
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
        if let Some(event) = decoder.decode(&packet.data, packet.original_len, timestamp)? {
            events.push(event);
        }
    }
    if decoder.origin.is_none() {
        return Err(PcapError::InvalidField("No USBPcap packets"));
    }
    Ok(events)
}

pub fn read_live(
    input: impl io::Read,
    bus: Option<u16>,
    address: u16,
    mut emit: impl FnMut(Event) -> io::Result<()>,
) -> Result<(), PcapError> {
    let mut reader = PcapReader::new(input)?;
    if reader.header().datalink != DataLink::USBPCAP {
        return Err(PcapError::InvalidField("Expected a USBPcap .pcap stream"));
    }
    let mut decoder = Decoder::new(bus, address);
    while let Some(packet) = reader.next_packet() {
        let packet = packet?;
        if let Some(event) =
            decoder.decode(&packet.data, packet.orig_len, packet.timestamp.as_nanos())?
        {
            emit(event).map_err(PcapError::IoError)?;
        }
    }
    Ok(())
}

fn uart_data(
    packet: &[u8],
    bus: Option<u16>,
    address: u16,
) -> Result<Option<(Direction, Vec<u8>)>, PcapError> {
    let truncated = || PcapError::InvalidField("Truncated USBPcap header or payload");
    let header = packet.get(..27).ok_or_else(truncated)?;
    if header[22] != 3
        || bus.is_some_and(|bus| header[17..19] != bus.to_le_bytes())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_from_the_selected_interface_without_a_bus_argument() {
        let recording = include_bytes!("../tests/fixtures/ft232r-a0.pcap");
        let mut events = Vec::new();
        read_live(&recording[..], None, 1, |event| {
            events.push(event.direction);
            Ok(())
        })
        .unwrap();
        assert!(matches!(events.as_slice(), [Direction::Tx, Direction::Rx]));
    }
}
