/// Maximum buffer size limit (1 GB) to prevent out-of-memory allocations.
pub const MAX_BUFFER_SIZE: usize = 1024 * 1024 * 1024;

/// Structured error code returned when parsing a new buffer size specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferSizeError {
    Empty,
    InvalidHexSize,
    InvalidHexNumber,
    ExceedsMaxLimit,
    MissingNumberBeforeUnit,
    InvalidNumber,
    Negative,
    Overflow,
}

impl std::fmt::Display for BufferSizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for BufferSizeError {}

/// Structured error code returned when parsing a single fill byte specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillByteError {
    InvalidBinary,
    InvalidHex,
    DecimalExceedsMax,
    InvalidFormat,
}

impl std::fmt::Display for FillByteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for FillByteError {}

/// Semantic classification of a fill byte for localized preview formatting in the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillByteKind {
    Null,
    Space,
    Tab,
    Lf,
    Cr,
    AllOnes,
    PrintableAscii(char),
    Other,
}

/// Classifies a byte for UI preview rendering.
pub fn classify_fill_byte(byte: u8) -> FillByteKind {
    match byte {
        0x00 => FillByteKind::Null,
        0x20 => FillByteKind::Space,
        0x09 => FillByteKind::Tab,
        0x0A => FillByteKind::Lf,
        0x0D => FillByteKind::Cr,
        0xFF => FillByteKind::AllOnes,
        b if b.is_ascii_graphic() => FillByteKind::PrintableAscii(b as char),
        _ => FillByteKind::Other,
    }
}

/// Parses user-provided size text into a byte count.
/// Supports plain numbers (`1024`), hex (`0x400`), and units (`1K`, `4KB`, `64KB`, `1MB`, `1.5MB`, `1GB`, etc.).
pub fn parse_buffer_size(input: &str) -> Result<usize, BufferSizeError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(BufferSizeError::Empty);
    }

    let lower = trimmed.to_ascii_lowercase();

    // Check for hex prefix (e.g. 0x1000)
    if let Some(hex_str) = lower.strip_prefix("0x") {
        let hex_clean = hex_str.replace('_', "");
        if hex_clean.is_empty() {
            return Err(BufferSizeError::InvalidHexSize);
        }
        let val = usize::from_str_radix(&hex_clean, 16).map_err(|_| BufferSizeError::InvalidHexNumber)?;
        if val > MAX_BUFFER_SIZE {
            return Err(BufferSizeError::ExceedsMaxLimit);
        }
        return Ok(val);
    }

    // Check for units
    let (num_str, multiplier) = if lower.ends_with("gib") || lower.ends_with("gb") {
        let end = if lower.ends_with("gib") { lower.len() - 3 } else { lower.len() - 2 };
        (&trimmed[..end], 1024 * 1024 * 1024)
    } else if lower.ends_with('g') {
        (&trimmed[..trimmed.len() - 1], 1024 * 1024 * 1024)
    } else if lower.ends_with("mib") || lower.ends_with("mb") {
        let end = if lower.ends_with("mib") { lower.len() - 3 } else { lower.len() - 2 };
        (&trimmed[..end], 1024 * 1024)
    } else if lower.ends_with('m') {
        (&trimmed[..trimmed.len() - 1], 1024 * 1024)
    } else if lower.ends_with("kib") || lower.ends_with("kb") {
        let end = if lower.ends_with("kib") { lower.len() - 3 } else { lower.len() - 2 };
        (&trimmed[..end], 1024)
    } else if lower.ends_with('k') {
        (&trimmed[..trimmed.len() - 1], 1024)
    } else if lower.ends_with('b') {
        (&trimmed[..trimmed.len() - 1], 1)
    } else {
        (trimmed, 1)
    };

    let num_clean = num_str.trim().replace('_', "");
    if num_clean.is_empty() {
        return Err(BufferSizeError::MissingNumberBeforeUnit);
    }

    // Allow float inputs for units (e.g. 1.5 MB)
    let bytes = if num_clean.contains('.') {
        let float_val = num_clean.parse::<f64>().map_err(|_| BufferSizeError::InvalidNumber)?;
        if float_val < 0.0 {
            return Err(BufferSizeError::Negative);
        }
        let total = float_val * (multiplier as f64);
        if total > (MAX_BUFFER_SIZE as f64) {
            return Err(BufferSizeError::ExceedsMaxLimit);
        }
        total as usize
    } else {
        let int_val = num_clean.parse::<usize>().map_err(|_| BufferSizeError::InvalidNumber)?;
        int_val.checked_mul(multiplier).ok_or(BufferSizeError::Overflow)?
    };

    if bytes > MAX_BUFFER_SIZE {
        return Err(BufferSizeError::ExceedsMaxLimit);
    }

    Ok(bytes)
}

