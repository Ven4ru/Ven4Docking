//! Minimal MPEG-TS muxer for one H.264 stream (Windows 10 path: OBS «Медиа» source reads
//! `http://127.0.0.1:<port>/camera/<number>.ts`). No re-encoding: the phone's Annex-B frames go into PES packets.

pub const PACKET: usize = 188;
pub const PID_PMT: u16 = 0x1000;
pub const PID_VIDEO: u16 = 0x100;
pub const STREAM_TYPE_H264: u8 = 0x1b;
const PROGRAM: u16 = 1;

/// CRC-32/MPEG-2 (PSI sections).
pub fn crc32_mpeg(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04c1_1db7 } else { crc << 1 };
        }
    }
    crc
}

#[derive(Default)]
pub struct Muxer {
    cc_pat: u8,
    cc_pmt: u8,
    cc_video: u8,
    /// PTS of the first frame is 0.5 s (90 kHz); later frames follow the phone's clock.
    base_us: Option<u64>,
}

fn section_packet(pid: u16, cc: &mut u8, section: &[u8], out: &mut Vec<u8>) {
    let mut p = [0xffu8; PACKET];
    p[0] = 0x47;
    p[1] = 0x40 | ((pid >> 8) as u8 & 0x1f);
    p[2] = pid as u8;
    p[3] = 0x10 | (*cc & 0x0f);
    *cc = cc.wrapping_add(1) & 0x0f;
    p[4] = 0; // pointer field
    p[5..5 + section.len()].copy_from_slice(section);
    out.extend_from_slice(&p);
}

fn with_crc(mut s: Vec<u8>) -> Vec<u8> {
    let c = crc32_mpeg(&s);
    s.extend_from_slice(&c.to_be_bytes());
    s
}

pub fn pat_section() -> Vec<u8> {
    // table 0, section_length = 13 (5 header + 4 program + 4 crc)
    with_crc(vec![0x00, 0xb0, 13, 0x00, 0x01, 0xc1, 0x00, 0x00, (PROGRAM >> 8) as u8, PROGRAM as u8, 0xe0 | (PID_PMT >> 8) as u8, PID_PMT as u8])
}

pub fn pmt_section() -> Vec<u8> {
    // section_length = 9 header bytes + 5 stream + 4 crc = 18
    with_crc(vec![
        0x02,
        0xb0,
        18,
        (PROGRAM >> 8) as u8,
        PROGRAM as u8,
        0xc1,
        0x00,
        0x00,
        0xe0 | (PID_VIDEO >> 8) as u8,
        PID_VIDEO as u8, // PCR PID
        0xf0,
        0x00, // program info length 0
        STREAM_TYPE_H264,
        0xe0 | (PID_VIDEO >> 8) as u8,
        PID_VIDEO as u8,
        0xf0,
        0x00,
    ])
}

fn pts_bytes(marker: u8, pts: u64) -> [u8; 5] {
    [
        (marker << 4) | (((pts >> 30) as u8 & 0x07) << 1) | 1,
        (pts >> 22) as u8,
        (((pts >> 15) as u8) << 1) | 1,
        (pts >> 7) as u8,
        ((pts as u8) << 1) | 1,
    ]
}

impl Muxer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tables(&mut self, out: &mut Vec<u8>) {
        section_packet(0, &mut self.cc_pat, &pat_section(), out);
        section_packet(PID_PMT, &mut self.cc_pmt, &pmt_section(), out);
    }

    /// Packs one access unit. Key frames are preceded by PAT/PMT and carry PCR + random access flag.
    /// An access unit delimiter is added when the frame has none (required for H.264 in TS).
    pub fn frame(&mut self, key: bool, time_us: u64, annexb: &[u8], out: &mut Vec<u8>) {
        if key {
            self.tables(out);
        }
        let base = *self.base_us.get_or_insert(time_us);
        let pts = (time_us.saturating_sub(base) * 9 / 100 + 45_000) & ((1u64 << 33) - 1);
        let has_aud = super::proto::nal_units(annexb).first().is_some_and(|n| !n.is_empty() && n[0] & 0x1f == 9);
        let mut pes = Vec::with_capacity(annexb.len() + 20);
        pes.extend_from_slice(&[0, 0, 1, 0xe0, 0, 0, 0x80, 0x80, 5]);
        pes.extend_from_slice(&pts_bytes(2, pts));
        if !has_aud {
            pes.extend_from_slice(&[0, 0, 0, 1, 0x09, 0xf0]);
        }
        pes.extend_from_slice(annexb);
        let pcr = pts.saturating_sub(9000); // PCR a little ahead of PTS
        let mut first = true;
        let mut rest: &[u8] = &pes;
        while !rest.is_empty() {
            let mut p = [0xffu8; PACKET];
            p[0] = 0x47;
            p[1] = (if first { 0x40 } else { 0 }) | ((PID_VIDEO >> 8) as u8 & 0x1f);
            p[2] = PID_VIDEO as u8;
            let mut af: Vec<u8> = Vec::new();
            if first {
                // adaptation field: flags + PCR
                let mut flags = 0x10u8; // PCR
                if key {
                    flags |= 0x40; // random access
                }
                af.push(flags);
                let b = pcr; // 33-bit base, extension 0
                af.extend_from_slice(&[(b >> 25) as u8, (b >> 17) as u8, (b >> 9) as u8, (b >> 1) as u8, (((b & 1) as u8) << 7) | 0x7e, 0]);
            }
            let room = if af.is_empty() { PACKET - 4 } else { PACKET - 5 - af.len() };
            let n = rest.len().min(room);
            let mut field: Option<Vec<u8>> = if af.is_empty() { None } else { Some(std::mem::take(&mut af)) };
            if n < room {
                // stuffing through the adaptation field (a lone length byte 0 when one byte is left)
                let total = PACKET - 5 - n;
                let mut a = field.take().unwrap_or_default();
                if total > 0 && a.is_empty() {
                    a.push(0x00);
                }
                a.resize(total, 0xff);
                field = Some(a);
            }
            let i = match &field {
                None => {
                    p[3] = 0x10 | (self.cc_video & 0x0f);
                    4
                }
                Some(a) => {
                    p[3] = 0x30 | (self.cc_video & 0x0f);
                    p[4] = a.len() as u8;
                    p[5..5 + a.len()].copy_from_slice(a);
                    5 + a.len()
                }
            };
            self.cc_video = self.cc_video.wrapping_add(1) & 0x0f;
            p[i..i + n].copy_from_slice(&rest[..n]);
            debug_assert_eq!(i + n, PACKET);
            out.extend_from_slice(&p);
            rest = &rest[n..];
            first = false;
        }
    }
}
