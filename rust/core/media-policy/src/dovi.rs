//! Dolby Vision profiles 8.1, 8.4 and 10.1: one RPU (reference processing
//! unit) per frame, as the HEVC NAL unit of type 62 that ends the access unit
//! (profile 8), or in an AV1 ITU-T T.35 metadata OBU before the frame (profile
//! 10). Profile 8.1 is an HDR10 stream (HEVC Main10, PQ, BT.2020), profile 8.4
//! an HLG one (HEVC Main10, ARIB STD-B67, BT.2020) and profile 10.1 an AV1 HDR10
//! one (AV1 Main10, PQ, BT.2020), each with an RPU beside every frame, so a
//! decoder without Dolby Vision plays the same bytes as HDR10 or HLG.
//!
//! A profile 8.1 or 10.1 RPU maps the base layer onto itself (an identity
//! polynomial: the picture is the Dolby Vision signal); both carry the same RPU
//! bytes, only the carriage differs. A profile 8.4 RPU maps the HLG base
//! layer onto the PQ Dolby Vision signal with a fixed reshaping (polynomial
//! luma, MMR chroma) for a 1000-nit source display, the HLG reference peak.
//! Both carry the standard PQ display-management matrices and three CM v2.9
//! extension blocks: L1 (the frame's minimum, average and maximum PQ of
//! maxRGB), L2 (neutral trims for the target display) and L6 (the stream's
//! static HDR10 metadata).
//!
//! Syntax, default values, the L1 limits and the 8.4 reshaping follow the
//! `dolby_vision` crate of dovi_tool (quietvoid/dovi_tool, crate 3.4.0 at tag
//! libdovi-3.4.0: `rpu/rpu_data_header.rs`, `rpu/rpu_data_mapping.rs`,
//! `rpu/vdr_dm_data.rs`, `rpu/profiles/profile81.rs`,
//! `rpu/profiles/profile84.rs`, `rpu/extension_metadata/blocks`), Copyright
//! (c) 2026 quietvoid, MIT. FFmpeg's `libavcodec/dovi_rpudec.c` reads the same
//! syntax. The AV1 carriage (the T.35 header and the EMDF container around the
//! RPU) follows the same crate's `av1/mod.rs` and `av1/emdf.rs`, and FFmpeg's
//! `libavcodec/dovi_rpuenc.c` (`FF_DOVI_WRAP_T35`) writes the same bytes.
use crate::bitstream::rbsp::Writer as Bits;
use crate::hdr::Metadata;
use crate::hdr_dynamic::{FrameStats, Smoothed, av1_t35_obu, escape, nits_to_pq};

/// HEVC NAL unit type 62 (unspecified), layer 0, TemporalId 0.
const NAL_HEADER: [u8; 2] = [62 << 1, 0x01];
const RPU_PREFIX: u8 = 0x19;
const RPU_FINAL_BYTE: u8 = 0x80;
/// The T.35 header of a profile 10 RPU: country US (0xB5), provider Dolby
/// (0x003B), provider-oriented code 0x00000800.
const AV1_T35_HEADER: [u8; 7] = [0xB5, 0x00, 0x3B, 0x00, 0x00, 0x08, 0x00];

/// L1 limits of CM v2.9, as dovi_tool clamps measured statistics.
const L1_MIN_PQ_MAX: u16 = 12;
const L1_MAX_PQ_MIN: u16 = 2081;
const L1_AVG_PQ_MIN: u16 = 819;
const PQ12_MAX: u16 = 4095;
/// The average a frame without a measurement gets when the stream names no
/// MaxFALL: HDR reference white (ITU-R BT.2408).
const REFERENCE_WHITE_NITS: f32 = 203.;
/// Neutral L2 trims (no change for the target display).
const L2_NEUTRAL: u16 = 2048;
/// The source display diagonal in inches, as profile 8.1 RPUs carry it.
const SOURCE_DIAGONAL: u16 = 42;

