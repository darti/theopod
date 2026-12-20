//! A factory reset request stored across one digital-core reset.

/// Arbitrary nonzero word; unlike a reboot count, never small.
const MAGIC: u32 = 0x7E05_E7A5;

/// Encodes the request: the magic word and its complement.
#[must_use]
pub const fn encode_reset_request() -> [u32; 2] {
    [MAGIC, !MAGIC]
}

/// Whether `raw` holds exactly the encoded request.
///
/// Power-on garbage, a torn write and a reboot count read as no request.
#[must_use]
pub const fn is_reset_request(raw: [u32; 2]) -> bool {
    raw[0] == MAGIC && raw[1] == !MAGIC
}