/// Parses a fill byte specification into a `u8`.
/// Supports hex (`0x00`, `FF`, `0x20`), decimal (`0`..`255`), binary (`0b11110000`), or char (`' '`).
pub fn parse_fill_byte(input: &str) -> Result<u8, FillByteError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(0x00);
    }

    let lower = trimmed.to_ascii_lowercase();

    // Check single character in quotes (e.g. 'A' or ' ')
    if (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() == 3)
        || (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() == 3)
    {
        let ch = trimmed.as_bytes()[1];
        return Ok(ch);
    }

    // Check binary prefix (0b...)
    if let Some(bin_str) = lower.strip_prefix("0b") {
        let bin_clean = bin_str.replace('_', "");
        return u8::from_str_radix(&bin_clean, 2).map_err(|_| FillByteError::InvalidBinary);
    }

    // Check hex prefix (0x...)
    if let Some(hex_str) = lower.strip_prefix("0x") {
        let hex_clean = hex_str.replace('_', "");
        return u8::from_str_radix(&hex_clean, 16).map_err(|_| FillByteError::InvalidHex);
    }

    // Try decimal parse
    if let Ok(dec_val) = trimmed.parse::<u64>() {
        if dec_val <= 255 {
            return Ok(dec_val as u8);
        }
        return Err(FillByteError::DecimalExceedsMax);
    }

    // Try 1-2 char hex without prefix (e.g. FF, 00, aa, 20)
    if trimmed.len() <= 2
        && trimmed.chars().all(|c| c.is_ascii_hexdigit())
        && let Ok(hex_val) = u8::from_str_radix(trimmed, 16)
    {
        return Ok(hex_val);
    }

    Err(FillByteError::InvalidFormat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_buffer_size() {
        assert_eq!(parse_buffer_size("0").unwrap(), 0);
        assert_eq!(parse_buffer_size("1024").unwrap(), 1024);
        assert_eq!(parse_buffer_size("  256  ").unwrap(), 256);
        assert_eq!(parse_buffer_size("0x100").unwrap(), 256);
        assert_eq!(parse_buffer_size("0X1000").unwrap(), 4096);
        assert_eq!(parse_buffer_size("1K").unwrap(), 1024);
        assert_eq!(parse_buffer_size("1KB").unwrap(), 1024);
        assert_eq!(parse_buffer_size("4 kb").unwrap(), 4096);
        assert_eq!(parse_buffer_size("64KB").unwrap(), 65536);
        assert_eq!(parse_buffer_size("1MB").unwrap(), 1048576);
        assert_eq!(parse_buffer_size("1.5MB").unwrap(), 1572864);
        assert_eq!(parse_buffer_size("1GB").unwrap(), 1073741824);

        assert!(parse_buffer_size("").is_err());
        assert!(parse_buffer_size("abc").is_err());
        assert!(parse_buffer_size("2GB").is_err()); // Exceeds 1GB limit
        assert!(parse_buffer_size("-10").is_err());
    }

    #[test]
    fn test_parse_fill_byte() {
        assert_eq!(parse_fill_byte("").unwrap(), 0x00);
        assert_eq!(parse_fill_byte("0").unwrap(), 0x00);
        assert_eq!(parse_fill_byte("0x00").unwrap(), 0x00);
        assert_eq!(parse_fill_byte("0x20").unwrap(), 0x20);
        assert_eq!(parse_fill_byte("32").unwrap(), 0x20);
        assert_eq!(parse_fill_byte("0xFF").unwrap(), 0xFF);
        assert_eq!(parse_fill_byte("255").unwrap(), 0xFF);
        assert_eq!(parse_fill_byte("FF").unwrap(), 0xFF);
        assert_eq!(parse_fill_byte("ff").unwrap(), 0xFF);
        assert_eq!(parse_fill_byte("0xAA").unwrap(), 0xAA);
        assert_eq!(parse_fill_byte("aa").unwrap(), 0xAA);
        assert_eq!(parse_fill_byte("0b11110000").unwrap(), 0xF0);
        assert_eq!(parse_fill_byte("'A'").unwrap(), b'A');
        assert_eq!(parse_fill_byte("' '").unwrap(), b' ');

        assert!(parse_fill_byte("256").is_err());
        assert!(parse_fill_byte("0x100").is_err());
        assert!(parse_fill_byte("xyz").is_err());
    }

    #[test]
    fn test_classify_fill_byte() {
        assert_eq!(classify_fill_byte(0x00), FillByteKind::Null);
        assert_eq!(classify_fill_byte(0x20), FillByteKind::Space);
        assert_eq!(classify_fill_byte(0x09), FillByteKind::Tab);
        assert_eq!(classify_fill_byte(0x0A), FillByteKind::Lf);
        assert_eq!(classify_fill_byte(0x0D), FillByteKind::Cr);
        assert_eq!(classify_fill_byte(0xFF), FillByteKind::AllOnes);
        assert_eq!(classify_fill_byte(b'A'), FillByteKind::PrintableAscii('A'));
        assert_eq!(classify_fill_byte(0x80), FillByteKind::Other);
    }
}