/// YCbCr to RGB (BT.2020, limited range) and RGB to LMS, in the 16-bit fixed
/// point of profile 8.1's display-management data.
const YCC_TO_RGB: [i16; 9] = [9574, 0, 13802, 9574, -1540, -5348, 9574, 17610, 0];
const YCC_TO_RGB_OFFSETS: [u32; 3] = [16_777_216, 134_217_728, 134_217_728];
/// The same for a full-range base layer (BT.2020 non-constant luminance, Kr
/// 0.2627, Kb 0.0593), with dovi_tool's full-range profile 5 offsets.
const YCC_TO_RGB_FULL: [i16; 9] = [8192, 0, 12080, 8192, -1348, -4681, 8192, 15412, 0];
const YCC_TO_RGB_FULL_OFFSETS: [u32; 3] = [0, 134_217_728, 134_217_728];
const RGB_TO_LMS: [i16; 9] = [7222, 8771, 390, 2654, 12430, 1300, 0, 422, 15962];

/// The profiles: 8.1 over an HDR10 base layer and 8.4 over an HLG one on
/// HEVC, 10.1 over an HDR10 base layer on AV1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    #[default]
    P81,
    P84,
    P101,
}

/// The profile 8.4 source display (dovi_tool's `Profile84::dm_data`): 0.005 to
/// 1000 nits in 12-bit PQ, the HLG reference display.
const P84_SOURCE_MIN_PQ: u16 = 62;
const P84_SOURCE_MAX_PQ: u16 = 3079;

/// The RPU profile a negotiated stream carries: HDR HEVC whose client picked
/// Dolby Vision 8.1 or 8.4, or HDR AV1 whose client picked 10.1
/// (`x-rl-video[0].hdrFormat`). Stock clients pick no format, so their streams
/// stay byte for byte HDR10.
pub fn negotiated(stream: &crate::rtsp::Negotiated) -> Option<Profile> {
    use rubylight_protocol::hdr;
    if !stream.hdr {
        return None;
    }
    match (stream.codec, stream.hdr_format) {
        (1, hdr::DV_81) => Some(Profile::P81),
        (1, hdr::DV_84) => Some(Profile::P84),
        (2, hdr::DV_101) => Some(Profile::P101),
        _ => None,
    }
}

/// A PQ signal value (0..=1) as the 12-bit code RPUs carry.
pub fn pq12(pq: f32) -> u16 {
    if pq.is_nan() {
        return 0;
    }
    (pq.clamp(0., 1.) * f32::from(PQ12_MAX)).round() as u16
}

fn nits_pq12(nits: f32) -> u16 {
    pq12(nits_to_pq(nits))
}

/// One frame's L1 block: minimum, average and maximum PQ of maxRGB, 12 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level1 {
    pub min_pq: u16,
    pub avg_pq: u16,
    pub max_pq: u16,
}

impl Level1 {
    /// Within CM v2.9's limits: the minimum at most 12, the maximum at least
    /// 2081 (100 nits), the average from 819 to just below the maximum.
    pub fn clamped(min_pq: u16, avg_pq: u16, max_pq: u16) -> Self {
        let max_pq = max_pq.clamp(L1_MAX_PQ_MIN, PQ12_MAX);
        Self {
            min_pq: min_pq.min(L1_MIN_PQ_MAX),
            avg_pq: avg_pq.clamp(L1_AVG_PQ_MIN, max_pq - 1),
            max_pq,
        }
    }

    /// From one frame's statistics; `None` for invalid ones.
    pub fn from_stats(stats: &FrameStats) -> Option<Self> {
        stats
            .is_valid()
            .then(|| Self::clamped(pq12(stats.min_pq), pq12(stats.mean_pq), pq12(stats.max_pq)))
    }

    /// For frames without a measurement: the stream's MaxCLL as the maximum
    /// (else the mastering peak), its MaxFALL as the average (else reference
    /// white), and the mastering minimum.
    pub fn from_static(metadata: &Metadata) -> Self {
        let max = if metadata.max_cll > 0 {
            metadata.max_cll
        } else {
            metadata.maximum_nits
        };
        let avg = if metadata.max_fall > 0 {
            f32::from(metadata.max_fall)
        } else {
            REFERENCE_WHITE_NITS
        };
        Self::clamped(
            nits_pq12(f32::from(metadata.minimum) / 10_000.),
            nits_pq12(avg),
            nits_pq12(f32::from(max)),
        )
    }
}

/// Everything one frame's RPU says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub level1: Level1,
    /// The target display peak of the L2 trims.
    pub target_nits: u16,
    /// The stream's static HDR10 metadata: the source display and L6.
    pub metadata: Metadata,
    /// The frame starts a scene: the client's display management does not
    /// carry its temporal filtering across it.
    pub scene_refresh: bool,
    pub profile: Profile,
    /// The base layer is full range; profile 8.1 only, the others ignore it.
    pub full_range: bool,
}

