/// Wraps a message for the deck: a binary WebSocket frame, masked with zeros.
pub fn encode_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x82];
    if payload.len() <= 125 {
        out.push(0x80 | payload.len() as u8);
    } else {
        out.push(0xFF);
        out.extend((payload.len() as u64).to_be_bytes());
    }
    out.extend([0; 4]);
    out.extend(payload);
    out
}

/// Turns the deck's byte stream back into messages, however the reads split it.
#[derive(Default)]
pub struct Reassembler {
    buffer: Vec<u8>,
}

impl Reassembler {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend(bytes);
    }

    pub fn next_payload(&mut self) -> Option<Vec<u8>> {
        // Every deck frame is binary and unmasked with a small payload. Skip
        // anything else, so noise on the line cannot stall the stream.
        let start = self.buffer.iter().position(|b| *b == 0x82).unwrap_or(self.buffer.len());
        self.buffer.drain(..start);
        let len = *self.buffer.get(1)? as usize;
        if len > 125 {
            self.buffer.remove(0);
            return self.next_payload();
        }
        if self.buffer.len() < 2 + len {
            return None;
        }
        Some(self.buffer.drain(..2 + len).skip(2).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_small_and_large_payloads() {
        assert_eq!(encode_frame(&[4, 9, 1, 5]), [0x82, 0x84, 0, 0, 0, 0, 4, 9, 1, 5]);
        let large = encode_frame(&[0xAB; 200]);
        assert_eq!(large[..14], [0x82, 0xFF, 0, 0, 0, 0, 0, 0, 0, 200, 0, 0, 0, 0]);
        assert_eq!(large.len(), 214);
    }

    #[test]
    fn reassembles_noise_split_and_joined_frames() {
        let mut r = Reassembler::default();
        r.push(&[0x00, 0x82, 0xFF, 0x82, 3, 1]);
        assert_eq!(r.next_payload(), None);
        r.push(&[2, 3, 0x82, 1, 9]);
        assert_eq!(r.next_payload(), Some(vec![1, 2, 3]));
        assert_eq!(r.next_payload(), Some(vec![9]));
        assert_eq!(r.next_payload(), None);
    }
}