impl Frame {
    /// The RPU payload: prefix, header, mapping, display-management data,
    /// CRC-32 and the final byte, before emulation prevention.
    pub fn rpu(&self) -> Vec<u8> {
        let mut bits = Bits::with_capacity_prefix(256, &[RPU_PREFIX]);
        header(&mut bits);
        match self.profile {
            Profile::P81 | Profile::P101 => mapping(&mut bits),
            Profile::P84 => mapping_84(&mut bits),
        }
        self.dm_data(&mut bits);
        bits.align();
        let crc = crc32_mpeg2(&bits.as_bytes()[1..]);
        let bytes = bits.bytes_mut();
        bytes.extend_from_slice(&crc.to_be_bytes());
        bytes.push(RPU_FINAL_BYTE);
        bits.into_bytes()
    }

    /// The RPU as an Annex B NAL unit (four-byte start code, type 62), with
    /// emulation prevention: what goes after the frame's last VCL NAL unit.
    pub fn nal(&self) -> Vec<u8> {
        let rpu = self.rpu();
        let mut nal = Vec::with_capacity(rpu.len() + rpu.len() / 64 + 6);
        nal.extend_from_slice(&[0, 0, 0, 1]);
        nal.extend_from_slice(&NAL_HEADER);
        escape(&rpu, &mut nal);
        nal
    }

    /// The RPU as an AV1 metadata OBU (ITU-T T.35, with a size field): the
    /// RPU without its prefix byte in an EMDF container after Dolby's T.35
    /// header, padded with one bits to a whole byte. What goes before the
    /// frame's first frame OBU.
    pub fn obu(&self) -> Vec<u8> {
        let rpu = self.rpu();
        let payload = &rpu[1..];
        let mut bits =
            Bits::with_capacity_prefix(AV1_T35_HEADER.len() + payload.len() + 16, &AV1_T35_HEADER);
        bits.put(2, 0); // emdf_version
        bits.put(3, 6); // key_id
        bits.put(5, 31); // emdf_payload_id: 31 and an extension
        bits.variable(5, 225); // emdf_payload_id 256, the Dolby Vision RPU
        bits.put(1, 0); // smploffste
        bits.put(1, 0); // duratione
        bits.put(1, 0); // groupide
        bits.put(1, 0); // codecdatae
        bits.put(1, 1); // discard_unknown_payload
        bits.variable(8, payload.len() as u64); // emdf_payload_size
        bits.put_bytes(payload);
        bits.put(5, 0); // emdf_payload_id: the end of the payloads
        bits.put(2, 1); // protection_length_primary
        bits.put(2, 0); // protection_length_secondary
        bits.put(8, 0); // protection_bits_primary
        while !bits.byte_aligned() {
            bits.put(1, 1);
        }
        av1_t35_obu(bits.as_bytes())
    }

    /// The RPU in its profile's carriage: [`Frame::nal`] for profile 8,
    /// [`Frame::obu`] for profile 10.
    pub fn unit(&self) -> Vec<u8> {
        match self.profile {
            Profile::P81 | Profile::P84 => self.nal(),
            Profile::P101 => self.obu(),
        }
    }

    fn is_full_range(&self) -> bool {
        self.full_range && matches!(self.profile, Profile::P81 | Profile::P101)
    }

    fn dm_data(&self, bits: &mut Bits) {
        let metadata = &self.metadata;
        bits.ue(0); // affected_dm_metadata_id
        bits.ue(0); // current_dm_metadata_id
        bits.ue(u32::from(self.scene_refresh));
        let (matrix, offsets) = if self.is_full_range() {
            (YCC_TO_RGB_FULL, YCC_TO_RGB_FULL_OFFSETS)
        } else {
            (YCC_TO_RGB, YCC_TO_RGB_OFFSETS)
        };
        for coefficient in matrix {
            bits.signed(16, coefficient.into());
        }
        for offset in offsets {
            bits.put(32, offset.into());
        }
        for coefficient in RGB_TO_LMS {
            bits.signed(16, coefficient.into());
        }
        bits.put(16, 65535); // signal_eotf: PQ
        bits.put(16, 0); // signal_eotf_param0
        bits.put(16, 0); // signal_eotf_param1
        bits.put(32, 0); // signal_eotf_param2
        bits.put(5, 12); // signal_bit_depth
        bits.put(2, 0); // signal_color_space: YCbCr
        bits.put(2, 0); // signal_chroma_format: 4:2:0
        bits.put(2, 1); // signal_full_range_flag
        let (source_min_pq, source_max_pq) = match self.profile {
            Profile::P81 | Profile::P101 => (
                nits_pq12(f32::from(metadata.minimum) / 10_000.),
                nits_pq12(f32::from(metadata.maximum_nits)),
            ),
            Profile::P84 => (P84_SOURCE_MIN_PQ, P84_SOURCE_MAX_PQ),
        };
        bits.put(12, source_min_pq.into());
        bits.put(12, source_max_pq.into());
        bits.put(10, SOURCE_DIAGONAL.into());

        // CM v2.9 extension blocks, in level order.
        bits.ue(3); // num_ext_blocks
        bits.align(); // dm_alignment_zero_bit
        let l1 = self.level1;
        extension_block(bits, 1, 5, |bits| {
            bits.put(12, l1.min_pq.into());
            bits.put(12, l1.max_pq.into());
            bits.put(12, l1.avg_pq.into());
        });
        let target_pq = nits_pq12(f32::from(self.target_nits.max(1)));
        extension_block(bits, 2, 11, |bits| {
            bits.put(12, target_pq.into());
            for _ in 0..5 {
                // trim slope, offset, power, chroma weight, saturation gain
                bits.put(12, L2_NEUTRAL.into());
            }
            bits.signed(13, L2_NEUTRAL.into()); // ms_weight
        });
        extension_block(bits, 6, 8, |bits| {
            bits.put(16, metadata.maximum_nits.min(10_000).into());
            bits.put(16, metadata.minimum.min(10_000).into());
            bits.put(16, metadata.max_cll.min(10_000).into());
            bits.put(16, metadata.max_fall.min(10_000).into());
        });
    }
}

/// rpu_data_header for profile 8: one 10-bit base layer, no enhancement
/// layer (residual disabled), display-management data present.
fn header(bits: &mut Bits) {
    bits.put(6, 2); // rpu_type
    bits.put(11, 18); // rpu_format
    bits.put(4, 1); // vdr_rpu_profile
    bits.put(4, 0); // vdr_rpu_level
    bits.put(1, 1); // vdr_seq_info_present_flag
    bits.put(1, 0); // chroma_resampling_explicit_filter_flag
    bits.put(2, 0); // coefficient_data_type: fixed point
    bits.ue(COEFFICIENT_LOG2_DENOM.into());
    bits.put(2, 1); // vdr_rpu_normalized_idc
    // bl_video_full_range_flag: 0 for a full-range base layer too, whose range the
    // ycc_to_rgb matrix and offsets carry, as streams in the field do.
    bits.put(1, 0); // bl_video_full_range_flag
    bits.ue(2); // bl_bit_depth_minus8
    bits.ue(2); // el_bit_depth_minus8, ext_mapping_idc 0
    bits.ue(4); // vdr_bit_depth_minus8
    bits.put(1, 0); // spatial_resampling_filter_flag
    bits.put(3, 0); // reserved_zero_3bits
    bits.put(1, 0); // el_spatial_resampling_filter_flag
    bits.put(1, 1); // disable_residual_flag
    bits.put(1, 1); // vdr_dm_metadata_present_flag
    bits.put(1, 0); // use_prev_vdr_rpu_flag
}

const COEFFICIENT_LOG2_DENOM: u8 = 23;
const BL_BIT_DEPTH: u32 = 10;

/// rpu_data_mapping: per component one piece over the whole 10-bit range,
/// the first-order polynomial 0 + 1x.
fn mapping(bits: &mut Bits) {
    bits.ue(0); // vdr_rpu_id
    bits.ue(0); // mapping_color_space
    bits.ue(0); // mapping_chroma_format_idc
    for _ in 0..3 {
        bits.ue(0); // num_pivots_minus2
        bits.put(BL_BIT_DEPTH, 0);
        bits.put(BL_BIT_DEPTH, (1 << BL_BIT_DEPTH) - 1);
    }
    bits.ue(0); // num_x_partitions_minus1
    bits.ue(0); // num_y_partitions_minus1
    for _ in 0..3 {
        bits.ue(0); // mapping_idc: polynomial
        bits.ue(0); // poly_order_minus1
        bits.put(1, 0); // linear_interp_flag
        for coefficient in [0, 1] {
            bits.se(coefficient); // poly_coef_int
            bits.put(COEFFICIENT_LOG2_DENOM.into(), 0); // poly_coef
        }
    }
}

/// Profile 8.4's luma reshaping: eight second-order pieces between these
/// pivots (each the distance from the one before), and their coefficients as
/// integer and 23-bit fractional parts.
const P84_LUMA_PIVOTS: [u64; 9] = [63, 69, 230, 256, 256, 37, 16, 8, 7];
const P84_LUMA_INT: [[i64; 3]; 8] = [
    [-1, 1, -3],
    [-1, 1, -2],
    [0, 0, -1],
    [0, 0, 0],
    [0, -2, 1],
    [6, -14, 8],
    [13, -30, 16],
    [28, -62, 34],
];
const P84_LUMA: [[u64; 3]; 8] = [
    [7978928, 8332855, 4889184],
    [8269552, 5186604, 3909327],
    [1317527, 5338528, 7440486],
    [2119979, 2065496, 2288524],
    [7982780, 5409990, 1585336],
    [3460436, 3197328, 615464],
    [3921968, 6820672, 5546752],
    [1947392, 1244640, 6094272],
];

/// One chroma component of profile 8.4: a third-order MMR (multivariate
/// multiple regression) over the whole range, as a constant and three orders
/// of seven coefficients, integer and 23-bit fractional parts.
struct Mmr {
    constant_int: i64,
    constant: u64,
    coefficient_int: [[i64; 7]; 3],
    coefficient: [[u64; 7]; 3],
}

const P84_CHROMA: [Mmr; 2] = [
    Mmr {
        constant_int: 1,
        constant: 1150183,
        coefficient_int: [
            [-1, -2, -5, 2, 5, 9, -12],
            [-1, -1, 3, -1, -5, -12, 18],
            [-1, 0, -2, 0, 2, 7, -19],
        ],
        coefficient: [
            [87355, 6228986, 642500, 1023296, 6569512, 5128216, 4317296],
            [
                8299905, 5819931, 2324124, 7273546, 1562484, 3679480, 6357360,
            ],
            [8172981, 3261951, 5970055, 927142, 3525840, 5110348, 6236848],
        ],
    },
    Mmr {
        constant_int: -2,
        constant: 6266112,
        coefficient_int: [
            [4, 0, 5, -2, -8, -1, 1],
            [-4, -1, -6, 1, 12, 0, -4],
            [1, 0, 2, -1, -8, -1, 4],
        ],
        coefficient: [
            [193104, 5369128, 2553116, 8009648, 2772020, 3122453, 2961581],
            [6769788, 2565605, 7864496, 4777288, 649616, 7036536, 1666406],
            [406265, 2901521, 2680224, 146340, 1008052, 4366810, 5080852],
        ],
    },
];

/// rpu_data_mapping of profile 8.4: the HLG base layer reshaped onto the PQ
/// signal, polynomial luma and MMR chroma (dovi_tool's
/// `Profile84::rpu_data_mapping`).
fn mapping_84(bits: &mut Bits) {
    let denominator = u32::from(COEFFICIENT_LOG2_DENOM);
    bits.ue(0); // vdr_rpu_id
    bits.ue(0); // mapping_color_space
    bits.ue(0); // mapping_chroma_format_idc
    bits.ue(P84_LUMA_PIVOTS.len() as u32 - 2); // num_pivots_minus2
    for pivot in P84_LUMA_PIVOTS {
        bits.put(BL_BIT_DEPTH, pivot);
    }
    for _ in &P84_CHROMA {
        bits.ue(0); // num_pivots_minus2
        bits.put(BL_BIT_DEPTH, 0);
        bits.put(BL_BIT_DEPTH, (1 << BL_BIT_DEPTH) - 1);
    }
    bits.ue(0); // num_x_partitions_minus1
    bits.ue(0); // num_y_partitions_minus1
    for (integers, fractions) in P84_LUMA_INT.iter().zip(&P84_LUMA) {
        bits.ue(0); // mapping_idc: polynomial
        bits.ue(1); // poly_order_minus1
        for (&integer, &fraction) in integers.iter().zip(fractions) {
            bits.se(integer); // poly_coef_int
            bits.put(denominator, fraction); // poly_coef
        }
    }
    for mmr in &P84_CHROMA {
        bits.ue(1); // mapping_idc: MMR
        bits.put(2, 2); // mmr_order_minus1
        bits.se(mmr.constant_int);
        bits.put(denominator, mmr.constant);
        for (integers, fractions) in mmr.coefficient_int.iter().zip(&mmr.coefficient) {
            for (&integer, &fraction) in integers.iter().zip(fractions) {
                bits.se(integer); // mmr_coef_int
                bits.put(denominator, fraction); // mmr_coef
            }
        }
    }
}

/// One extension block of `length` bytes, zero-padded after `payload`.
fn extension_block(bits: &mut Bits, level: u8, length: u64, payload: impl FnOnce(&mut Bits)) {
    bits.ue64(length);
    bits.put(8, level.into());
    let start = bits.position();
    payload(bits);
    let used = bits.position() - start;
    debug_assert!(used <= length * 8, "L{level} uses {used} bits");
    bits.put_zeros((length * 8 - used) as usize); // ext_dm_alignment_zero_bit
}

const CRC32_MPEG2_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// CRC-32/MPEG-2 (polynomial 0x04C11DB7, initial value all ones, unreflected,
/// no final XOR), which RPUs carry over everything after their prefix byte.
pub fn crc32_mpeg2(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc = (crc << 8) ^ CRC32_MPEG2_TABLE[((crc >> 24) ^ u32::from(byte)) as usize];
    }
    crc
}

/// One stream's RPUs: every frame gets one, from the newest smoothed
/// statistics, or from the static metadata before the first (and on a
/// stream without statistics).
#[derive(Clone, Debug)]
pub struct Writer {
    profile: Profile,
    full_range: bool,
    metadata: Metadata,
    target_nits: u16,
    measured: Option<Level1>,
    /// The next frame starts a scene: the first one, and after a cut.
    refresh: bool,
}

impl Writer {
    /// Profile 8.1 RPUs; [`Writer::with_profile`] picks 8.4 or 10.1.
    pub fn new(target_nits: u16) -> Self {
        Self {
            profile: Profile::P81,
            full_range: false,
            metadata: Metadata::default(),
            target_nits,
            measured: None,
            refresh: true,
        }
    }

    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }

    /// RPUs for a full-range base layer (profiles 8.1 and 10.1; profile 8.4 uses
    /// fixed limited-range HLG reshaping).
    pub fn with_full_range(mut self, full_range: bool) -> Self {
        self.full_range = full_range;
        self
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    pub fn target_nits(&self) -> u16 {
        self.target_nits
    }

    pub fn set_target_nits(&mut self, nits: u16) {
        self.target_nits = nits;
    }

    /// The stream's static HDR10 metadata, for the source display and L6.
    pub fn set_metadata(&mut self, metadata: Metadata) {
        self.metadata = metadata;
    }

    /// One smoothed analysis sample ([`crate::hdr_dynamic::Writer::sample`]).
    pub fn sample(&mut self, smoothed: &Smoothed) {
        if let Some(level1) = Level1::from_stats(&smoothed.stats) {
            self.measured = Some(level1);
            self.refresh |= smoothed.scene_cut;
        }
    }

    /// Whether frames carry measured L1 statistics yet.
    pub fn measured(&self) -> bool {
        self.measured.is_some()
    }

    /// The measurements ended: frames go back to the static light levels,
    /// from a new scene.
    pub fn forget_measurements(&mut self) {
        if self.measured.take().is_some() {
            self.refresh = true;
        }
    }

    /// What the next frame's RPU says. A keyframe refreshes the scene too, so
    /// a client that starts there does not filter against what it never saw.
    pub fn frame(&mut self, keyframe: bool) -> Frame {
        let frame = Frame {
            level1: self
                .measured
                .unwrap_or_else(|| Level1::from_static(&self.metadata)),
            target_nits: self.target_nits,
            metadata: self.metadata,
            scene_refresh: self.refresh || keyframe,
            profile: self.profile,
            full_range: self.full_range,
        };
        self.refresh = false;
        frame
    }
}

#[cfg(test)]
mod tests;
